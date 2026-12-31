use core::fmt;
use core::future::poll_fn;
use core::task::{Context, Poll};

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use tokio::sync::oneshot;
use tokio::time::{Duration, Instant, Interval};

use crate::api::{self, MessageId};
use crate::format;
use crate::protocol::{self, ChannelId, Mode};

use super::{
    ClientImpl, Command, EmptyCallback, Error, ErrorKind, INITIAL_TIMEOUT, Message, Pending,
    RawPacket, Refused, Result, Service, ServiceBuilder, SocketImpl, State, connect, connect_with,
    sealed_client, sealed_socket,
};

#[derive(Debug)]
struct MockError;

impl fmt::Display for MockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "mock error")
    }
}

impl core::error::Error for MockError {}

/// A socket which by default accepts everything sent and never receives
/// anything.
#[derive(Default)]
struct MockSocket {
    /// What is received before anything else.
    incoming: VecDeque<Message>,
    /// The peer has closed the connection.
    closed: bool,
    /// Received at an interval.
    pings: Option<Interval>,
    /// The peer has stopped reading, so nothing is ever flushed.
    stalled: bool,
    /// Whether a message has been started.
    started: bool,
}

impl MockSocket {
    /// Pending for as long as the peer has something to read.
    fn poll_stalled(&self) -> Poll<Result<(), MockError>> {
        if self.stalled {
            return Poll::Pending;
        }

        Poll::Ready(Ok(()))
    }
}

impl sealed_socket::Sealed for MockSocket {}

impl SocketImpl for MockSocket {
    type Error = MockError;

    fn poll_recv(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Message, Self::Error>>> {
        if let Some(message) = self.incoming.pop_front() {
            return Poll::Ready(Some(Ok(message)));
        }

        if self.closed {
            return Poll::Ready(None);
        }

        if let Some(pings) = &mut self.pings {
            return pings.poll_tick(cx).map(|_| Some(Ok(Message::Ping)));
        }

        Poll::Pending
    }

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        if !self.started {
            return Poll::Ready(Ok(()));
        }

        self.poll_stalled()
    }

    fn start_send(&mut self, _: Mode, _: Vec<u8>) -> Result<(), Self::Error> {
        self.started = true;
        Ok(())
    }

    fn poll_flush(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.poll_stalled()
    }

    fn poll_close(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.poll_stalled()
    }
}

/// Returns the socket to connect with, or `None` to never finish connecting.
type MockConnector = Box<dyn FnMut() -> Option<MockSocket> + Send>;

/// Connect with the sockets `open` returns, counting how many times it is
/// called.
fn connect_counted(
    mut open: impl FnMut() -> Option<MockSocket> + Send + 'static,
) -> (ServiceBuilder<MockImpl, EmptyCallback>, Arc<AtomicUsize>) {
    let attempts = Arc::new(AtomicUsize::new(0));

    let connector: MockConnector = Box::new({
        let attempts = attempts.clone();

        move || {
            attempts.fetch_add(1, Ordering::SeqCst);
            open()
        }
    });

    (connect_with("mock://", connector), attempts)
}

/// Run the service for `duration`, which it has to keep running for.
async fn run_for(service: &mut Service<MockImpl>, duration: Duration) {
    tokio::time::timeout(duration, service.run())
        .await
        .expect_err("The service must keep running");
}

/// Write everything which is outbound.
async fn flush(service: &mut Service<MockImpl>) {
    let socket = service.socket.as_mut().expect("Missing socket");
    let outbound = &mut service.outbound;
    let pending = &mut service.pending;

    poll_fn(|cx| outbound.poll_write(socket, pending, cx))
        .await
        .unwrap();
}

#[derive(Clone, Copy)]
struct MockImpl;

impl sealed_client::Sealed for MockImpl {}

impl ClientImpl for MockImpl {
    type Error = MockError;
    type Socket = MockSocket;
    type Connector = MockConnector;
    type Headers = ();

    fn header(_: &mut Self::Headers, _: &str, _: &str) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn connect(_: &str, _: &Self::Headers) -> Result<Self::Socket, Self::Error> {
        Ok(MockSocket::default())
    }

    async fn connect_with(
        connector: &mut Self::Connector,
        _: &Self::Headers,
    ) -> Result<Self::Socket, Self::Error> {
        match connector() {
            Some(socket) => Ok(socket),
            None => core::future::pending().await,
        }
    }
}

fn request(
    service: &Service<MockImpl>,
    serial: u32,
) -> (Command, oneshot::Receiver<Result<RawPacket>>) {
    let (reply, rx) = oneshot::channel();

    let command = Command::Send {
        serial,
        generation: service.shared.generation(),
        mode: Mode::Binary,
        data: Vec::new(),
        pending: Pending::Request {
            id: protocol::CONNECT,
            reply,
        },
    };

    (command, rx)
}

/// A request replaced by another under the same serial is cancelled.
///
/// Serials only repeat once the counter wraps around, so this is arranged by
/// hand.
#[tokio::test]
async fn replaced_request_is_cancelled() {
    let mut service: Service<MockImpl> = connect::<MockImpl>("mock://").build();
    service.socket = Some(MockSocket::default());

    let (first, mut first_rx) = request(&service, 7);
    let (second, mut second_rx) = request(&service, 7);

    service.command(first);
    flush(&mut service).await;
    assert!(first_rx.try_recv().is_err(), "Still pending");

    service.command(second);
    flush(&mut service).await;

    let error = first_rx
        .try_recv()
        .expect("The replaced request must be answered")
        .expect_err("The replaced request must fail");

    assert!(error.is_cancelled());
    assert!(!error.is_connection_lost());
    assert!(!error.is_not_connected());
    assert!(!error.is_decode());
    assert!(error.as_server_error().is_none());
    assert_eq!(error.to_string(), "Request cancelled");

    // The replacement is the one still pending.
    assert!(second_rx.try_recv().is_err(), "Still pending");
}

/// Every accessor holds for exactly the kinds it documents.
#[test]
fn accessors_are_exclusive() {
    fn flags(error: &Error) -> [bool; 5] {
        [
            error.is_not_connected(),
            error.is_connection_lost(),
            error.is_cancelled(),
            error.as_server_error().is_some(),
            error.is_decode(),
        ]
    }

    let cases = [
        (Error::not_connected(), [true, false, false, false, false]),
        (
            Error::new(ErrorKind::ConnectionLost("Connection closed")),
            [false, true, false, false, false],
        ),
        (
            Error::new(ErrorKind::Cancelled),
            [false, false, true, false, false],
        ),
        (
            Error::new(ErrorKind::EmptyPacket),
            [false, false, false, false, true],
        ),
        (
            Error::new(ErrorKind::UnknownFormat(String::from("application/cbor"))),
            [false, false, false, false, true],
        ),
        (Error::message("other"), [false; 5]),
        (Error::incompatible(1, 2), [false; 5]),
        (Error::unsupported(3), [false; 5]),
        (
            Error::refused(Refused {
                code: 4000,
                reason: Arc::from("no"),
            }),
            [false; 5],
        ),
    ];

    for (error, expected) in cases {
        assert_eq!(flags(&error), expected, "{error}");
    }
}

/// A service with an established mock socket over which a negotiation has
/// been sent, and a request pending.
async fn negotiating(service: &mut Service<MockImpl>) -> oneshot::Receiver<Result<RawPacket>> {
    service.established(MockSocket::default());
    service.send_negotiate().await;
    assert!(service.negotiating);

    let (command, rx) = request(service, 100);
    service.command(command);
    flush(service).await;
    rx
}

/// Answer the pending negotiation, which opens the connection.
fn negotiated(service: &mut Service<MockImpl>) {
    let serial = service
        .pending
        .iter()
        .find_map(|(serial, pending)| {
            matches!(pending, Pending::Negotiate { .. }).then_some(*serial)
        })
        .expect("A negotiation must be pending");

    let header = protocol::ResponseHeader {
        version: protocol::VERSION,
        serial,
        broadcast: None,
        error: 0,
        channel: ChannelId::NONE,
        app: 0,
    };

    let mut buf = Vec::new();
    format::encode_response_header(Mode::Binary, &mut buf, &header).unwrap();
    let post = service.message(Mode::Binary, Bytes::from(buf));
    assert!(matches!(post, Ok(super::Post::None)));
    assert!(service.handle.state().is_open());
    assert!(!service.negotiating);
}

/// A close in the application range during negotiation is a refusal, which
/// fails pending requests and stops the service for good.
#[tokio::test]
async fn refusal_during_negotiation() {
    let mut service = connect::<MockImpl>("mock://").build();
    let mut rx = negotiating(&mut service).await;

    service
        .close_received(Some((4003, String::from("Impersonation has ended"))))
        .await;

    let State::Refused(refused) = service.handle.state() else {
        panic!("Expected a refusal, got {:?}", service.handle.state());
    };

    assert_eq!(refused.code(), 4003);
    assert_eq!(refused.reason(), "Impersonation has ended");
    assert!(service.handle.state().is_refused());
    assert!(service.closed);
    assert!(service.next_attempt.is_none());
    assert!(service.socket.is_none());

    let error = rx.try_recv().unwrap().unwrap_err();
    assert!(error.is_refused());
    assert_eq!(error.as_refused(), Some(&refused));

    let error = service.run().await.unwrap_err();
    assert!(error.is_refused());
    assert_eq!(error.as_refused().map(Refused::code), Some(4003));
    assert_eq!(
        error.to_string(),
        "Connection refused by server (4003): Impersonation has ended"
    );

    let error = service.handle.wait_until_open().await.unwrap_err();
    assert!(error.is_refused());

    // NB: Kept once the service is gone, since it explains why.
    let handle = service.handle.clone();
    drop(service);
    assert!(handle.state().is_refused());
}

/// A close in the application range once the connection is open is a dropped
/// connection, which is retried.
#[tokio::test]
async fn application_close_after_open_is_dropped() {
    let mut service = connect::<MockImpl>("mock://").build();
    let mut rx = negotiating(&mut service).await;
    negotiated(&mut service);

    service
        .close_received(Some((4000, String::from("later"))))
        .await;

    assert_eq!(service.handle.state(), State::Closed);
    assert!(!service.closed);
    assert!(service.next_attempt.is_some());
    assert!(service.stopped.is_none());

    let error = rx.try_recv().unwrap().unwrap_err();
    assert!(error.is_connection_lost());
    assert!(!error.is_refused());
}

/// A close outside the application range during negotiation, or one without
/// a frame, is a dropped connection.
#[tokio::test]
async fn other_close_during_negotiation_is_dropped() {
    for frame in [
        Some((1008, String::from("policy"))),
        Some((3999, String::from("registered"))),
        Some((5000, String::from("reserved"))),
        None,
    ] {
        let mut service = connect::<MockImpl>("mock://").build();
        let mut rx = negotiating(&mut service).await;

        service.close_received(frame.clone()).await;

        assert_eq!(service.handle.state(), State::Closed, "{frame:?}");
        assert!(!service.closed, "{frame:?}");
        assert!(service.next_attempt.is_some(), "{frame:?}");

        let error = rx.try_recv().unwrap().unwrap_err();
        assert!(error.is_connection_lost(), "{frame:?}");
    }
}

/// A close in the application range before anything was negotiated is a
/// dropped connection.
#[tokio::test]
async fn application_close_before_negotiation_is_dropped() {
    let mut service = connect::<MockImpl>("mock://").build();
    service.established(MockSocket::default());

    service
        .close_received(Some((4000, String::from("early"))))
        .await;

    assert_eq!(service.handle.state(), State::Closed);
    assert!(!service.closed);
}

/// The metadata closure is called for every negotiation.
#[tokio::test]
async fn metadata_is_built_per_negotiation() {
    let calls = Arc::new(AtomicUsize::new(0));

    let mut service = connect::<MockImpl>("mock://")
        .metadata({
            let calls = calls.clone();
            move |metadata| {
                let n = calls.fetch_add(1, Ordering::SeqCst);
                metadata.insert("attempt", &n.to_string());
            }
        })
        .build();

    service.established(MockSocket::default());
    service.send_negotiate().await;
    service.disconnect().await;
    service.established(MockSocket::default());
    service.send_negotiate().await;

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(service.stopped.is_none());
}

/// Invalid metadata stops the service for good.
#[tokio::test]
async fn invalid_metadata_stops_the_service() {
    let errors = Arc::new(AtomicUsize::new(0));

    let mut service = connect::<MockImpl>("mock://")
        .on_error({
            let errors = errors.clone();
            move |error: Error| {
                assert!(error.is_invalid_metadata());
                errors.fetch_add(1, Ordering::SeqCst);
            }
        })
        .metadata(|metadata| metadata.insert("Upper", "x"))
        .build();

    let mut rx = negotiating_invalid(&mut service).await;

    assert_eq!(errors.load(Ordering::SeqCst), 1);
    assert_eq!(service.handle.state(), State::Closed);
    assert!(service.closed);
    assert!(service.next_attempt.is_none());
    assert!(service.socket.is_none());
    assert!(rx.try_recv().unwrap().unwrap_err().is_invalid_metadata());

    let error = service.run().await.unwrap_err();
    assert!(error.is_invalid_metadata());
    assert!(core::error::Error::source(&error).is_some());
}

async fn negotiating_invalid(
    service: &mut Service<MockImpl>,
) -> oneshot::Receiver<Result<RawPacket>> {
    service.established(MockSocket::default());

    let (command, rx) = request(service, 100);
    service.command(command);

    service.send_negotiate().await;
    assert!(!service.negotiating);
    rx
}

/// A server which accepts connections only to close them is backed off from
/// like one which cannot be reached.
#[tokio::test(start_paused = true)]
async fn backs_off_from_a_server_which_closes() {
    let (builder, attempts) = connect_counted(|| {
        Some(MockSocket {
            closed: true,
            ..MockSocket::default()
        })
    });

    let mut service = builder.build();
    run_for(&mut service, Duration::from_secs(8)).await;

    // Straight away, and then after roughly 0.25, 0.75, 1.75, 3.75 and 7.75
    // seconds.
    assert_eq!(attempts.load(Ordering::SeqCst), 6);
}

/// The backoff starts over once a connection opens, and not before.
#[tokio::test]
async fn backoff_starts_over_once_open() {
    let mut service = connect::<MockImpl>("mock://").build();

    service.established(MockSocket::default());
    service.disconnect().await;
    let backoff = service.timeout;
    assert!(backoff > INITIAL_TIMEOUT);

    _ = negotiating(&mut service).await;
    assert_eq!(service.timeout, backoff);

    negotiated(&mut service);
    assert_eq!(service.timeout, INITIAL_TIMEOUT);
}

struct MockTick;

impl api::Broadcast for MockTick {
    const ID: MessageId = protocol::CONNECT;

    fn __do_not_implement_broadcast() {}
}

/// Once the service has finished, nothing keeps waiting for it although the
/// value is still around, and it cannot be used again.
#[tokio::test]
async fn finished_service_is_gone() {
    let mut service = connect::<MockImpl>("mock://").build();
    let mut rx = negotiating(&mut service).await;
    negotiated(&mut service);

    let handle = service.handle().clone();
    let mut states = handle.on_state_change();
    let mut unchanged = handle.on_state_change();
    let mut listener = handle.on_broadcast::<MockTick>();
    assert_eq!(states.state(), State::Open);

    handle.close();

    // Queued behind the close, so it is never sent.
    let (command, mut queued) = request(&service, 101);
    assert!(handle.shared.send(command).is_ok());

    service.run().await.unwrap();

    let error = rx.try_recv().unwrap().unwrap_err();
    assert!(error.is_connection_lost(), "{error}");

    let error = queued.try_recv().unwrap().unwrap_err();
    assert!(error.is_not_connected(), "{error}");

    let error = handle.wait_until_open().await.unwrap_err();
    assert!(error.is_not_connected(), "{error}");

    assert!(listener.recv_raw().await.is_none());
    let mut late = handle.on_broadcast::<MockTick>();
    assert!(late.recv_raw().await.is_none());

    // The state it ended in is still reported.
    assert_eq!(states.changed().await, Some(State::Closed));
    assert_eq!(states.changed().await, None);
    assert!(!states.wait_until(State::Open).await);
    assert!(unchanged.wait_until(State::Closed).await);
    assert_eq!(unchanged.changed().await, None);

    let error = service.try_connect().await.unwrap_err();
    assert!(error.is_not_connected(), "{error}");
    service.run().await.unwrap();
    assert!(service.socket.is_none());
}

/// A listener made after the service was dropped is closed from the start.
#[tokio::test]
async fn broadcast_listener_after_drop_is_closed() {
    let service = connect::<MockImpl>("mock://").build();
    let handle = service.handle().clone();
    let mut states = handle.on_state_change();
    drop(service);

    let mut listener = handle.on_broadcast::<MockTick>();
    assert!(listener.recv_raw().await.is_none());
    assert_eq!(states.changed().await, None);
}

/// Collect the text of every error reported by a service.
fn collect_errors() -> (Arc<Mutex<Vec<String>>>, impl Fn(Error) + Send + Sync) {
    let errors = Arc::new(Mutex::new(Vec::new()));

    let on_error = {
        let errors = errors.clone();
        move |error: Error| errors.lock().unwrap().push(error.to_string())
    };

    (errors, on_error)
}

/// A server which is never heard from is given up on.
#[tokio::test(start_paused = true)]
async fn silent_connection_is_replaced() {
    let (errors, on_error) = collect_errors();
    let (builder, attempts) = connect_counted(|| Some(MockSocket::default()));
    let mut service = builder.on_error(on_error).build();

    run_for(&mut service, Duration::from_secs(59)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(errors.lock().unwrap().is_empty());

    run_for(&mut service, Duration::from_secs(3)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(
        *errors.lock().unwrap(),
        ["Nothing received from the server for 60s"]
    );
}

/// Pings are enough to keep a connection, and so is not having a limit.
#[tokio::test(start_paused = true)]
async fn quiet_connection_is_kept() {
    let (builder, attempts) = connect_counted(|| {
        Some(MockSocket {
            pings: Some(tokio::time::interval(Duration::from_secs(10))),
            ..MockSocket::default()
        })
    });

    run_for(&mut builder.build(), Duration::from_secs(3600)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    for idle_timeout in [None, Some(Duration::MAX)] {
        let (builder, attempts) = connect_counted(|| Some(MockSocket::default()));
        let mut service = builder.idle_timeout(idle_timeout).build();
        run_for(&mut service, Duration::from_secs(3600)).await;
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "{idle_timeout:?}");
    }
}

/// What arrived while nobody was driving the service counts, however long ago
/// the connection was established.
#[tokio::test(start_paused = true)]
async fn connection_established_long_ago_is_kept() {
    let (builder, attempts) = connect_counted(|| {
        Some(MockSocket {
            incoming: VecDeque::from([Message::Ping]),
            ..MockSocket::default()
        })
    });

    let mut service = builder.build();
    service.try_connect().await.unwrap();
    tokio::time::sleep(Duration::from_secs(600)).await;

    run_for(&mut service, Duration::from_secs(59)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

/// Closing the service does not wait for a connection being established.
#[tokio::test(start_paused = true)]
async fn close_while_connecting() {
    let (builder, attempts) = connect_counted(|| None);
    let mut service = builder.build();
    run_for(&mut service, Duration::from_secs(5)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    let handle = service.handle().clone();

    let close = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        handle.close();
    };

    let started = Instant::now();
    let (result, ()) = tokio::join!(service.run(), close);
    result.unwrap();
    assert_eq!(started.elapsed().as_secs(), 1);

    // The same goes for connecting by hand.
    let mut service = connect_counted(|| None).0.build();
    let handle = service.handle().clone();
    handle.close();
    let error = service.try_connect().await.unwrap_err();
    assert!(error.is_not_connected(), "{error}");
    assert!(handle.wait_until_open().await.is_err());
}

/// An attempt to connect which never finishes is given up on.
#[tokio::test(start_paused = true)]
async fn connecting_times_out() {
    let (errors, on_error) = collect_errors();
    let (builder, attempts) = connect_counted(|| None);
    let mut service = builder.on_error(on_error).build();

    run_for(&mut service, Duration::from_secs(31)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(*errors.lock().unwrap(), ["Timed out while connecting"]);
}

/// A service which is open over a socket whose peer pings but never reads, with
/// one request which is stuck on its way out and one waiting behind it.
fn stalled() -> (
    Service<MockImpl>,
    [oneshot::Receiver<Result<RawPacket>>; 2],
    Arc<Mutex<Vec<String>>>,
) {
    let (errors, on_error) = collect_errors();
    let mut service = connect::<MockImpl>("mock://").on_error(on_error).build();

    service.established(MockSocket {
        pings: Some(tokio::time::interval(Duration::from_secs(10))),
        stalled: true,
        ..MockSocket::default()
    });

    service.opened();

    let receivers = [1, 2].map(|serial| {
        let (command, rx) = request(&service, serial);
        assert!(service.handle.shared.send(command).is_ok());
        rx
    });

    (service, receivers, errors)
}

/// A message which cannot be written does not keep others from being received.
#[tokio::test(start_paused = true)]
async fn receives_while_sending() {
    let (mut service, [mut stuck, _waiting], errors) = stalled();
    run_for(&mut service, Duration::from_secs(1)).await;

    let mut listener = service.handle().on_broadcast::<MockTick>();
    let mut incoming = Vec::new();

    let header = protocol::ResponseHeader {
        version: protocol::VERSION,
        serial: 0,
        broadcast: Some(<MockTick as api::Broadcast>::ID),
        error: 0,
        channel: ChannelId::NONE,
        app: 0,
    };

    format::encode_response_header(Mode::Binary, &mut incoming, &header).unwrap();
    let socket = service.socket.as_mut().unwrap();
    socket
        .incoming
        .push_back(Message::Binary(Bytes::from(incoming)));

    run_for(&mut service, Duration::from_secs(1)).await;
    assert!(listener.rx.try_recv().unwrap().is_ok());
    assert!(stuck.try_recv().is_err(), "Still pending");
    assert!(errors.lock().unwrap().is_empty());
}

/// A server which never accepts what is sent is given up on, although it is
/// heard from. Only a request which was never written is known not to have been
/// seen.
#[tokio::test(start_paused = true)]
async fn sending_times_out() {
    let (mut service, [mut stuck, mut waiting], errors) = stalled();

    run_for(&mut service, Duration::from_secs(59)).await;
    assert!(service.handle.is_open());

    // NB: Closing the socket is what is given the last second.
    run_for(&mut service, Duration::from_secs(3)).await;
    assert_eq!(service.handle.state(), State::Closed);

    let error = stuck.try_recv().unwrap().unwrap_err();
    assert!(error.is_connection_lost(), "{error}");
    let error = waiting.try_recv().unwrap().unwrap_err();
    assert!(error.is_not_connected(), "{error}");

    assert_eq!(
        *errors.lock().unwrap(),
        ["Timed out while sending to the server"]
    );
}

/// Closing the service gives a server which does not read a moment, and no
/// more.
#[tokio::test(start_paused = true)]
async fn close_while_sending() {
    let (mut service, [mut stuck, mut waiting], _) = stalled();
    run_for(&mut service, Duration::from_secs(1)).await;

    let started = Instant::now();
    service.handle.close();
    service.run().await.unwrap();
    assert_eq!(started.elapsed().as_secs(), 1);

    for rx in [&mut stuck, &mut waiting] {
        let error = rx.try_recv().unwrap().unwrap_err();
        assert!(error.is_connection_lost(), "{error}");
    }
}

/// A channel which was opened, but whose opener went away before it could take
/// it, is closed again.
#[tokio::test]
async fn channel_nobody_took_is_closed() {
    let mut service = connect::<MockImpl>("mock://").build();
    service.established(MockSocket::default());
    service.opened();

    let (reply, rx) = oneshot::channel();
    service.pending.insert(1, Pending::Channel { reply });

    let mut buf = Vec::new();

    let header = protocol::ResponseHeader {
        version: protocol::VERSION,
        serial: 1,
        broadcast: None,
        error: 0,
        channel: ChannelId::from_u16(7),
        app: 0,
    };

    format::encode_response_header(Mode::Binary, &mut buf, &header).unwrap();
    assert!(service.message(Mode::Binary, Bytes::from(buf)).is_ok());
    assert!(service.rx.try_recv().is_err());

    drop(rx);

    let Ok(Command::Disconnect { channel, .. }) = service.rx.try_recv() else {
        panic!("Expected the channel to be disconnected");
    };

    assert_eq!(channel, ChannelId::from_u16(7));
}

/// A negotiation reply echoing a MIME type the client does not know fails
/// with a decode error.
#[tokio::test]
async fn unknown_format_fails_negotiation() {
    let mut service = connect::<MockImpl>("mock://").build();
    let _rx = negotiating(&mut service).await;

    let serial = service
        .pending
        .iter()
        .find_map(|(serial, pending)| {
            matches!(pending, Pending::Negotiate { .. }).then_some(*serial)
        })
        .expect("A negotiation must be pending");

    let mut buf = Vec::new();

    let header = protocol::ResponseHeader {
        version: protocol::VERSION,
        serial,
        broadcast: None,
        error: 0,
        channel: ChannelId::NONE,
        app: 0,
    };

    format::encode_response_header(Mode::Binary, &mut buf, &header).unwrap();
    format::encode_negotiate_metadata(Mode::Binary, Some("application/cbor"), None, &mut buf)
        .unwrap();

    let error = service
        .message(Mode::Binary, Bytes::from(buf))
        .err()
        .expect("Unknown negotiated MIME type must fail");
    assert!(error.is_decode(), "{error}");
    assert!(!error.is_connection_lost(), "{error}");
}

/// The hello of a server which speaks protocol version 3, where `broadcast`
/// was an integer.
const V3_HELLO: &[u8] = &[0x01, 3, 0x43, 0x03, 0x80, 0x00];

fn assert_unsupported(error: &Error) {
    assert_eq!(error.unsupported_version(), Some(3), "{error}");
    assert!(error.is_incompatible());
    assert_eq!(
        error.to_string(),
        std::format!(
            "Server speaks protocol version 3, this client speaks {}",
            protocol::VERSION
        )
    );
}

/// A server which speaks another version of the protocol stops the service for
/// good, whether or not an application version is stated.
#[tokio::test(start_paused = true)]
async fn unsupported_version_stops_the_service() {
    for app in [0, 7] {
        let (builder, attempts) = connect_counted(|| {
            Some(MockSocket {
                incoming: VecDeque::from([Message::Binary(Bytes::from_static(V3_HELLO))]),
                ..MockSocket::default()
            })
        });

        let (errors, on_error) = collect_errors();
        let mut service = builder.app_version(app).on_error(on_error).build();
        let handle = service.handle().clone();

        let (run, open) = tokio::join!(service.run(), handle.wait_until_open());
        assert_unsupported(&run.unwrap_err());
        assert_unsupported(&open.unwrap_err());

        let state = State::UnsupportedVersion {
            server: 3,
            client: protocol::VERSION,
        };

        assert!(state.is_incompatible());
        assert_eq!(handle.state(), state);

        // Later calls fail the same way, without connecting again.
        assert_unsupported(&service.run().await.unwrap_err());
        assert_unsupported(&service.try_connect().await.unwrap_err());
        assert_eq!(attempts.load(Ordering::SeqCst), 1);

        drop(service);
        assert_eq!(handle.state(), state);
        assert_unsupported(&handle.wait_until_open().await.unwrap_err());

        assert!(errors.lock().unwrap().is_empty());
    }
}

/// The version is checked once the connection is open as well, which fails
/// what is pending.
#[tokio::test]
async fn unsupported_version_after_negotiation() {
    let mut service = connect::<MockImpl>("mock://").build();
    let mut rx = negotiating(&mut service).await;
    negotiated(&mut service);

    let post = service.message(Mode::Binary, Bytes::from_static(V3_HELLO));
    service.post(post).await;

    assert!(service.socket.is_none());
    assert!(service.next_attempt.is_none());
    assert!(matches!(
        service.handle.state(),
        State::UnsupportedVersion { server: 3, .. }
    ));
    assert!(rx.try_recv().unwrap().is_err());
    assert_unsupported(&service.run().await.unwrap_err());
}

/// A message which states no version is malformed rather than from a server of
/// another version, so the client reconnects.
#[tokio::test]
async fn unstated_version_reconnects() {
    let (errors, on_error) = collect_errors();
    let mut service = connect::<MockImpl>("mock://").on_error(on_error).build();
    service.established(MockSocket::default());

    let post = service.message(Mode::Binary, Bytes::from_static(&[0x02, 7, 0x00]));
    service.post(post).await;

    assert!(service.socket.is_none());
    assert!(service.stopped.is_none());
    assert!(service.next_attempt.is_some());
    assert_eq!(service.handle.state(), State::Closed);
    assert_eq!(errors.lock().unwrap().len(), 1);
}
