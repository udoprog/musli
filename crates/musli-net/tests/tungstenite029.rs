//! End-to-end tests for the `tokio-tungstenite` client.
//!
//! Every test spins up a real [`axum`] server bound to a random port on
//! `127.0.0.1` and talks to it over a real websocket connection.
//!
//! Miri cannot open sockets under isolation, so these are skipped there.

#![cfg(all(feature = "tungstenite029", feature = "axum08", not(miri)))]

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use axum08 as axum;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::any;
use musli_net::api::MessageId;
use musli_net::client::{self, Handle, State as ClientState};
use musli_net::protocol::{ChannelId, Mode};
use musli_net::{Format, tungstenite029, ws};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinHandle;

/// The upper bound for how long any individual step of a test is allowed to
/// take. Every step is expected to complete in a fraction of this.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Await a future, panicking if it takes longer than [`TIMEOUT`].
macro_rules! timeout {
    ($expr:expr) => {
        match tokio::time::timeout(TIMEOUT, $expr).await {
            Ok(value) => value,
            Err(..) => panic!("Timed out waiting for `{}`", stringify!($expr)),
        }
    };
}

mod api {
    use musli::{Decode, Encode};
    use musli_net::api;
    use musli_net::protocol::ChannelId;

    #[derive(Debug, Encode, Decode)]
    pub struct HelloRequest<'de> {
        pub message: &'de str,
    }

    #[derive(Debug, Encode, Decode)]
    pub struct HelloResponse<'de> {
        pub message: &'de str,
        pub channel: ChannelId,
        /// The format MIME type the server decoded the request with, so tests
        /// can observe what was actually negotiated from the other end.
        pub format: &'de str,
    }

    #[derive(Debug, Encode, Decode)]
    pub struct EchoRequest<'de> {
        pub message: &'de str,
    }

    /// An owned response, which can be decoded by a typed call.
    #[derive(Debug, PartialEq, Encode, Decode)]
    pub struct EchoResponse {
        pub message: String,
        pub channel: ChannelId,
    }

    /// A request which the server answers with something other than its
    /// response type.
    #[derive(Debug, Encode, Decode)]
    pub struct GarbledRequest;

    #[derive(Debug, Encode, Decode)]
    pub struct FailRequest<'de> {
        pub reason: &'de str,
    }

    /// A body which carries nothing.
    #[derive(Debug, Encode, Decode)]
    pub struct Empty;

    /// A request which the server never responds to.
    #[derive(Debug, Encode, Decode)]
    pub struct HangRequest;

    /// A request which the server reports as handled without writing a
    /// response.
    #[derive(Debug, Encode, Decode)]
    pub struct SilentRequest;

    /// A typed error the server fails requests with.
    #[derive(Debug, PartialEq, Encode, Decode)]
    pub enum Refusal {
        NotFound,
        Forbidden { reason: String },
    }

    /// A type which is not what the server fails with, to decode a typed
    /// error as.
    #[derive(Debug, PartialEq, Encode, Decode)]
    pub struct Unrelated {
        pub a: u64,
        pub b: u64,
        pub c: u64,
    }

    /// A request which fails in the way it asks for, see the `REFUSE_*`
    /// constants.
    #[derive(Debug, Encode, Decode)]
    pub struct RefuseRequest {
        pub how: u8,
    }

    #[derive(Debug, Encode, Decode)]
    pub struct TickEvent<'de> {
        pub message: &'de str,
        pub tick: u32,
        pub channel: ChannelId,
    }

    api::define! {
        /// An endpoint which echoes the message it is given.
        pub type Hello;

        impl Endpoint for Hello {
            impl<'de> Request for HelloRequest<'de>;
            type Response<'de> = HelloResponse<'de>;
        }

        /// An endpoint which echoes the message it is given in an owned
        /// response.
        pub type Echo;

        impl Endpoint for Echo {
            impl<'de> Request for EchoRequest<'de>;
            type Response<'de> = EchoResponse;
        }

        /// An endpoint which the server answers with a body that does not
        /// decode as its response.
        pub type Garbled;

        impl Endpoint for Garbled {
            impl Request for GarbledRequest;
            type Response<'de> = Unrelated;
        }

        /// An endpoint which always fails with the reason it is given.
        pub type Fail;

        impl Endpoint for Fail {
            impl<'de> Request for FailRequest<'de>;
            type Response<'de> = Empty;
        }

        /// An endpoint which always fails with a typed error.
        pub type Refuse;

        impl Endpoint for Refuse {
            impl Request for RefuseRequest;
            type Response<'de> = Empty;
        }

        /// An endpoint which the server never responds to.
        pub type Hang;

        impl Endpoint for Hang {
            impl Request for HangRequest;
            type Response<'de> = Empty;
        }

        /// An endpoint which the server reports as handled without writing a
        /// response.
        pub type Silent;

        impl Endpoint for Silent {
            impl Request for SilentRequest;
            type Response<'de> = Empty;
        }

        /// An endpoint which the server does not support.
        pub type Unhandled;

        impl Endpoint for Unhandled {
            impl Request for Empty;
            type Response<'de> = Empty;
        }

        /// A broadcast which is emitted by the test server on demand.
        pub type Tick;

        impl Broadcast for Tick {
            impl<'de> Event for TickEvent<'de>;
        }
    }
}

/// An event observed by the server side handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    OpenChannel(ChannelId),
    CloseChannel(ChannelId),
}

/// A tick which the test server should broadcast.
#[derive(Debug, Clone, Copy)]
struct Tick {
    tick: u32,
    channel: ChannelId,
}

impl core::fmt::Display for api::Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            api::Refusal::NotFound => write!(f, "Not found"),
            api::Refusal::Forbidden { reason } => write!(f, "Forbidden: {reason}"),
        }
    }
}

/// Fail with [`api::Refusal::NotFound`] through a hand written
/// [`ws::ResponseError`].
const REFUSE_NOT_FOUND: u8 = 0;
/// Fail with [`api::Refusal::Forbidden`] through [`ws::TypedError`].
const REFUSE_FORBIDDEN: u8 = 1;
/// Fail with a typed error which cannot be encoded.
const REFUSE_UNENCODABLE: u8 = 2;

/// A value whose encoding always fails.
struct Unencodable;

impl<M> musli::Encode<M> for Unencodable {
    type Encode = Self;

    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: musli::Encoder<Mode = M>,
    {
        use musli::Context;
        Err(encoder.cx().message("Unencodable"))
    }

    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

/// The error the test handler fails with, which mixes text and typed errors
/// the way an application would.
enum TestError {
    Text(String),
    NotFound,
    Typed(ws::TypedError<api::Refusal>),
    Unencodable,
}

impl ws::ResponseError for TestError {
    fn fmt_message(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TestError::Text(message) => write!(f, "{message}"),
            TestError::NotFound => write!(f, "{}", api::Refusal::NotFound),
            TestError::Typed(error) => error.fmt_message(f),
            TestError::Unencodable => write!(f, "Cannot be encoded"),
        }
    }

    fn encode_payload(&self, payload: ws::ErrorPayload<'_>) -> Result<(), ws::Error> {
        match self {
            TestError::Text(..) => Ok(()),
            TestError::NotFound => payload.encode(&api::Refusal::NotFound),
            TestError::Typed(error) => error.encode_payload(payload),
            TestError::Unencodable => payload.encode(&Unencodable),
        }
    }
}

#[derive(Clone)]
struct TestHandler {
    events: mpsc::UnboundedSender<Event>,
}

impl ws::Handler for TestHandler {
    type Id = api::Request;
    type Response = Result<bool, TestError>;

    async fn open_channel(&self, channel: ChannelId) {
        _ = self.events.send(Event::OpenChannel(channel));
    }

    async fn close_channel(&self, channel: ChannelId) {
        _ = self.events.send(Event::CloseChannel(channel));
    }

    async fn handle(
        &self,
        id: api::Request,
        incoming: &mut ws::Incoming<'_>,
        outgoing: &mut ws::Outgoing<'_>,
    ) -> Self::Response {
        match id {
            api::Request::Hello => {
                let Some(request) = incoming.read::<api::HelloRequest<'_>>() else {
                    return Ok(false);
                };

                outgoing.write(api::HelloResponse {
                    message: request.message,
                    channel: incoming.channel(),
                    format: incoming.format().mime_type(),
                });

                Ok(true)
            }
            api::Request::Echo => {
                let Some(request) = incoming.read::<api::EchoRequest<'_>>() else {
                    return Ok(false);
                };

                outgoing.write(api::EchoResponse {
                    message: request.message.to_owned(),
                    channel: incoming.channel(),
                });

                Ok(true)
            }
            api::Request::Garbled => {
                if incoming.read::<api::GarbledRequest>().is_none() {
                    return Ok(false);
                }

                // NB: A string where a struct is expected.
                outgoing.write("Not a struct");
                Ok(true)
            }
            api::Request::Fail => {
                let Some(request) = incoming.read::<api::FailRequest<'_>>() else {
                    return Ok(false);
                };

                Err(TestError::Text(request.reason.to_owned()))
            }
            api::Request::Refuse => {
                let Some(request) = incoming.read::<api::RefuseRequest>() else {
                    return Ok(false);
                };

                Err(match request.how {
                    REFUSE_NOT_FOUND => TestError::NotFound,
                    REFUSE_FORBIDDEN => TestError::Typed(ws::TypedError(api::Refusal::Forbidden {
                        reason: String::from("Read only"),
                    })),
                    REFUSE_UNENCODABLE => TestError::Unencodable,
                    how => TestError::Text(format!("Unknown refusal {how}")),
                })
            }
            api::Request::Hang => {
                // Never completes, so the request stays pending until the
                // connection is torn down.
                core::future::pending::<()>().await;
                Ok(true)
            }
            // Reported as handled, but no response is written.
            api::Request::Silent => Ok(true),
            // Deliberately reported as unsupported by the server.
            api::Request::Unhandled => Ok(false),
            api::Request::Unknown(..) => Ok(false),
        }
    }
}

#[derive(Clone)]
struct AppState {
    ticks: broadcast::Sender<Tick>,
    shutdown: watch::Receiver<bool>,
    handler: TestHandler,
    formats: Option<&'static [Format]>,
    app: u32,
    errors: mpsc::UnboundedSender<String>,
}

async fn upgrade(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| connection(socket, state))
}

async fn connection(socket: WebSocket, mut state: AppState) {
    let mut ticks = state.ticks.subscribe();
    let mut connect = musli_net::axum08::server(socket, state.handler.clone());

    if let Some(formats) = state.formats {
        connect = connect.with_formats(formats);
    }

    if state.app != 0 {
        connect = connect.app_version(state.app);
    }

    if *state.shutdown.borrow_and_update() {
        return;
    }

    // NB: Nothing can be broadcast until this resolves, which is exactly the
    // guarantee the connection step exists to provide.
    let mut server = match connect.connect().await {
        Ok(server) => server,
        Err(error) => {
            tracing::debug!("Failed to negotiate connection: {error}");
            _ = state.errors.send(error.to_string());
            return;
        }
    };

    loop {
        tokio::select! {
            _ = state.shutdown.changed() => {
                break;
            }
            tick = ticks.recv() => {
                let Ok(Tick { tick, channel }) = tick else {
                    continue;
                };

                let event = api::TickEvent {
                    message: "tick",
                    tick,
                    channel,
                };

                if let Err(error) = server.broadcast_from(event, channel) {
                    panic!("Broadcast failed: {error}");
                }
            }
            result = server.run() => {
                if let Err(error) = result {
                    tracing::error!("Server error: {error}");
                    _ = state.errors.send(error.to_string());
                }

                break;
            }
        }
    }
}

/// A test server bound to a local port.
struct TestServer {
    addr: SocketAddr,
    ticks: broadcast::Sender<Tick>,
    events: mpsc::UnboundedReceiver<Event>,
    errors: mpsc::UnboundedReceiver<String>,
    shutdown: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl TestServer {
    /// Bind a server to a random port on localhost.
    async fn new() -> Self {
        Self::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await
    }

    /// Bind a server which only accepts the given formats.
    async fn with_formats(formats: &'static [Format]) -> Self {
        Self::bind_with(SocketAddr::from(([127, 0, 0, 1], 0)), Some(formats), 0).await
    }

    /// Bind a server which states the given application version.
    async fn with_app_version(app: u32) -> Self {
        Self::bind_with(SocketAddr::from(([127, 0, 0, 1], 0)), None, app).await
    }

    /// Bind a server to the specified address.
    async fn bind(addr: SocketAddr) -> Self {
        Self::bind_with(addr, None, 0).await
    }

    async fn bind_with(addr: SocketAddr, formats: Option<&'static [Format]>, app: u32) -> Self {
        let listener = TcpListener::bind(addr).await.expect("Failed to bind");
        let addr = listener.local_addr().expect("Missing local address");

        let (ticks, _) = broadcast::channel(64);
        let (events_tx, events) = mpsc::unbounded_channel();
        let (errors_tx, errors) = mpsc::unbounded_channel();
        let (shutdown, shutdown_rx) = watch::channel(false);

        let state = AppState {
            ticks: ticks.clone(),
            shutdown: shutdown_rx.clone(),
            handler: TestHandler { events: events_tx },
            formats,
            app,
            errors: errors_tx,
        };

        let app = Router::new().route("/ws", any(upgrade).with_state(state));

        let task = tokio::spawn(async move {
            let mut shutdown_rx = shutdown_rx;

            let result = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    while !*shutdown_rx.borrow_and_update() {
                        if shutdown_rx.changed().await.is_err() {
                            break;
                        }
                    }
                })
                .await;

            if let Err(error) = result {
                tracing::error!("Serve error: {error}");
            }
        });

        Self {
            addr,
            ticks,
            events,
            errors,
            shutdown,
            task,
        }
    }

    /// The address the server is bound to.
    fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The websocket URL of the server.
    fn url(&self) -> String {
        format!("ws://{}/ws", self.addr)
    }

    /// Broadcast a tick to every connected client.
    fn tick(&self, tick: u32) {
        self.tick_in(tick, ChannelId::NONE);
    }

    /// Broadcast a tick over the specified channel.
    fn tick_in(&self, tick: u32, channel: ChannelId) {
        _ = self.ticks.send(Tick { tick, channel });
    }

    /// Receive the next handler event.
    async fn event(&mut self) -> Event {
        timeout!(self.events.recv()).expect("Server handler is gone")
    }

    /// Receive the next error a connection tore itself down with.
    async fn error(&mut self) -> String {
        timeout!(self.errors.recv()).expect("Server is gone")
    }

    /// Assert that no connection has torn itself down with an error.
    async fn expect_no_error(&mut self) {
        let result = tokio::time::timeout(Duration::from_millis(200), self.errors.recv()).await;
        assert!(result.is_err(), "Unexpected error: {result:?}");
    }

    /// Shut the server down, releasing the port it is bound to.
    async fn shutdown(self) {
        _ = self.shutdown.send(true);
        timeout!(self.task).expect("Server task panicked");
    }
}

/// A test client driving a service in the background.
struct TestClient {
    handle: Handle,
    task: JoinHandle<()>,
    errors: mpsc::UnboundedReceiver<String>,
}

impl TestClient {
    /// Connect a client to the specified url and drive it in the background.
    fn new(url: &str) -> Self {
        Self::builder(url, true, Format::DEFAULT, Mode::DEFAULT)
    }

    /// Connect a client which asks for the specified format.
    fn with_format(url: &str, format: Format) -> Self {
        Self::builder(url, true, format, Mode::DEFAULT)
    }

    /// Connect a client which asks for the specified format and mode.
    fn with_mode(url: &str, format: Format, mode: Mode) -> Self {
        Self::builder(url, true, format, mode)
    }

    fn builder(url: &str, reconnect: bool, format: Format, mode: Mode) -> Self {
        let (errors_tx, errors) = mpsc::unbounded_channel();

        let mut service = tungstenite029::connect(url)
            .reconnect(reconnect)
            .format(format)
            .mode(mode)
            .on_error(move |error: client::Error| {
                tracing::debug!("Client error: {error}");
                _ = errors_tx.send(error.to_string());
            })
            .build();

        let handle = service.handle().clone();

        let task = tokio::spawn(async move {
            service.run().await.expect("Client service failed");
        });

        Self {
            handle,
            task,
            errors,
        }
    }

    /// Receive the next error reported by the client service.
    async fn error(&mut self) -> String {
        timeout!(self.errors.recv()).expect("Client service is gone")
    }

    /// Wait until the client is connected.
    async fn open(&self) -> &Handle {
        timeout!(self.handle.wait_until_open()).expect("Failed to open connection");
        &self.handle
    }

    /// Close the client and wait for the service to shut down.
    async fn close(self) {
        self.handle.close();
        timeout!(self.task).expect("Client task panicked");
    }
}

/// Send a hello request and return the echoed message.
async fn hello(handle: &Handle, message: &str) -> (String, ChannelId) {
    let (message, channel, _) = hello_full(handle, message).await;
    (message, channel)
}

/// Send a hello request, additionally reporting the format the server decoded
/// it with.
async fn hello_full(handle: &Handle, message: &str) -> (String, ChannelId, Format) {
    let packet = timeout!(handle.request().body(api::HelloRequest { message }).send())
        .expect("Hello request failed");

    let response = packet.decode().expect("Failed to decode response");

    let format =
        Format::from_mime_type(response.format).expect("Server reported an unknown format");

    // The response body must be encoded with the same format as the request.
    assert_eq!(packet.format(), format);

    (response.message.to_owned(), response.channel, format)
}

#[tokio::test]
async fn request_response() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let (message, channel) = hello(handle, "Hello!").await;
    assert_eq!(message, "Hello!");
    assert_eq!(channel, ChannelId::NONE);

    // The same handle can be used for any number of requests.
    let (message, _) = hello(handle, "Again!").await;
    assert_eq!(message, "Again!");

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn packet_is_consumed_once_decoded() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let packet = timeout!(
        handle
            .request()
            .body(api::HelloRequest { message: "Hello!" })
            .send()
    )
    .expect("Hello request failed");

    assert!(!packet.is_empty());
    assert_eq!(packet.id(), <api::Hello as musli_net::api::Endpoint>::ID);
    assert!(packet.remaining() > 0);

    let response = packet.decode().expect("Failed to decode response");
    assert_eq!(response.message, "Hello!");

    // Everything has been consumed, so a second decode has nothing to read.
    assert!(packet.is_empty());
    assert_eq!(packet.remaining(), 0);
    assert!(packet.decode().is_err());

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn raw_packet() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let packet = timeout!(
        handle
            .request()
            .body(api::HelloRequest { message: "Raw!" })
            .send_raw()
    )
    .expect("Hello request failed");

    assert_eq!(packet.channel(), ChannelId::NONE);
    assert!(!packet.as_slice().is_empty());

    let response = packet
        .decode::<api::HelloResponse<'_>>()
        .expect("Failed to decode response");

    assert_eq!(response.message, "Raw!");

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn server_error_is_propagated() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = timeout!(
        handle
            .request()
            .body(api::FailRequest {
                reason: "not today"
            })
            .send()
    )
    .expect_err("Expected the request to fail");

    assert_eq!(error.as_server_error(), Some("not today"));

    // The connection is still usable after an error.
    let (message, _) = hello(handle, "Still here").await;
    assert_eq!(message, "Still here");

    client.close().await;
    server.shutdown().await;
}

/// Send a refuse request, returning the error it failed with.
async fn refuse(handle: &Handle, how: u8) -> client::Error {
    timeout!(handle.request().body(api::RefuseRequest { how }).send())
        .expect_err("Expected the request to fail")
}

/// A handler which fails with a typed error is seen by the client as a server
/// error which decodes back into the type it was sent as, and still carries
/// the message.
#[tokio::test]
async fn typed_error_round_trip() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    // Through a hand written `ResponseError`.
    let error = refuse(handle, REFUSE_NOT_FOUND).await;
    assert_eq!(error.as_server_error(), Some("Not found"));
    assert_eq!(error.to_string(), "Server error: Not found");
    assert_eq!(
        error.server_error::<api::Refusal>().unwrap(),
        Some(api::Refusal::NotFound)
    );

    // Through `TypedError`.
    let error = refuse(handle, REFUSE_FORBIDDEN).await;
    assert_eq!(error.as_server_error(), Some("Forbidden: Read only"));
    assert_eq!(
        error.server_error::<api::Refusal>().unwrap(),
        Some(api::Refusal::Forbidden {
            reason: String::from("Read only")
        })
    );

    // Decoding it as something it is not fails, and leaves the error intact.
    assert!(error.server_error::<api::Unrelated>().is_err());
    assert_eq!(error.as_server_error(), Some("Forbidden: Read only"));

    // A text error from the same handler carries no typed error.
    let error = timeout!(
        handle
            .request()
            .body(api::FailRequest { reason: "plain" })
            .send()
    )
    .expect_err("Expected the request to fail");

    assert_eq!(error.as_server_error(), Some("plain"));
    assert_eq!(error.server_error::<api::Refusal>().unwrap(), None);

    // Neither does an error the server produced on its own.
    let error = timeout!(handle.request().body(api::Empty).send())
        .expect_err("Expected the request to fail");

    assert!(error.as_server_error().is_some());
    assert_eq!(error.server_error::<api::Refusal>().unwrap(), None);

    // The connection is still usable after typed errors.
    let (message, _) = hello(handle, "Still here").await;
    assert_eq!(message, "Still here");

    client.close().await;
    server.shutdown().await;
}

/// A typed error which cannot be encoded still reaches the client as its
/// message, rather than taking the connection down.
#[tokio::test]
async fn unencodable_typed_error_sends_its_message() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = refuse(handle, REFUSE_UNENCODABLE).await;
    assert_eq!(error.as_server_error(), Some("Cannot be encoded"));
    assert_eq!(error.server_error::<api::Refusal>().unwrap(), None);

    let (message, _) = hello(handle, "Still here").await;
    assert_eq!(message, "Still here");

    client.close().await;
    server.shutdown().await;
}

/// A server which fails a request with a typed error whose body is
/// `body`, returning the error the client saw.
async fn fail_with_raw_typed_error(body: Vec<u8>) -> client::Error {
    let server = raw_server::RawServer::bind().await;
    let client = TestClient::builder(&server.url(), false, Format::DEFAULT, Mode::DEFAULT);

    let (mut peer, handle) = tokio::join!(server.accept(), client.open());

    let request = handle
        .request()
        .body(api::HelloRequest { message: "Hello" })
        .send();

    let respond = async {
        let serial = peer.request_serial().await;
        peer.typed_error(serial, &body).await;
    };

    let (result, ()) = timeout!(async { tokio::join!(request, respond) });
    let error = result.expect_err("Expected the request to fail");

    drop(peer);
    client.close().await;
    error
}

/// The body of an error response, which is an error message followed by a
/// payload, encoded with the default format.
fn raw_error_body(message: &str, payload: &[u8]) -> Vec<u8> {
    #[derive(musli::Encode)]
    #[musli(packed)]
    struct ErrorMessage<'a> {
        message: &'a str,
    }

    let mut body = musli::wire::to_vec(&ErrorMessage { message }).expect("Failed to encode");
    body.extend_from_slice(payload);
    body
}

/// A typed error whose payload is garbage, or missing entirely, is a server
/// error whose message is intact and whose payload fails to decode.
#[tokio::test]
async fn typed_error_with_malformed_payload() {
    let valid = musli::wire::to_vec(&api::Refusal::NotFound).expect("Failed to encode");

    // A well formed payload decodes, which is what makes the cases below
    // meaningful.
    let error = fail_with_raw_typed_error(raw_error_body("Not found", &valid)).await;
    assert_eq!(
        error.server_error::<api::Refusal>().unwrap(),
        Some(api::Refusal::NotFound)
    );

    for payload in [&[0xff; 4][..], &[][..], &valid[..valid.len() - 1]] {
        let error = fail_with_raw_typed_error(raw_error_body("Broken", payload)).await;
        assert_eq!(error.as_server_error(), Some("Broken"), "{payload:?}");
        assert!(
            error.server_error::<api::Refusal>().is_err(),
            "{payload:?} decoded"
        );
    }
}

/// A typed error whose message cannot be decoded fails the request, rather
/// than leaving it to find out that its reply went missing.
#[tokio::test]
async fn typed_error_with_malformed_message_fails_the_request() {
    let error = fail_with_raw_typed_error(vec![0xff; 4]).await;
    assert!(error.as_server_error().is_none(), "{error}");
    assert_eq!(
        error.to_string(),
        "Encoding error when decoding error response"
    );
}

/// A typed call decodes the response as an owned value, which outlives the
/// packet it was decoded from.
#[tokio::test]
async fn call_decodes_owned_response() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let response =
        timeout!(handle.call(api::EchoRequest { message: "Hello!" })).expect("Echo call failed");

    assert_eq!(
        response,
        api::EchoResponse {
            message: String::from("Hello!"),
            channel: ChannelId::NONE,
        }
    );

    // Over a channel, the server sees the channel the call was made over.
    let channel = timeout!(handle.channel()).expect("Failed to open channel");

    let response = timeout!(channel.call(api::EchoRequest { message: "Channel" }))
        .expect("Echo call over channel failed");

    assert_eq!(response.message, "Channel");
    assert_eq!(response.channel, channel.id());

    drop(channel);
    client.close().await;
    server.shutdown().await;
}

/// A typed call which the handler fails is a server error, and the connection
/// is still usable afterwards.
#[tokio::test]
async fn call_server_error() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = timeout!(handle.call(api::FailRequest {
        reason: "not today"
    }))
    .expect_err("Expected the call to fail");

    assert_eq!(error.as_server_error(), Some("not today"));
    assert_eq!(error.server_error::<api::Refusal>().unwrap(), None);

    let response = timeout!(handle.call(api::EchoRequest {
        message: "Still here"
    }))
    .expect("Echo call failed");
    assert_eq!(response.message, "Still here");

    client.close().await;
    server.shutdown().await;
}

/// A typed call which the handler fails with a typed error decodes it back.
#[tokio::test]
async fn call_typed_error() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = timeout!(handle.call(api::RefuseRequest {
        how: REFUSE_FORBIDDEN
    }))
    .expect_err("Expected the call to fail");

    assert_eq!(error.as_server_error(), Some("Forbidden: Read only"));
    assert_eq!(
        error.server_error::<api::Refusal>().unwrap(),
        Some(api::Refusal::Forbidden {
            reason: String::from("Read only")
        })
    );

    client.close().await;
    server.shutdown().await;
}

/// A response which does not decode as the response type of the endpoint
/// fails the call with a decoding error, not a server error.
#[tokio::test]
async fn call_decode_failure() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = timeout!(handle.call(api::GarbledRequest)).expect_err("Expected the call to fail");

    assert_eq!(error.as_server_error(), None, "{error}");
    assert!(error.is_decode(), "{error}");
    assert!(!error.is_not_connected());
    assert!(!error.is_connection_lost());
    assert_eq!(error.to_string(), "Encoding error when decoding packet");
    assert!(core::error::Error::source(&error).is_some());

    // Only the call failed, not the connection.
    let response = timeout!(handle.call(api::EchoRequest {
        message: "Still here"
    }))
    .expect("Echo call failed");
    assert_eq!(response.message, "Still here");

    client.close().await;
    server.shutdown().await;
}

/// A typed call which is in flight when the connection is lost fails, and
/// the failure does not come from the server.
#[tokio::test]
async fn call_disconnect_mid_call() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await.clone();

    let mut states = handle.on_state_change();

    // NB: Spawning also checks that the call can be moved between threads.
    let call = tokio::spawn(async move { handle.call(api::HangRequest).await });

    server.shutdown().await;
    assert!(timeout!(states.wait_until(ClientState::Closed)));

    let error = timeout!(call)
        .expect("Call task panicked")
        .expect_err("Pending call must be failed");

    assert!(error.is_connection_lost(), "{error}");
    assert_eq!(error.as_server_error(), None, "{error}");
    assert!(!error.is_not_connected(), "{error}");
    assert!(!error.is_decode(), "{error}");

    client.close().await;
}

/// A typed call made while not connected is never sent.
#[tokio::test]
async fn call_while_not_connected() {
    let server = TestServer::new().await;

    // NB: The service is deliberately never driven.
    let service = tungstenite029::connect(server.url()).build();
    let handle = service.handle().clone();

    let error = handle
        .call(api::EchoRequest { message: "Hello!" })
        .await
        .expect_err("Expected the call to fail");

    assert!(error.is_not_connected());

    drop(service);
    server.shutdown().await;
}

#[tokio::test]
async fn unsupported_endpoint() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = timeout!(handle.request().body(api::Empty).send())
        .expect_err("Expected the request to fail");

    let message = error
        .as_server_error()
        .expect("Expected a server reported error");

    assert!(
        message.contains("No support for request"),
        "Unexpected error message: {message}"
    );

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn handled_without_response_is_an_error() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let error = timeout!(handle.request().body(api::SilentRequest).send())
        .expect_err("Expected the request to fail");

    let message = error
        .as_server_error()
        .expect("Expected a server reported error");

    assert!(
        message.contains("wrote no response"),
        "Unexpected error message: {message}"
    );

    // The connection is still usable afterwards.
    let (message, _) = hello(handle, "Still here").await;
    assert_eq!(message, "Still here");

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn request_while_not_connected() {
    let server = TestServer::new().await;

    // NB: The service is deliberately never driven, so the connection never
    // opens.
    let service = tungstenite029::connect(server.url()).build();
    let handle = service.handle().clone();

    assert_eq!(handle.state(), ClientState::Closed);
    assert!(!handle.is_open());

    let error = handle
        .request()
        .body(api::HelloRequest { message: "Hello!" })
        .send()
        .await
        .expect_err("Expected the request to fail");

    assert!(error.is_not_connected());
    assert!(!error.is_connection_lost());

    let error = handle
        .channel()
        .await
        .expect_err("Expected opening a channel to fail");

    assert!(error.is_not_connected());
    assert!(!error.is_connection_lost());

    // Dropping the service invalidates every handle associated with it.
    drop(service);
    let error = handle
        .wait_until_open()
        .await
        .expect_err("Expected waiting to fail");
    assert!(error.is_not_connected());

    server.shutdown().await;
}

#[tokio::test]
async fn state_transitions() {
    let server = TestServer::new().await;
    let client = TestClient::builder(&server.url(), false, Format::DEFAULT, Mode::DEFAULT);

    let mut states = client.handle.on_state_change();
    assert_eq!(states.state(), ClientState::Closed);

    assert!(timeout!(states.wait_until(ClientState::Open)));
    assert_eq!(client.handle.state(), ClientState::Open);
    assert!(client.handle.is_open());

    server.shutdown().await;

    assert!(timeout!(states.wait_until(ClientState::Closed)));
    assert!(!client.handle.is_open());

    // Reconnecting is disabled, so losing the connection ends the service.
    timeout!(client.task).expect("Client task panicked");
}

#[tokio::test]
async fn broadcasts() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let mut first = handle.on_broadcast::<api::Tick>();
    let mut second = handle.on_broadcast::<api::Tick>();

    server.tick(1);

    for listener in [&mut first, &mut second] {
        let packet = timeout!(listener.recv())
            .expect("Listener is closed")
            .expect("Broadcast failed");

        let event = packet.decode_event().expect("Failed to decode event");
        assert_eq!(event.tick, 1);
        assert_eq!(event.message, "tick");
        assert_eq!(packet.channel(), ChannelId::NONE);
    }

    // Once cleared a listener no longer observes broadcasts.
    second.clear();
    server.tick(2);

    let packet = timeout!(first.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(
        packet.decode_event().expect("Failed to decode event").tick,
        2
    );

    assert!(
        timeout!(second.recv()).is_none(),
        "A cleared listener must not observe broadcasts"
    );

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn broadcast_listener_closes_with_service() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let mut listener = handle.on_broadcast::<api::Tick>();

    client.close().await;

    assert!(
        timeout!(listener.recv()).is_none(),
        "Listener must be closed once the service shuts down"
    );

    server.shutdown().await;
}

#[tokio::test]
async fn channels() {
    let mut server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let channel = timeout!(handle.channel()).expect("Failed to open channel");
    assert_ne!(channel.id(), ChannelId::NONE);

    assert_eq!(server.event().await, Event::OpenChannel(channel.id()));

    // Requests over a channel are tagged with the channel on both sides.
    let packet = timeout!(
        channel
            .request()
            .body(api::HelloRequest {
                message: "Over a channel"
            })
            .send()
    )
    .expect("Hello request failed");

    assert_eq!(packet.channel(), channel.id());

    let response = packet.decode().expect("Failed to decode response");
    assert_eq!(response.message, "Over a channel");
    assert_eq!(response.channel, channel.id());

    // A second channel is distinct from the first.
    let other = timeout!(handle.channel()).expect("Failed to open channel");
    assert_ne!(other.id(), channel.id());
    assert_eq!(server.event().await, Event::OpenChannel(other.id()));

    // Requests over the handle itself are not associated with any channel.
    let (_, channel_id) = hello(handle, "No channel").await;
    assert_eq!(channel_id, ChannelId::NONE);

    let id = channel.id();
    drop(channel);
    assert_eq!(server.event().await, Event::CloseChannel(id));

    let other_id = other.id();
    drop(other);
    assert_eq!(server.event().await, Event::CloseChannel(other_id));

    client.close().await;
    server.shutdown().await;
}

/// A channel which is given up on before the server has opened it is closed
/// again, rather than held until the connection ends.
#[tokio::test]
async fn a_channel_given_up_on_is_closed() {
    let mut server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    {
        let mut channel = Box::pin(handle.channel());

        // Polled once, which sends the request.
        std::future::poll_fn(|cx| {
            assert!(channel.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
    }

    let Event::OpenChannel(id) = server.event().await else {
        panic!("Expected a channel to be opened");
    };

    assert_eq!(server.event().await, Event::CloseChannel(id));

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn broadcast_over_channel() {
    let mut server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let channel = timeout!(handle.channel()).expect("Failed to open channel");
    assert_eq!(server.event().await, Event::OpenChannel(channel.id()));

    let mut listener = channel.handle().on_broadcast::<api::Tick>();

    server.tick_in(42, channel.id());

    let packet = timeout!(listener.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(packet.channel(), channel.id());

    let event = packet.decode_event().expect("Failed to decode event");
    assert_eq!(event.tick, 42);
    assert_eq!(event.channel, channel.id());

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn broadcast_from_carries_its_origin_to_every_connection() {
    let mut server = TestServer::new().await;
    let a = TestClient::new(&server.url());
    let b = TestClient::new(&server.url());
    let a_handle = a.open().await;
    let b_handle = b.open().await;

    let a_channel = timeout!(a_handle.channel()).expect("Failed to open channel");
    assert_eq!(server.event().await, Event::OpenChannel(a_channel.id()));

    let b_channel = timeout!(b_handle.channel()).expect("Failed to open channel");
    assert_eq!(server.event().await, Event::OpenChannel(b_channel.id()));

    // Ids are unique across connections, so the origin says which one it is.
    assert_ne!(a_channel.id(), b_channel.id());

    let mut a_listener = a_handle.on_broadcast::<api::Tick>();
    let mut b_listener = b_handle.on_broadcast::<api::Tick>();

    // A broadcast from a channel of `a` reaches both connections with that
    // channel as its origin, so only `a` sees it as its own.
    server.tick_in(7, a_channel.id());

    let packet = timeout!(a_listener.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(packet.channel(), a_channel.id());
    assert!(packet.is_from(a_channel.id()));
    assert_eq!(packet.decode_event().expect("Failed to decode").tick, 7);

    let packet = timeout!(b_listener.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(packet.channel(), a_channel.id());
    assert!(!packet.is_from(b_channel.id()));
    assert_eq!(packet.decode_event().expect("Failed to decode").tick, 7);

    // A broadcast no channel is credited with is nobody's echo, not even
    // that of a page without a channel.
    server.tick(8);

    for listener in [&mut a_listener, &mut b_listener] {
        let packet = timeout!(listener.recv())
            .expect("Listener is closed")
            .expect("Broadcast failed");

        assert_eq!(packet.channel(), ChannelId::NONE);
        assert!(!packet.is_from(ChannelId::NONE));
        assert!(!packet.is_from(a_channel.id()));
        assert_eq!(packet.decode_event().expect("Failed to decode").tick, 8);
    }

    a.close().await;
    b.close().await;
    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_requests() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await.clone();

    let mut tasks = Vec::new();

    for n in 0..64u32 {
        let handle = handle.clone();

        tasks.push(tokio::spawn(async move {
            let message = format!("message-{n}");
            let (echoed, _) = hello(&handle, &message).await;
            assert_eq!(
                echoed, message,
                "Response was correlated with the wrong request"
            );
        }));
    }

    for task in tasks {
        timeout!(task).expect("Request task panicked");
    }

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn reconnects_when_the_server_comes_back() {
    let server = TestServer::new().await;
    let addr = server.addr();

    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let (message, _) = hello(handle, "Before").await;
    assert_eq!(message, "Before");

    let mut states = handle.on_state_change();

    server.shutdown().await;
    assert!(timeout!(states.wait_until(ClientState::Closed)));

    // Requests performed while disconnected fail immediately.
    let error = handle
        .request()
        .body(api::HelloRequest { message: "Nope" })
        .send()
        .await
        .expect_err("Expected the request to fail while disconnected");

    assert!(error.is_not_connected());
    assert!(!error.is_connection_lost());

    // Bring the server back up on the same address.
    let server = TestServer::bind(addr).await;
    assert!(timeout!(states.wait_until(ClientState::Open)));

    let (message, _) = hello(handle, "After").await;
    assert_eq!(message, "After");

    client.close().await;
    server.shutdown().await;
}

/// The server pings every 10 seconds and closes any connection which has not
/// answered with a matching pong within 30 seconds. This verifies that the
/// client keeps answering those pings while it is otherwise idle.
///
/// This is deliberately slower than every other test, since the timeouts it
/// exercises are baked into the server.
#[tokio::test]
async fn keepalive_survives_the_server_close_timeout() {
    let server = TestServer::new().await;

    // NB: Reconnecting is disabled so that a dropped connection is observable
    // rather than being silently repaired.
    let client = TestClient::builder(&server.url(), false, Format::DEFAULT, Mode::DEFAULT);
    let handle = client.open().await;

    tokio::time::sleep(Duration::from_secs(35)).await;

    assert_eq!(
        handle.state(),
        ClientState::Open,
        "The connection must have been kept alive by answering pings"
    );

    let (message, _) = hello(handle, "Still alive").await;
    assert_eq!(message, "Still alive");

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn pending_requests_fail_when_the_connection_is_lost() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await.clone();

    let mut states = handle.on_state_change();

    // Keep a request in flight while the server goes away. The handler for
    // `Hang` never completes, so the only way this resolves is by the
    // connection being torn down.
    let request = tokio::spawn(async move {
        handle
            .request()
            .body(api::HangRequest)
            .send()
            .await
            .map(|_| ())
    });

    server.shutdown().await;
    assert!(timeout!(states.wait_until(ClientState::Closed)));

    let error = timeout!(request)
        .expect("Request task panicked")
        .expect_err("Pending request must be failed");

    assert_eq!(
        error.as_server_error(),
        None,
        "The failure must come from the connection being lost, not the server"
    );
    assert!(error.is_connection_lost(), "{error}");
    assert!(!error.is_not_connected(), "{error}");
    assert!(!error.is_cancelled(), "{error}");
    assert!(!error.is_decode(), "{error}");
    assert_eq!(error.to_string(), "Connection closed");

    client.close().await;
}

/// A response which does not decode as the requested type is a decode error,
/// and nothing else.
#[tokio::test]
async fn undecodable_response_is_a_decode_error() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let packet = timeout!(
        handle
            .request()
            .body(api::HelloRequest { message: "Hello!" })
            .send_raw()
    )
    .expect("Hello request failed");

    let error = packet
        .decode::<u32>()
        .expect_err("The response is not a number");

    assert!(error.is_decode(), "{error}");
    assert!(!error.is_empty_packet(), "{error}");
    assert!(!error.is_not_connected(), "{error}");
    assert!(!error.is_connection_lost(), "{error}");
    assert!(!error.is_cancelled(), "{error}");
    assert_eq!(error.as_server_error(), None);

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn close_stops_the_service() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());

    client.open().await;

    let handle = client.handle.clone();
    handle.close();

    timeout!(client.task).expect("Client task panicked");
    assert!(!handle.is_open());

    server.shutdown().await;
}

/// Nothing keeps waiting for a service which has finished, although the value
/// itself is still around.
#[tokio::test]
async fn a_finished_service_leaves_nobody_waiting() {
    let server = TestServer::new().await;
    let mut service = tungstenite029::connect(server.url()).build();
    let handle = service.handle().clone();

    let task = tokio::spawn({
        let handle = handle.clone();

        async move {
            timeout!(handle.wait_until_open()).expect("Failed to open connection");
            handle.close();
        }
    });

    timeout!(service.run()).expect("Client service failed");
    timeout!(task).expect("Closing task panicked");

    let mut listener = handle.on_broadcast::<api::Tick>();
    let error = timeout!(handle.wait_until_open()).expect_err("Nothing opens the connection");
    assert!(error.is_not_connected(), "{error}");
    assert!(timeout!(listener.recv()).is_none());

    // Running it again returns at once.
    timeout!(service.run()).expect("Client service failed");
    drop(service);
    server.shutdown().await;
}

#[tokio::test]
async fn multiple_clients() {
    let server = TestServer::new().await;

    let first = TestClient::new(&server.url());
    let second = TestClient::new(&server.url());

    let first_handle = first.open().await;
    let second_handle = second.open().await;

    let mut first_listener = first_handle.on_broadcast::<api::Tick>();
    let mut second_listener = second_handle.on_broadcast::<api::Tick>();

    let (message, _) = hello(first_handle, "first").await;
    assert_eq!(message, "first");

    let (message, _) = hello(second_handle, "second").await;
    assert_eq!(message, "second");

    server.tick(7);

    for listener in [&mut first_listener, &mut second_listener] {
        let packet = timeout!(listener.recv())
            .expect("Listener is closed")
            .expect("Broadcast failed");

        assert_eq!(
            packet.decode_event().expect("Failed to decode event").tick,
            7
        );
    }

    first.close().await;
    second.close().await;
    server.shutdown().await;
}

/// Exercise the paths that carry a body end to end using `format`.
///
/// This covers requests, responses, server errors and broadcasts, each of which
/// encodes a body and therefore depends on the negotiated format.
async fn exercise(format: Format, mode: Mode) {
    let mut server = TestServer::new().await;
    let client = TestClient::with_mode(&server.url(), format, mode);
    let handle = client.open().await;

    // The client reports the format and mode the server agreed to.
    assert_eq!(
        handle.format(),
        format,
        "client did not settle on `{format}`"
    );

    assert_eq!(handle.mode(), mode, "client did not settle on `{mode}`");

    // Requests and responses round-trip, and the server decoded the request
    // with the format the client asked for.
    let (message, channel, server_format) = hello_full(handle, "Hello!").await;
    assert_eq!(message, "Hello!");
    assert_eq!(channel, ChannelId::NONE);
    assert_eq!(server_format, format, "server used the wrong format");

    // Borrowed strings survive the round trip in every format.
    let (message, ..) = hello_full(handle, "a string with spaces").await;
    assert_eq!(message, "a string with spaces");

    // Error bodies are encoded with a format the client can read.
    let error = timeout!(
        handle
            .request()
            .body(api::FailRequest { reason: "nope" })
            .send()
    )
    .expect_err("Expected the request to fail");

    assert_eq!(error.as_server_error(), Some("nope"));
    assert!(error.server_error::<api::Refusal>().unwrap().is_none());

    // Typed errors are encoded with a format the client can read.
    let error = refuse(handle, REFUSE_FORBIDDEN).await;
    assert_eq!(error.as_server_error(), Some("Forbidden: Read only"));
    assert_eq!(
        error.server_error::<api::Refusal>().unwrap(),
        Some(api::Refusal::Forbidden {
            reason: String::from("Read only")
        })
    );

    // Broadcasts are encoded with the negotiated format, since the server
    // originates them without a request to take the format from.
    let mut listener = handle.on_broadcast::<api::Tick>();
    server.tick(11);

    let packet = timeout!(listener.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(packet.format(), format, "broadcast used the wrong format");

    let event = packet.decode_event().expect("Failed to decode event");
    assert_eq!(event.tick, 11);
    assert_eq!(event.message, "tick");

    // Channels work the same regardless of format.
    let channel = timeout!(handle.channel()).expect("Failed to open channel");
    assert_eq!(server.event().await, Event::OpenChannel(channel.id()));

    let packet = timeout!(
        channel
            .request()
            .body(api::HelloRequest {
                message: "over a channel"
            })
            .send()
    )
    .expect("Hello request failed");

    assert_eq!(packet.channel(), channel.id());
    assert_eq!(packet.format(), format);

    let response = packet.decode().expect("Failed to decode response");
    assert_eq!(response.message, "over a channel");

    drop(channel);

    client.close().await;
    server.shutdown().await;
}

macro_rules! format_tests {
    ($($name:ident => $format:expr,)*) => {
        $(
            #[tokio::test]
            async fn $name() {
                let format = $format;

                assert!(
                    musli_net::format::is_supported(format),
                    "`{format}` must be built in for this test",
                );

                exercise(format, Mode::DEFAULT).await;
            }
        )*
    };
}

format_tests! {
    format_packed => Format::Packed,
    format_storage => Format::Storage,
    format_wire => Format::Wire,
    format_descriptive => Format::Descriptive,
    format_json => Format::Json,
}

/// Text mode has to carry everything binary mode does, since the only thing it
/// changes is how a frame is spelled.
#[tokio::test]
async fn text_mode_round_trip() {
    exercise(Format::Json, Mode::Text).await;
}

/// A text frame has to be valid UTF-8 in its entirety, so a format which is not
/// human readable cannot be carried in one and the connection settles on the
/// defaults instead.
#[tokio::test]
async fn text_mode_requires_a_human_readable_format() {
    let server = TestServer::new().await;
    let mut client = TestClient::with_mode(&server.url(), Format::Wire, Mode::Text);

    let error = client.error().await;

    assert!(
        error.contains("rejected format `wire` in `text` mode"),
        "Unexpected error: {error}"
    );

    // Falling back leaves the connection fully usable, in binary mode.
    let handle = client.open().await;
    assert_eq!(handle.mode(), Mode::Binary);
    assert_eq!(handle.format(), Format::Wire);

    let (message, _, server_format) = hello_full(handle, "after fallback").await;
    assert_eq!(message, "after fallback");
    assert_eq!(server_format, Format::Wire);

    client.close().await;
    server.shutdown().await;
}

/// The mode is settled per connection, so a reconnect has to ask for it again
/// rather than assume the replacement server speaks it.
#[tokio::test]
async fn text_mode_survives_a_reconnect() {
    let server = TestServer::new().await;
    let addr = server.addr();

    let client = TestClient::with_mode(&server.url(), Format::Json, Mode::Text);
    let handle = client.open().await;

    assert_eq!(handle.mode(), Mode::Text);
    let (message, ..) = hello_full(handle, "before").await;
    assert_eq!(message, "before");

    let mut states = handle.on_state_change();

    server.shutdown().await;
    assert!(timeout!(states.wait_until(ClientState::Closed)));

    let server = TestServer::bind(addr).await;
    assert!(timeout!(states.wait_until(ClientState::Open)));

    assert_eq!(handle.mode(), Mode::Text);
    assert_eq!(handle.format(), Format::Json);

    let (message, ..) = hello_full(handle, "after").await;
    assert_eq!(message, "after");

    client.close().await;
    server.shutdown().await;
}

/// Two clients on one server may run in different modes, since the mode is a
/// property of the connection rather than of the server.
#[tokio::test]
async fn clients_may_use_different_modes_on_one_server() {
    let server = TestServer::new().await;

    let binary = TestClient::with_format(&server.url(), Format::Json);
    let text = TestClient::with_mode(&server.url(), Format::Json, Mode::Text);

    let binary_handle = binary.open().await;
    let text_handle = text.open().await;

    assert_eq!(binary_handle.mode(), Mode::Binary);
    assert_eq!(text_handle.mode(), Mode::Text);

    let (message, ..) = hello_full(binary_handle, "binary").await;
    assert_eq!(message, "binary");

    let (message, ..) = hello_full(text_handle, "text").await;
    assert_eq!(message, "text");

    binary.close().await;
    text.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn default_format_is_wire() {
    let server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    assert_eq!(handle.format(), Format::Wire);

    let (_, _, server_format) = hello_full(handle, "Hello!").await;
    assert_eq!(server_format, Format::Wire);

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn unsupported_format_falls_back_to_default() {
    // A server which refuses everything except the default.
    let server = TestServer::with_formats(&[Format::Wire]).await;
    let mut client = TestClient::with_format(&server.url(), Format::Json);

    let error = client.error().await;

    assert!(
        error.contains("rejected format `json`") && error.contains("falling back to `wire`"),
        "Unexpected error: {error}"
    );

    // Falling back leaves the connection fully usable.
    let handle = client.open().await;
    assert_eq!(handle.format(), Format::Wire);

    let (message, _, server_format) = hello_full(handle, "after fallback").await;
    assert_eq!(message, "after fallback");
    assert_eq!(server_format, Format::Wire);

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn server_reports_which_formats_it_accepts() {
    let server = TestServer::with_formats(&[Format::Wire, Format::Storage]).await;
    let mut client = TestClient::with_format(&server.url(), Format::Descriptive);

    let error = client.error().await;

    assert!(
        error.contains("`wire`") && error.contains("`storage`"),
        "The rejection must list what the server does accept: {error}"
    );

    assert!(
        !error.contains("`json`"),
        "The rejection must not list formats the server refuses: {error}"
    );

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn negotiation_survives_a_reconnect() {
    let server = TestServer::new().await;
    let addr = server.addr();

    let client = TestClient::with_format(&server.url(), Format::Json);
    let handle = client.open().await;

    let (_, _, server_format) = hello_full(handle, "before").await;
    assert_eq!(server_format, Format::Json);

    let mut states = handle.on_state_change();

    server.shutdown().await;
    assert!(timeout!(states.wait_until(ClientState::Closed)));

    // The replacement server is a fresh connection, so the format has to be
    // negotiated again rather than assumed.
    let server = TestServer::bind(addr).await;
    assert!(timeout!(states.wait_until(ClientState::Open)));

    assert_eq!(handle.format(), Format::Json);

    let (message, _, server_format) = hello_full(handle, "after").await;
    assert_eq!(message, "after");
    assert_eq!(server_format, Format::Json);

    client.close().await;
    server.shutdown().await;
}

#[tokio::test]
async fn clients_may_use_different_formats_on_one_server() {
    let server = TestServer::new().await;

    let json = TestClient::with_format(&server.url(), Format::Json);
    let packed = TestClient::with_format(&server.url(), Format::Packed);

    let json_handle = json.open().await;
    let packed_handle = packed.open().await;

    let (message, _, format) = hello_full(json_handle, "json client").await;
    assert_eq!(message, "json client");
    assert_eq!(format, Format::Json);

    let (message, _, format) = hello_full(packed_handle, "packed client").await;
    assert_eq!(message, "packed client");
    assert_eq!(format, Format::Packed);

    // Each connection broadcasts in its own negotiated format.
    let mut json_listener = json_handle.on_broadcast::<api::Tick>();
    let mut packed_listener = packed_handle.on_broadcast::<api::Tick>();

    server.tick(5);

    let packet = timeout!(json_listener.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(packet.format(), Format::Json);
    assert_eq!(packet.decode_event().unwrap().tick, 5);

    let packet = timeout!(packed_listener.recv())
        .expect("Listener is closed")
        .expect("Broadcast failed");

    assert_eq!(packet.format(), Format::Packed);
    assert_eq!(packet.decode_event().unwrap().tick, 5);

    json.close().await;
    packed.close().await;
    server.shutdown().await;
}

/// A websocket client which speaks the wire protocol by hand.
///
/// The real client always negotiates before it does anything else, which is
/// precisely the behaviour the tests below need to violate in order to show
/// that the server refuses to play along.
mod raw {
    use core::future::poll_fn;
    use core::pin::Pin;
    use core::time::Duration;

    use bytes::Bytes;
    use futures_core03::Stream;
    use futures_sink03::Sink;
    use musli_net::Format;
    use musli_net::api::MessageId;
    use musli_net::protocol::{ChannelId, RequestHeader, ResponseHeader, VERSION};
    use tokio::net::TcpStream;

    use crate::TIMEOUT;
    use tokio_tungstenite029::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite029::tungstenite::protocol::frame::coding::CloseCode;
    use tokio_tungstenite029::tungstenite::{Message as WsMessage, Utf8Bytes};
    use tokio_tungstenite029::{MaybeTlsStream, WebSocketStream, connect_async};

    /// The tag byte which ends a block of binary headers.
    pub(crate) const END_OF_HEADERS: u8 = 0;

    /// The header ids the envelopes use, which the protocol pins.
    pub(crate) mod ids {
        pub(crate) const VERSION: u8 = 1;
        pub(crate) const SERIAL: u8 = 2;
        pub(crate) const ID: u8 = 3;
        pub(crate) const CHANNEL: u8 = 4;
        pub(crate) const APP: u8 = 5;

        pub(crate) const RESPONSE_SERIAL: u8 = 2;
        pub(crate) const RESPONSE_BROADCAST: u8 = 3;
        pub(crate) const RESPONSE_ERROR: u8 = 4;
        pub(crate) const RESPONSE_CHANNEL: u8 = 5;
        pub(crate) const RESPONSE_APP: u8 = 6;
    }

    /// Write one header of a binary envelope by hand.
    ///
    /// Doing this here rather than through the crate is the point: it is what
    /// pins the shape a peer written against the protocol has to produce.
    pub(crate) fn write_header(out: &mut Vec<u8>, id: u8, value: u32) {
        if value == 0 {
            return;
        }

        if let Ok(value) = u8::try_from(value) {
            out.push(id);
            out.push(value);
        } else if let Ok(value) = u16::try_from(value) {
            out.push(id | (1 << 6));
            out.extend_from_slice(&value.to_le_bytes());
        } else {
            out.push(id | (2 << 6));
            out.extend_from_slice(&value.to_le_bytes());
        }
    }

    /// Write one byte-slice header of a binary envelope by hand.
    pub(crate) fn write_bytes_header(out: &mut Vec<u8>, id: u8, bytes: &[u8]) {
        out.push(id | (3 << 6));
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }

    /// Write one optional `MessageId` header of a binary envelope by hand.
    pub(crate) fn write_id_header(out: &mut Vec<u8>, id: u8, value: Option<MessageId>) {
        if let Some(value) = value {
            write_bytes_header(out, id, value.as_bytes());
        }
    }

    /// The `u16` a channel id is carried as on the wire.
    ///
    /// The id is opaque, but it encodes transparently as the `u16` it wraps.
    pub(crate) fn channel_raw(channel: ChannelId) -> u16 {
        let bytes = musli::storage::to_vec(&channel).expect("Failed to encode channel");
        musli::storage::from_slice(&bytes).expect("Failed to decode channel")
    }

    /// Read a response envelope by hand, returning it and where the body starts.
    fn read_envelope(bytes: &[u8]) -> (ResponseHeader, usize) {
        let mut header = ResponseHeader {
            version: 0,
            serial: 0,
            broadcast: None,
            error: 0,
            channel: ChannelId::NONE,
            app: 0,
        };

        let mut at = 0;

        loop {
            let tag = bytes[at];
            at += 1;

            if tag == END_OF_HEADERS {
                break;
            }

            let id = tag & 0b0011_1111;

            match tag >> 6 {
                class @ (0..=2) => {
                    let width = match class {
                        0 => 1,
                        1 => 2,
                        _ => 4,
                    };

                    let mut value = [0; 4];
                    value[..width].copy_from_slice(&bytes[at..at + width]);
                    let value = u32::from_le_bytes(value);
                    at += width;

                    match id {
                        ids::VERSION => header.version = value,
                        ids::RESPONSE_SERIAL => header.serial = value,
                        ids::RESPONSE_ERROR => header.error = value as u8,
                        ids::RESPONSE_CHANNEL => header.channel = ChannelId::from_u16(value as u16),
                        ids::RESPONSE_APP => header.app = value,
                        id => panic!("Unknown integer response header {id}"),
                    }
                }
                _ => {
                    let len = usize::from(bytes[at]);
                    at += 1;
                    let value = core::str::from_utf8(&bytes[at..at + len]).expect("Invalid UTF-8");
                    at += len;

                    match id {
                        ids::RESPONSE_BROADCAST => {
                            header.broadcast =
                                Some(MessageId::new(value).expect("Invalid message id"));
                        }
                        id => panic!("Unknown byte response header {id}"),
                    }
                }
            }
        }

        (header, at)
    }

    /// One binary frame received from the server, split into its fixed envelope
    /// and whatever body followed it.
    pub(crate) struct Frame {
        pub(crate) header: ResponseHeader,
        bytes: Bytes,
        at: usize,
    }

    impl Frame {
        /// The body of the frame.
        pub(crate) fn body(&self) -> &[u8] {
            &self.bytes[self.at..]
        }

        /// Decode the negotiated [`Format`] echoed in a binary `$negotiate`
        /// reply body.
        pub(crate) fn negotiated_format(&self) -> Option<Format> {
            let (mime, _) = musli_net::format::decode_negotiate_metadata(
                musli_net::protocol::Mode::Binary,
                self.body(),
            )
            .expect("Invalid negotiate reply metadata");
            mime.as_deref().and_then(Format::from_mime_type)
        }
    }

    pub(crate) struct RawClient {
        socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    }

    impl RawClient {
        /// Open a websocket connection without saying anything over it.
        pub(crate) async fn connect(url: &str) -> Self {
            let (socket, _) = connect_async(url).await.expect("Failed to connect");
            Self { socket }
        }

        /// Send an envelope with no body.
        pub(crate) async fn send(&mut self, header: RequestHeader) {
            self.send_with_body(header, &[]).await;
        }

        /// Send an envelope followed by `body`.
        pub(crate) async fn send_with_body(&mut self, header: RequestHeader, body: &[u8]) {
            let mut data = Vec::new();

            write_header(&mut data, ids::VERSION, header.version);
            write_header(&mut data, ids::SERIAL, header.serial);
            write_id_header(&mut data, ids::ID, header.id);
            write_header(
                &mut data,
                ids::CHANNEL,
                u32::from(channel_raw(header.channel)),
            );
            write_header(&mut data, ids::APP, header.app);

            data.push(END_OF_HEADERS);
            data.extend_from_slice(body);
            self.send_raw(data).await;
        }

        /// Send an envelope built out of raw header bytes, so a test can write
        /// something the crate never would.
        pub(crate) async fn send_headers(&mut self, headers: &[u8]) {
            let mut data = headers.to_vec();
            data.push(END_OF_HEADERS);
            self.send_raw(data).await;
        }

        /// Ask the server to use `format` for the rest of the connection.
        pub(crate) async fn negotiate(&mut self, serial: u32, format: Format) {
            self.negotiate_app(serial, format, 0).await;
        }

        /// Ask the server to use `format`, stating application version `app`.
        pub(crate) async fn negotiate_app(&mut self, serial: u32, format: Format, app: u32) {
            let mut body = Vec::new();
            musli_net::format::encode_negotiate_metadata(
                musli_net::protocol::Mode::Binary,
                Some(format.mime_type()),
                None,
                &mut body,
            )
            .expect("Failed to encode negotiate metadata");

            self.send_with_body(
                RequestHeader {
                    version: VERSION,
                    serial,
                    id: Some(musli_net::protocol::NEGOTIATE),
                    channel: ChannelId::NONE,
                    app,
                },
                &body,
            )
            .await;
        }

        /// Ask the server to use `format` in text mode, by hand.
        ///
        /// Spelling the envelope out here rather than going through the crate
        /// is the point: it is what pins the shape a hand-written client has to
        /// produce.
        pub(crate) async fn negotiate_text(&mut self, serial: u32, format: Format) {
            self.send_text(&format!(
                "version: {VERSION}\nserial: {serial}\nid: {}\nchannel: 0\n\n$content-type: {}\n",
                musli_net::protocol::NEGOTIATE,
                format.mime_type()
            ))
            .await;
        }

        /// Send a text frame verbatim.
        pub(crate) async fn send_text(&mut self, text: &str) {
            self.send_message(WsMessage::Text(Utf8Bytes::from(text)))
                .await;
        }

        /// Receive the next text frame verbatim, ignoring keepalive traffic.
        pub(crate) async fn text_frame(&mut self) -> String {
            loop {
                let message = timeout!(self.next()).expect("Connection closed unexpectedly");

                match message {
                    WsMessage::Text(text) => return text.as_str().to_owned(),
                    WsMessage::Ping(..) | WsMessage::Pong(..) => continue,
                    message => panic!("Expected a text frame, got {message:?}"),
                }
            }
        }

        async fn send_raw(&mut self, data: Vec<u8>) {
            self.send_message(WsMessage::Binary(Bytes::from(data)))
                .await;
        }

        /// Send a ping carrying `data`.
        pub(crate) async fn ping(&mut self, data: &'static [u8]) {
            self.send_message(WsMessage::Ping(Bytes::from_static(data)))
                .await;
        }

        async fn send_message(&mut self, message: WsMessage) {
            poll_fn(|cx| Pin::new(&mut self.socket).poll_ready(cx))
                .await
                .expect("Socket is not ready");

            Pin::new(&mut self.socket)
                .start_send(message)
                .expect("Failed to send");

            poll_fn(|cx| Pin::new(&mut self.socket).poll_flush(cx))
                .await
                .expect("Failed to flush");
        }

        /// Receive the next message, whatever it is.
        async fn next(&mut self) -> Option<WsMessage> {
            let message = poll_fn(|cx| Pin::new(&mut self.socket).poll_next(cx)).await?;
            Some(message.expect("Socket error"))
        }

        /// Receive the next frame, ignoring keepalive traffic.
        pub(crate) async fn frame(&mut self) -> Frame {
            loop {
                let message = timeout!(self.next()).expect("Connection closed unexpectedly");

                let bytes = match message {
                    WsMessage::Binary(bytes) => bytes,
                    WsMessage::Ping(..) | WsMessage::Pong(..) => continue,
                    message => panic!("Unexpected message: {message:?}"),
                };

                let (header, at) = read_envelope(&bytes);
                return Frame { header, bytes, at };
            }
        }

        /// Receive every pong up until the next frame.
        pub(crate) async fn pongs(&mut self) -> Vec<Bytes> {
            let mut pongs = Vec::new();

            loop {
                match timeout!(self.next()).expect("Connection closed unexpectedly") {
                    WsMessage::Binary(..) => return pongs,
                    WsMessage::Pong(data) => pongs.push(data),
                    WsMessage::Ping(..) => continue,
                    message => panic!("Unexpected message: {message:?}"),
                }
            }
        }

        /// Close the connection and return the code the server answers with.
        pub(crate) async fn close(mut self) -> Option<u16> {
            let frame = CloseFrame {
                code: CloseCode::Normal,
                reason: Utf8Bytes::from_static("done"),
            };

            self.send_message(WsMessage::Close(Some(frame))).await;

            loop {
                match timeout!(self.next())? {
                    WsMessage::Close(frame) => return frame.map(|f| u16::from(f.code)),
                    _ => continue,
                }
            }
        }

        /// Assert that the server sends no frame for the given duration.
        ///
        /// Keepalive traffic is allowed, since it carries nothing that depends
        /// on the format.
        pub(crate) async fn expect_silence(&mut self, duration: Duration) {
            let deadline = tokio::time::Instant::now() + duration;

            loop {
                let message = match tokio::time::timeout_at(deadline, self.next()).await {
                    Ok(message) => message.expect("Connection closed unexpectedly"),
                    // NB: The timeout elapsing is the outcome being asserted.
                    Err(..) => return,
                };

                match message {
                    WsMessage::Ping(..) | WsMessage::Pong(..) => continue,
                    message => panic!("The server sent {message:?} before the format was agreed"),
                }
            }
        }

        /// Wait for the server to close the connection and return the close
        /// code it used.
        pub(crate) async fn expect_close(mut self) -> Option<u16> {
            loop {
                let message = timeout!(self.next())?;

                match message {
                    WsMessage::Close(frame) => return frame.map(|f| u16::from(f.code)),
                    WsMessage::Ping(..) | WsMessage::Pong(..) => continue,
                    message => panic!("Expected a close, got {message:?}"),
                }
            }
        }
    }
}

/// A websocket server which speaks the wire protocol by hand, so a test can
/// send the client something the crate never would.
mod raw_server {
    use core::future::poll_fn;
    use core::pin::Pin;

    use bytes::Bytes;
    use futures_core03::Stream;
    use futures_sink03::Sink;
    use musli_net::api::MessageId;
    use musli_net::protocol::{Mode, ResponseHeader, VERSION};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite029::WebSocketStream;
    use tokio_tungstenite029::tungstenite::Message as WsMessage;

    use crate::TIMEOUT;
    use crate::raw::{END_OF_HEADERS, ids, write_header, write_id_header};

    pub(crate) struct RawServer {
        listener: TcpListener,
    }

    impl RawServer {
        pub(crate) async fn bind() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("Failed to bind");
            Self { listener }
        }

        pub(crate) fn url(&self) -> String {
            let addr = self.listener.local_addr().expect("No local address");
            format!("ws://{addr}/ws")
        }

        /// Accept one connection and take it through the hello and the format
        /// negotiation, accepting whatever format the client asks for.
        pub(crate) async fn accept(&self) -> RawPeer {
            let mut peer = self.accept_hello(0).await;
            let (serial, content_type, _) = peer.negotiation().await;
            peer.ack(serial, content_type.as_deref()).await;
            peer
        }

        /// Accept one connection and send the hello, stating application
        /// version `app`, but leave the negotiation to the caller.
        pub(crate) async fn accept_hello(&self, app: u32) -> RawPeer {
            let stream = self.accept_stream().await;
            Self::handshake(stream, app).await
        }

        /// Accept one connection, but leave the websocket handshake to the
        /// caller, so that the client keeps waiting for it.
        pub(crate) async fn accept_stream(&self) -> TcpStream {
            let (stream, _) = timeout!(self.listener.accept()).expect("Failed to accept");
            stream
        }

        /// Perform the websocket handshake over `stream` and send the hello.
        pub(crate) async fn handshake(stream: TcpStream, app: u32) -> RawPeer {
            let socket =
                timeout!(tokio_tungstenite029::accept_async(stream)).expect("Failed handshake");
            let mut peer = RawPeer { socket };

            let mut hello = Vec::new();
            write_header(&mut hello, ids::VERSION, VERSION);
            write_id_header(
                &mut hello,
                ids::RESPONSE_BROADCAST,
                Some(musli_net::protocol::SERVER_HELLO),
            );
            write_header(&mut hello, ids::RESPONSE_APP, app);
            hello.push(END_OF_HEADERS);
            peer.send(hello).await;
            peer
        }
    }

    pub(crate) struct RawPeer {
        socket: WebSocketStream<TcpStream>,
    }

    impl RawPeer {
        /// Receive the negotiation, returning its serial, the `$content-type`
        /// it asks for and the application version it states.
        pub(crate) async fn negotiation(&mut self) -> (u32, Option<String>, u32) {
            let (serial, id, app, body) = self.request_full().await;
            assert_eq!(id, Some(musli_net::protocol::NEGOTIATE));
            let (content_type, _) =
                musli_net::format::decode_negotiate_metadata(Mode::Binary, &body)
                    .expect("Invalid negotiate metadata");
            (serial, content_type, app)
        }

        /// Accept the negotiation `serial` with optional echoed `$content-type`.
        pub(crate) async fn ack(&mut self, serial: u32, content_type: Option<&str>) {
            let mut data = Vec::new();
            write_header(&mut data, ids::VERSION, VERSION);
            write_header(&mut data, ids::RESPONSE_SERIAL, serial);
            data.push(END_OF_HEADERS);

            if let Some(content_type) = content_type {
                musli_net::format::encode_negotiate_metadata(
                    Mode::Binary,
                    Some(content_type),
                    None,
                    &mut data,
                )
                .expect("Failed to encode negotiate reply");
            }

            self.send(data).await;
        }

        /// Answer `serial` with an empty body over `channel`.
        pub(crate) async fn respond(&mut self, serial: u32, channel: u32) {
            let mut data = Vec::new();
            write_header(&mut data, ids::VERSION, VERSION);
            write_header(&mut data, ids::RESPONSE_SERIAL, serial);
            write_header(&mut data, ids::RESPONSE_CHANNEL, channel);
            data.push(END_OF_HEADERS);
            self.send(data).await;
        }

        /// Send a broadcast with an empty body.
        pub(crate) async fn broadcast(&mut self, id: MessageId) {
            let mut data = Vec::new();
            write_header(&mut data, ids::VERSION, VERSION);
            write_id_header(&mut data, ids::RESPONSE_BROADCAST, Some(id));
            data.push(END_OF_HEADERS);
            self.send(data).await;
        }

        /// Receive a request to open a channel and answer it with `channel`.
        pub(crate) async fn open_channel(&mut self, channel: u32) {
            let (serial, id) = self.request().await;
            assert_eq!(id, Some(musli_net::protocol::CONNECT));
            self.respond(serial, channel).await;
        }

        /// Wait for the client to go away, ignoring keepalive traffic.
        pub(crate) async fn expect_closed(&mut self) {
            loop {
                let message = timeout!(poll_fn(|cx| Pin::new(&mut self.socket).poll_next(cx)));

                match message {
                    None | Some(Err(..)) | Some(Ok(WsMessage::Close(..))) => return,
                    Some(Ok(WsMessage::Ping(..) | WsMessage::Pong(..))) => continue,
                    Some(Ok(message)) => panic!("Expected the client to close, got {message:?}"),
                }
            }
        }

        /// Receive the next request and return its serial.
        pub(crate) async fn request_serial(&mut self) -> u32 {
            self.request().await.0
        }

        /// Answer `serial` with a typed error whose body is `body`.
        pub(crate) async fn typed_error(&mut self, serial: u32, body: &[u8]) {
            let mut data = Vec::new();
            write_header(&mut data, ids::VERSION, VERSION);
            write_header(&mut data, ids::RESPONSE_SERIAL, serial);
            write_header(
                &mut data,
                ids::RESPONSE_ERROR,
                u32::from(ResponseHeader::TYPED_ERROR_MESSAGE),
            );
            data.push(END_OF_HEADERS);
            data.extend_from_slice(body);
            self.send(data).await;
        }

        /// Receive the next binary request, returning its serial and id.
        pub(crate) async fn request(&mut self) -> (u32, Option<MessageId>) {
            let (serial, id, _, _) = self.request_full().await;
            (serial, id)
        }

        /// Receive the next binary request, returning its serial, id,
        /// application version, and body bytes.
        async fn request_full(&mut self) -> (u32, Option<MessageId>, u32, Vec<u8>) {
            let bytes = loop {
                let message = timeout!(poll_fn(|cx| Pin::new(&mut self.socket).poll_next(cx)))
                    .expect("Connection closed")
                    .expect("Socket error");

                match message {
                    WsMessage::Binary(bytes) => break bytes,
                    WsMessage::Ping(..) | WsMessage::Pong(..) => continue,
                    message => panic!("Unexpected message: {message:?}"),
                }
            };

            let (mut serial, mut id, mut app) = (0, None, 0);
            let mut at = 0;

            loop {
                let tag = bytes[at];
                at += 1;

                if tag == END_OF_HEADERS {
                    break;
                }

                let header_id = tag & 0b0011_1111;

                match tag >> 6 {
                    class @ (0..=2) => {
                        let width = [1, 2, 4][usize::from(class)];
                        let mut value = [0; 4];
                        value[..width].copy_from_slice(&bytes[at..at + width]);
                        at += width;
                        let value = u32::from_le_bytes(value);

                        match header_id {
                            ids::SERIAL => serial = value,
                            ids::APP => app = value,
                            _ => {}
                        }
                    }
                    _ => {
                        let len = usize::from(bytes[at]);
                        at += 1;
                        let value =
                            core::str::from_utf8(&bytes[at..at + len]).expect("Invalid UTF-8");
                        at += len;

                        if header_id == ids::ID {
                            id = Some(MessageId::new(value).expect("Invalid message id"));
                        }
                    }
                }
            }

            (serial, id, app, bytes[at..].to_vec())
        }

        async fn send(&mut self, data: Vec<u8>) {
            let message = WsMessage::Binary(Bytes::from(data));

            poll_fn(|cx| Pin::new(&mut self.socket).poll_ready(cx))
                .await
                .expect("Socket is not ready");

            Pin::new(&mut self.socket)
                .start_send(message)
                .expect("Failed to send");

            poll_fn(|cx| Pin::new(&mut self.socket).poll_flush(cx))
                .await
                .expect("Failed to flush");
        }
    }
}

/// The close code a websocket peer uses to report a protocol violation.
const CLOSE_PROTOCOL_ERROR: u16 = 1002;

/// Nothing at all may reach a client which has not agreed on a format, not even
/// a broadcast the application asked for while the handshake was in flight.
#[tokio::test]
async fn nothing_is_sent_before_the_format_is_negotiated() {
    use musli_net::api::Broadcast;

    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    // The hello is the one thing the server may send unprompted, and it
    // deliberately carries no body so no format applies to it.
    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );
    assert!(frame.body().is_empty());

    // Receiving the hello proves the connection task is subscribed, so these
    // ticks are seen by a connection which has not negotiated yet.
    for tick in 0..4 {
        server.tick(tick);
    }

    raw.expect_silence(Duration::from_millis(500)).await;

    // Negotiating releases them, and every one arrives in the format that was
    // just agreed rather than the default.
    raw.negotiate(7, Format::Json).await;

    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 7);
    assert_eq!(frame.header.broadcast, None);
    assert_eq!(frame.header.error, 0);
    assert_eq!(frame.negotiated_format(), Some(Format::Json));

    for tick in 0..4 {
        let frame = raw.frame().await;

        assert_eq!(
            frame.header.broadcast,
            Some(<api::Tick as Broadcast>::ID),
            "Expected the broadcast for tick {tick}"
        );

        let decoded: api::TickEvent<'_> =
            musli::json::from_slice(frame.body()).expect("A broadcast must use negotiated JSON");
        assert_eq!(decoded.tick, tick);
    }

    server.shutdown().await;
}

/// Every message other than a negotiation is a protocol violation while the
/// format is still undecided.
async fn first_message_is_rejected(id: MessageId) {
    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.send(musli_net::protocol::RequestHeader {
        version: musli_net::protocol::VERSION,
        serial: 1,
        id: Some(id),
        channel: ChannelId::NONE,
        app: 0,
    })
    .await;

    assert_eq!(
        raw.expect_close().await,
        Some(CLOSE_PROTOCOL_ERROR),
        "Message id {id} must not be accepted before negotiating"
    );

    server.shutdown().await;
}

#[tokio::test]
async fn a_request_before_negotiating_is_rejected() {
    use musli_net::api::Endpoint;

    first_message_is_rejected(<api::Hello as Endpoint>::ID).await;
}

#[tokio::test]
async fn opening_a_channel_before_negotiating_is_rejected() {
    first_message_is_rejected(musli_net::protocol::CONNECT).await;
}

/// The format is settled once and for all by the connection step, so a second
/// negotiation is refused rather than silently moving it.
#[tokio::test]
async fn the_format_cannot_be_renegotiated() {
    use musli_net::api::Broadcast;
    use musli_net::protocol::ErrorMessage;

    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.negotiate(1, Format::Wire).await;

    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 1);
    assert_eq!(frame.negotiated_format(), Some(Format::Wire));

    raw.negotiate(2, Format::Json).await;

    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 2);
    assert_eq!(
        frame.header.error,
        musli_net::protocol::ResponseHeader::ERROR_MESSAGE
    );

    let error: ErrorMessage<'_> = musli::wire::from_slice(frame.body()).expect("Failed to decode");

    assert!(
        error.message.contains("already been negotiated"),
        "Unexpected error: {}",
        error.message
    );

    // The connection is still usable, and still on the format it first agreed
    // to rather than the one it was just refused.
    server.tick(1);

    let frame = raw.frame().await;
    assert_eq!(frame.header.broadcast, Some(<api::Tick as Broadcast>::ID));
    let decoded: api::TickEvent<'_> =
        musli::wire::from_slice(frame.body()).expect("Broadcast must still use wire format");
    assert_eq!(decoded.tick, 1);

    server.shutdown().await;
}

/// A text mode connection has to be readable by hand from end to end, which is
/// the whole reason the mode exists.
#[tokio::test]
async fn text_frames_are_readable_by_hand() {
    use musli_net::api::Broadcast;

    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    // The hello precedes the negotiation, so it is still a binary frame.
    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.negotiate_text(1, Format::Json).await;

    // The acknowledgement comes back as text, which is what tells a client the
    // server settled on the mode it asked for.
    let text = raw.text_frame().await;

    assert_eq!(
        text,
        format!(
            "version: {}\nserial: 1\nbroadcast:\nerror: 0\nchannel: 0\napp: 0\n\n$content-type: {}\n",
            musli_net::protocol::VERSION,
            Format::Json.mime_type()
        )
    );

    // A broadcast carries its body in the same frame, after the empty line.
    server.tick(7);

    let text = raw.text_frame().await;

    let (envelope, body) = text
        .split_once("\n\n")
        .expect("The envelope must be terminated by an empty line");

    let fields = envelope
        .lines()
        .map(|line| {
            let (k, v) = line
                .split_once(':')
                .expect("Every line is `<key>: <value>`");
            (k.trim(), v.trim())
        })
        .collect::<std::collections::HashMap<_, _>>();

    assert_eq!(
        fields.get("broadcast").copied(),
        Some(<api::Tick as Broadcast>::ID.as_str())
    );

    assert_eq!(body, r#"{"message":"tick","tick":7,"channel":0}"#);

    server.shutdown().await;
}

/// A ping is answered with one pong, both before and after the format has been
/// negotiated.
#[tokio::test]
async fn a_ping_is_answered_once() {
    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.ping(b"a").await;
    raw.ping(b"b").await;
    raw.negotiate(1, Format::Wire).await;
    assert_eq!(raw.pongs().await, ["a", "b"]);

    raw.ping(b"c").await;
    raw.ping(b"d").await;
    raw.send(musli_net::protocol::RequestHeader {
        version: musli_net::protocol::VERSION,
        serial: 2,
        id: Some(musli_net::protocol::CONNECT),
        channel: ChannelId::NONE,
        app: 0,
    })
    .await;
    assert_eq!(raw.pongs().await, ["c", "d"]);

    server.shutdown().await;
}

/// A server which has as many handlers running as it may stops reading, and with
/// it stops seeing pongs, which must not get the peer disconnected.
#[tokio::test]
async fn running_handlers_do_not_time_out_the_connection() {
    async fn upgrade(ws: WebSocketUpgrade, State(handler): State<TestHandler>) -> Response {
        ws.on_upgrade(move |socket| async move {
            let Ok(mut server) = musli_net::axum08::server(socket, handler)
                .max_in_flight(1)
                .ping_interval(Duration::from_millis(100))
                .close_timeout(Duration::from_millis(500))
                .connect()
                .await
            else {
                return;
            };

            _ = server.run().await;
        })
    }

    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .expect("Failed to bind");
    let addr = listener.local_addr().expect("Missing local address");

    let (events, _events) = mpsc::unbounded_channel();
    let app = Router::new().route("/ws", any(upgrade).with_state(TestHandler { events }));

    let task = tokio::spawn(async move {
        _ = axum::serve(listener, app).await;
    });

    let url = format!("ws://{addr}/ws");
    let client = TestClient::builder(&url, false, Format::DEFAULT, Mode::DEFAULT);
    let handle = client.open().await.clone();

    let request = tokio::spawn({
        let handle = handle.clone();
        async move { handle.call(api::HangRequest).await }
    });

    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(handle.state(), ClientState::Open);
    assert!(!request.is_finished());

    client.close().await;
    _ = timeout!(request);
    task.abort();
}

/// The channel of a request says who made it, so a client cannot make one over
/// a channel which belongs to another connection, or one it has closed.
#[tokio::test]
async fn a_request_over_a_channel_which_is_not_open_is_refused() {
    use musli_net::protocol::{RequestHeader, VERSION};

    let mut server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let channel = timeout!(handle.channel()).expect("Failed to open channel");
    assert_eq!(server.event().await, Event::OpenChannel(channel.id()));

    let mut raw = raw::RawClient::connect(&server.url()).await;
    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );
    raw.negotiate(1, Format::Wire).await;
    assert_eq!(raw.frame().await.header.serial, 1);

    let request = |serial, id: MessageId, channel| RequestHeader {
        version: VERSION,
        serial,
        id: Some(id),
        channel,
        app: 0,
    };

    // NB: Reported as handled without a response, so the message of the error
    // tells whether the request reached the handler.
    let silent = <api::Silent as musli_net::api::Endpoint>::ID;
    let refused = "Channel is not open";
    let handled = format!("Handler for request `{silent}` wrote no response");

    let message = |frame: &raw::Frame| {
        assert_eq!(
            frame.header.error,
            musli_net::protocol::ResponseHeader::ERROR_MESSAGE
        );
        musli::wire::from_slice::<musli_net::protocol::ErrorMessage<'_>>(frame.body())
            .expect("Failed to decode error")
            .message
            .to_owned()
    };

    raw.send(request(2, silent, channel.id())).await;
    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 2);
    assert_eq!(message(&frame), refused);

    raw.send(request(3, musli_net::protocol::CONNECT, ChannelId::NONE))
        .await;
    let own = raw.frame().await.header.channel;
    assert_eq!(server.event().await, Event::OpenChannel(own));

    raw.send(request(4, silent, own)).await;
    assert_eq!(message(&raw.frame().await), handled);

    raw.send(request(5, musli_net::protocol::DISCONNECT, own))
        .await;
    raw.send(request(6, silent, own)).await;
    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 6);
    assert_eq!(message(&frame), refused);

    // No channel at all is fine.
    raw.send(request(7, silent, ChannelId::NONE)).await;
    assert_eq!(message(&raw.frame().await), handled);

    drop(channel);
    client.close().await;
    server.shutdown().await;
}

/// A client which closes the connection while broadcasts are on their way to it
/// is nothing out of the ordinary, and has its close frame answered.
#[tokio::test]
async fn closing_during_broadcasts_is_not_an_error() {
    let mut server = TestServer::new().await;

    for _ in 0..20 {
        let mut raw = raw::RawClient::connect(&server.url()).await;
        _ = raw.frame().await;
        raw.negotiate(1, Format::Wire).await;
        _ = raw.frame().await;

        for tick in 0..32 {
            server.tick(tick);
        }

        assert_eq!(raw.close().await, Some(1000));
    }

    server.expect_no_error().await;
    server.shutdown().await;
}

/// Once a mode is settled, a frame of the other type carries an envelope the
/// connection has no way to read, so it is a protocol violation.
#[tokio::test]
async fn a_frame_of_the_wrong_type_is_refused() {
    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.negotiate_text(1, Format::Json).await;
    _ = raw.text_frame().await;

    // Binary is what this connection is not speaking any more.
    raw.send(musli_net::protocol::RequestHeader {
        version: musli_net::protocol::VERSION,
        serial: 2,
        id: Some(musli_net::protocol::CONNECT),
        channel: ChannelId::NONE,
        app: 0,
    })
    .await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    server.shutdown().await;
}

/// A header this build does not know about means the peer is speaking a
/// protocol this one does not have, so the server refuses the session outright
/// rather than acting on the part of the message it happens to recognize.
#[tokio::test]
async fn an_unknown_header_is_refused_during_negotiation() {
    let mut server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    // A well formed negotiation with one header from a protocol this server
    // does not have. Everything else about it is something the server would
    // otherwise be happy to act on.
    let mut headers = Vec::new();
    raw::write_header(
        &mut headers,
        raw::ids::VERSION,
        musli_net::protocol::VERSION,
    );
    raw::write_header(&mut headers, raw::ids::SERIAL, 1);
    raw::write_id_header(
        &mut headers,
        raw::ids::ID,
        Some(musli_net::protocol::NEGOTIATE),
    );
    // Id 63 is never assigned, so no build ever knows it.
    raw::write_header(&mut headers, 63, 1);

    raw.send_headers(&headers).await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    let error = server.error().await;

    assert!(
        error.contains("does not know") && error.contains("63"),
        "The server has to say which header it does not know: {error}"
    );

    server.shutdown().await;
}

/// The same has to hold once the connection is up, not just during the
/// handshake.
#[tokio::test]
async fn an_unknown_header_is_refused_after_negotiation() {
    let mut server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.negotiate(1, Format::Wire).await;

    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 1);

    let mut headers = Vec::new();
    raw::write_header(
        &mut headers,
        raw::ids::VERSION,
        musli_net::protocol::VERSION,
    );
    raw::write_header(&mut headers, raw::ids::SERIAL, 2);
    raw::write_id_header(
        &mut headers,
        raw::ids::ID,
        Some(musli_net::protocol::CONNECT),
    );
    raw::write_header(&mut headers, 63, 1);

    raw.send_headers(&headers).await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    let error = server.error().await;

    assert!(
        error.contains("does not know") && error.contains("63"),
        "The server has to say which header it does not know: {error}"
    );

    server.shutdown().await;
}

/// An unknown header still has to be stepped over, or the reader would lose its
/// place and report something other than what is actually wrong.
///
/// Testing both a four-byte integer header and a length-prefixed byte header
/// ahead of known headers shows the position survives every header class.
#[tokio::test]
async fn an_unknown_header_is_skipped_before_it_is_reported() {
    for use_bytes in [false, true] {
        let mut server = TestServer::new().await;
        let mut raw = raw::RawClient::connect(&server.url()).await;

        let frame = raw.frame().await;
        assert_eq!(
            frame.header.broadcast,
            Some(musli_net::protocol::SERVER_HELLO)
        );

        let mut headers = Vec::new();
        raw::write_header(
            &mut headers,
            raw::ids::VERSION,
            musli_net::protocol::VERSION,
        );
        if use_bytes {
            raw::write_bytes_header(&mut headers, 63, b"future-value");
        } else {
            raw::write_header(&mut headers, 63, u32::MAX);
        }
        raw::write_header(&mut headers, raw::ids::SERIAL, 1);
        raw::write_id_header(
            &mut headers,
            raw::ids::ID,
            Some(musli_net::protocol::NEGOTIATE),
        );

        raw.send_headers(&headers).await;

        // Reporting the unknown header rather than a malformed envelope is what
        // shows the block was walked to its end.
        assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

        let error = server.error().await;

        assert!(
            error.contains("does not know") && error.contains("63"),
            "The server lost its place instead of skipping the header: {error}"
        );

        server.shutdown().await;
    }
}

/// The text spelling has to refuse an unknown header for the same reason the
/// binary one does.
#[tokio::test]
async fn an_unknown_text_header_is_refused() {
    let mut server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.send_text(&format!(
        "version: {}\nserial: 1\nid: {}\nfuture: 1\n\n",
        musli_net::protocol::VERSION,
        musli_net::protocol::NEGOTIATE,
    ))
    .await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    let error = server.error().await;

    assert!(
        error.contains("`future`"),
        "The server has to name the header it does not know: {error}"
    );

    server.shutdown().await;
}

/// A peer which states a protocol version this build does not have is refused
/// before it has been acted on at all.
///
/// The negotiation is the first thing the server hears, so this is as early as
/// a session can be rejected.
#[tokio::test]
async fn an_unsupported_version_is_refused() {
    let mut server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    // The version the server states is the one it speaks, which is what a
    // client checks before it says anything.
    assert_eq!(frame.header.version, musli_net::protocol::VERSION);

    // An otherwise perfectly good negotiation from a protocol this server does
    // not have.
    let mut headers = Vec::new();
    raw::write_header(
        &mut headers,
        raw::ids::VERSION,
        musli_net::protocol::VERSION + 1,
    );
    raw::write_header(&mut headers, raw::ids::SERIAL, 1);
    raw::write_id_header(
        &mut headers,
        raw::ids::ID,
        Some(musli_net::protocol::NEGOTIATE),
    );

    raw.send_headers(&headers).await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    let error = server.error().await;

    assert!(
        error.contains("different protocol")
            && error.contains(&(musli_net::protocol::VERSION + 1).to_string()),
        "The server has to say which version it was offered: {error}"
    );

    server.shutdown().await;
}

/// An envelope which states no version at all is refused for the same reason,
/// since a peer which does not say what it speaks has not been understood.
#[tokio::test]
async fn an_unstated_version_is_refused() {
    let mut server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    let mut headers = Vec::new();
    raw::write_header(&mut headers, raw::ids::SERIAL, 1);
    raw::write_id_header(
        &mut headers,
        raw::ids::ID,
        Some(musli_net::protocol::NEGOTIATE),
    );

    raw.send_headers(&headers).await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    let error = server.error().await;

    assert!(
        error.contains("different protocol"),
        "Unexpected error: {error}"
    );

    server.shutdown().await;
}

/// The version has to be checked once the session is up as well, not only
/// during the handshake.
#[tokio::test]
async fn an_unsupported_version_is_refused_after_negotiation() {
    let mut server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.negotiate(1, Format::Wire).await;

    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 1);
    assert_eq!(frame.header.version, musli_net::protocol::VERSION);

    let mut headers = Vec::new();
    raw::write_header(
        &mut headers,
        raw::ids::VERSION,
        musli_net::protocol::VERSION + 1,
    );
    raw::write_header(&mut headers, raw::ids::SERIAL, 2);
    raw::write_id_header(
        &mut headers,
        raw::ids::ID,
        Some(musli_net::protocol::CONNECT),
    );

    raw.send_headers(&headers).await;

    assert_eq!(raw.expect_close().await, Some(CLOSE_PROTOCOL_ERROR));

    let error = server.error().await;

    assert!(
        error.contains("different protocol"),
        "Unexpected error: {error}"
    );

    server.shutdown().await;
}

/// Every frame states the version, so a client can tell what it is talking to
/// from the very first thing it hears.
#[tokio::test]
async fn every_frame_states_the_version() {
    use musli_net::api::Broadcast;

    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    // The hello, which precedes everything.
    let frame = raw.frame().await;
    assert_eq!(frame.header.version, musli_net::protocol::VERSION);

    // The negotiation acknowledgement.
    raw.negotiate(1, Format::Wire).await;
    let frame = raw.frame().await;
    assert_eq!(frame.header.version, musli_net::protocol::VERSION);

    // A broadcast, which the server originates on its own.
    server.tick(3);
    let frame = raw.frame().await;
    assert_eq!(frame.header.broadcast, Some(<api::Tick as Broadcast>::ID));
    assert_eq!(frame.header.version, musli_net::protocol::VERSION);

    server.shutdown().await;
}

/// Bind a local port and release it again, so that nothing is listening on the
/// returned address.
async fn unused_addr() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind listener");
    listener.local_addr().expect("Failed to get local address")
}

/// A websocket established over a caller-supplied stream behaves like one
/// connected to the url. The url is only used for the handshake and never
/// connected to, and `open` is called again for every reconnect.
#[tokio::test]
async fn connect_with_a_caller_supplied_stream() {
    let server = TestServer::new().await;
    let addr = server.addr();
    let opened = Arc::new(AtomicUsize::new(0));

    let mut service = tungstenite029::connect_with("ws://never-connected.invalid/ws", {
        let opened = opened.clone();

        move || {
            opened.fetch_add(1, Ordering::SeqCst);
            TcpStream::connect(addr)
        }
    })
    .build();

    timeout!(service.try_connect()).expect("Failed to connect");
    assert_eq!(opened.load(Ordering::SeqCst), 1);

    // Already connected, so this does nothing.
    timeout!(service.try_connect()).expect("Failed to connect");
    assert_eq!(opened.load(Ordering::SeqCst), 1);

    let handle = service.handle().clone();

    let task = tokio::spawn(async move {
        service.run().await.expect("Client service failed");
    });

    timeout!(handle.wait_until_open()).expect("Failed to open connection");
    // The established connection is the one which is driven.
    assert_eq!(opened.load(Ordering::SeqCst), 1);

    let (message, _) = hello(&handle, "Over a stream").await;
    assert_eq!(message, "Over a stream");

    let mut states = handle.on_state_change();

    server.shutdown().await;
    assert!(timeout!(states.wait_until(ClientState::Closed)));

    let server = TestServer::bind(addr).await;
    assert!(timeout!(states.wait_until(ClientState::Open)));
    assert!(opened.load(Ordering::SeqCst) >= 2);

    let (message, _) = hello(&handle, "Reconnected").await;
    assert_eq!(message, "Reconnected");

    handle.close();
    timeout!(task).expect("Client task panicked");
    server.shutdown().await;
}

/// A websocket can be established over one half of an in-process duplex
/// stream, which is handed out once.
#[tokio::test]
async fn connect_with_an_in_process_duplex() {
    let server = TestServer::new().await;
    let addr = server.addr();

    let (ours, mut theirs) = tokio::io::duplex(1024);

    // Bridge the other half to the server, standing in for a service running
    // in-process.
    let bridge = tokio::spawn(async move {
        let mut tcp = TcpStream::connect(addr)
            .await
            .expect("Failed to connect bridge");
        _ = tokio::io::copy_bidirectional(&mut theirs, &mut tcp).await;
    });

    let mut stream = Some(ours);

    let mut service = tungstenite029::connect_with("ws://in-process.invalid/ws", move || {
        let stream = stream.take();

        async move {
            stream.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "Stream already used"))
        }
    })
    .reconnect(false)
    .build();

    timeout!(service.try_connect()).expect("Failed to connect");

    let handle = service.handle().clone();

    let task = tokio::spawn(async move {
        service.run().await.expect("Client service failed");
    });

    timeout!(handle.wait_until_open()).expect("Failed to open connection");

    let (message, _) = hello(&handle, "In process").await;
    assert_eq!(message, "In process");

    handle.close();
    timeout!(task).expect("Client task panicked");
    timeout!(bridge).expect("Bridge task panicked");
    server.shutdown().await;
}

/// `try_connect` returns the error `open` failed with to the caller, rather
/// than reporting it through `on_error` and retrying in the background.
#[tokio::test]
async fn try_connect_returns_the_open_error() {
    let opened = Arc::new(AtomicUsize::new(0));
    let errors = Arc::new(Mutex::new(Vec::new()));

    let mut service = tungstenite029::connect_with("ws://localhost/ws", {
        let opened = opened.clone();

        move || {
            opened.fetch_add(1, Ordering::SeqCst);

            async {
                Err::<TcpStream, _>(io::Error::new(
                    io::ErrorKind::ConnectionRefused,
                    "Nothing to connect to",
                ))
            }
        }
    })
    .on_error({
        let errors = errors.clone();
        move |error: client::Error| errors.lock().unwrap().push(error.to_string())
    })
    .build();

    let error = timeout!(service.try_connect()).expect_err("Expected connecting to fail");

    let source = core::error::Error::source(&error).expect("Missing transport error");

    let Some(tokio_tungstenite029::tungstenite::Error::Io(error)) =
        source.downcast_ref::<tokio_tungstenite029::tungstenite::Error>()
    else {
        panic!("Expected an IO error, got {source:?}");
    };

    assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
    assert_eq!(opened.load(Ordering::SeqCst), 1);
    assert!(errors.lock().unwrap().is_empty());

    // Nothing was established, so the caller can try again.
    timeout!(service.try_connect()).expect_err("Expected connecting to fail");
    assert_eq!(opened.load(Ordering::SeqCst), 2);
    assert!(errors.lock().unwrap().is_empty());
}

/// `try_connect` fails fast for a url nothing is listening on.
#[tokio::test]
async fn try_connect_fails_fast_without_a_server() {
    let addr = unused_addr().await;

    let errors = Arc::new(Mutex::new(Vec::new()));

    let mut service = tungstenite029::connect(format!("ws://{addr}/ws"))
        .on_error({
            let errors = errors.clone();
            move |error: client::Error| errors.lock().unwrap().push(error.to_string())
        })
        .build();

    timeout!(service.try_connect()).expect_err("Expected connecting to fail");
    assert!(errors.lock().unwrap().is_empty());
    assert!(!service.handle().is_open());
}

/// Channel ids are allocated from one pool for the whole process, so no two
/// connections hold the same id at the same time, not even connections to
/// different servers.
#[tokio::test]
async fn connections_never_share_a_live_channel_id() {
    use std::collections::BTreeSet;

    let server = TestServer::new().await;
    let other_server = TestServer::new().await;

    let first = TestClient::new(&server.url());
    let second = TestClient::new(&server.url());
    let third = TestClient::new(&other_server.url());

    let handles = [first.open().await, second.open().await, third.open().await];

    let mut ids = BTreeSet::new();
    let mut held = Vec::new();

    for _ in 0..16 {
        for handle in handles {
            let channel = timeout!(handle.channel()).expect("Failed to open channel");
            let id = channel.id();
            assert_ne!(id, ChannelId::NONE);
            assert!(ids.insert(id), "Channel id {id:?} is held twice");
            held.push(channel);
        }
    }

    drop(held);
    first.close().await;
    second.close().await;
    third.close().await;
    server.shutdown().await;
    other_server.shutdown().await;
}

/// A client can only close channels it opened itself. Closing one which belongs
/// to another connection must neither close it nor hand its id out again.
#[tokio::test]
async fn a_client_cannot_close_another_connections_channel() {
    use musli_net::protocol::{RequestHeader, VERSION};

    let mut server = TestServer::new().await;
    let client = TestClient::new(&server.url());
    let handle = client.open().await;

    let channel = timeout!(handle.channel()).expect("Failed to open channel");
    assert_eq!(server.event().await, Event::OpenChannel(channel.id()));

    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );

    raw.negotiate(1, Format::Wire).await;
    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 1);

    let request = |serial, id: MessageId, channel| RequestHeader {
        version: VERSION,
        serial,
        id: Some(id),
        channel,
        app: 0,
    };

    raw.send(request(2, musli_net::protocol::DISCONNECT, channel.id()))
        .await;
    raw.send(request(3, musli_net::protocol::CONNECT, ChannelId::NONE))
        .await;

    let frame = raw.frame().await;
    assert_eq!(frame.header.serial, 3);
    assert_eq!(frame.header.error, 0);

    let own = frame.header.channel;
    assert_ne!(own, ChannelId::NONE);
    assert_ne!(
        own,
        channel.id(),
        "The id of a live channel was handed out again"
    );

    // The handler never heard of the foreign close, only of the new channel.
    assert_eq!(server.event().await, Event::OpenChannel(own));

    // The channel the raw client tried to close still works.
    let packet = timeout!(
        channel
            .request()
            .body(api::HelloRequest {
                message: "Still open"
            })
            .send()
    )
    .expect("Hello request failed");

    assert_eq!(packet.channel(), channel.id());

    // Closing its own channel works as usual.
    raw.send(request(4, musli_net::protocol::DISCONNECT, own))
        .await;
    assert_eq!(server.event().await, Event::CloseChannel(own));

    let id = channel.id();
    drop(channel);
    assert_eq!(server.event().await, Event::CloseChannel(id));

    client.close().await;
    server.shutdown().await;
}

/// Build a client which states application version `app` and is driven in
/// the background, handing back what [`client::Service::run`] returned.
fn app_client(url: &str, app: u32) -> (Handle, JoinHandle<Result<(), client::Error>>) {
    let mut service = tungstenite029::connect(url).app_version(app).build();
    let handle = service.handle().clone();
    let task = tokio::spawn(async move { service.run().await });
    (handle, task)
}

/// The close code a server uses to refuse a client from another build.
const CLOSE_POLICY_VIOLATION: u16 = 1008;

/// Peers which state the same application version connect as usual.
#[tokio::test]
async fn matching_app_versions_open() {
    let server = TestServer::with_app_version(7).await;
    let (handle, task) = app_client(&server.url(), 7);

    timeout!(handle.wait_until_open()).expect("Failed to open connection");
    assert_eq!(handle.state(), ClientState::Open);

    let (message, _) = hello(&handle, "Hello!").await;
    assert_eq!(message, "Hello!");

    handle.close();
    timeout!(task)
        .expect("Client task panicked")
        .expect("Client failed");
    server.shutdown().await;
}

/// A client built against another version of the application's API is told
/// so, distinctly from a lost connection, and gives up rather than reconnect.
#[tokio::test]
async fn mismatched_app_versions_are_incompatible() {
    let mut server = TestServer::with_app_version(8).await;
    let (handle, task) = app_client(&server.url(), 7);

    let error = timeout!(handle.wait_until_open()).expect_err("Must not open");
    assert!(error.is_incompatible(), "{error}");

    // NB: Reconnecting is enabled, and still the service stops.
    let error = timeout!(task)
        .expect("Client task panicked")
        .expect_err("Client must fail");
    assert!(error.is_incompatible(), "{error}");

    assert_eq!(
        handle.state(),
        ClientState::Incompatible {
            server: 8,
            client: 7
        }
    );

    // The server heard which version the client states.
    assert_eq!(
        server.error().await,
        "Client states application version 7, this server states 8"
    );

    server.shutdown().await;
}

/// The check only applies when both peers state a version, so a peer which
/// does not opt in behaves as it always has.
#[tokio::test]
async fn an_unstated_app_version_is_not_checked() {
    // The server states one, the client does not.
    let server = TestServer::with_app_version(8).await;
    let client = TestClient::new(&server.url());
    let (message, _) = hello(client.open().await, "Hello!").await;
    assert_eq!(message, "Hello!");
    client.close().await;
    server.shutdown().await;

    // The client states one, the server does not.
    let server = TestServer::new().await;
    let (handle, task) = app_client(&server.url(), 7);
    timeout!(handle.wait_until_open()).expect("Failed to open connection");
    let (message, _) = hello(&handle, "Hello!").await;
    assert_eq!(message, "Hello!");
    handle.close();
    timeout!(task)
        .expect("Client task panicked")
        .expect("Client failed");
    server.shutdown().await;
}

/// The server states its application version in the hello, ahead of anything
/// the client has to agree to, and refuses a client which states another.
#[tokio::test]
async fn the_server_refuses_another_app_version() {
    let mut server = TestServer::with_app_version(8).await;

    let mut raw = raw::RawClient::connect(&server.url()).await;
    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );
    assert_eq!(frame.header.app, 8);

    raw.negotiate_app(1, Format::DEFAULT, 7).await;
    assert_eq!(raw.expect_close().await, Some(CLOSE_POLICY_VIOLATION));

    assert_eq!(
        server.error().await,
        "Client states application version 7, this server states 8"
    );

    // The same version, or none at all, is accepted.
    for app in [8, 0] {
        let mut raw = raw::RawClient::connect(&server.url()).await;
        let frame = raw.frame().await;
        assert_eq!(frame.header.app, 8);

        raw.negotiate_app(1, Format::DEFAULT, app).await;

        let frame = raw.frame().await;
        assert_eq!(frame.header.serial, 1);
        assert_eq!(frame.header.error, 0);
        assert_eq!(frame.header.app, 0, "Only the hello states the version");
    }

    server.shutdown().await;
}

/// A server which states no application version leaves the header out of the
/// hello entirely, so the frame is what it always was.
#[tokio::test]
async fn an_unstated_app_version_is_not_written() {
    let server = TestServer::new().await;
    let mut raw = raw::RawClient::connect(&server.url()).await;

    let frame = raw.frame().await;
    assert_eq!(
        frame.header.broadcast,
        Some(musli_net::protocol::SERVER_HELLO)
    );
    assert_eq!(frame.header.app, 0);

    server.shutdown().await;
}

/// The client states its application version in the negotiation, and finds
/// out about a mismatch from the hello of a server it has never talked to.
#[tokio::test]
async fn the_client_states_its_app_version() {
    let server = raw_server::RawServer::bind().await;
    let (handle, task) = app_client(&server.url(), 7);

    let mut peer = server.accept_hello(8).await;
    let (_, _, app) = peer.negotiation().await;
    assert_eq!(app, 7);

    let error = timeout!(task)
        .expect("Client task panicked")
        .expect_err("Client must fail");
    assert!(error.is_incompatible(), "{error}");
    assert_eq!(
        handle.state(),
        ClientState::Incompatible {
            server: 8,
            client: 7
        }
    );

    peer.expect_closed().await;
}

/// Endpoint lists from several `define!` blocks on one connection, routed to
/// the handler which knows them.
mod routing {
    use super::*;

    use musli_net::api::Id;
    use musli_net::ws::Handler;

    /// Which handler answered a request.
    const BY_APP: u8 = 1;
    const BY_AUTH: u8 = 2;

    /// A list shipped by a library, scoped with a namespace so it does not
    /// clash with the application's own names.
    pub mod auth {
        use musli::{Decode, Encode};
        use musli_net::{api, ws};

        #[derive(Debug, Encode, Decode)]
        pub struct LoginRequest<'de> {
            pub user: &'de str,
        }

        #[derive(Debug, Encode, Decode)]
        pub struct LoginResponse {
            pub ok: bool,
            pub by: u8,
        }

        api::define! {
            #![musli(namespace = "auth")]

            pub type Login;

            impl Endpoint for Login {
                impl<'de> Request for LoginRequest<'de>;
                type Response<'de> = LoginResponse;
            }
        }

        /// The handler the library ships for its list.
        #[derive(Clone)]
        pub struct AuthHandler {
            pub channels: tokio::sync::mpsc::UnboundedSender<(u8, musli_net::protocol::ChannelId)>,
        }

        impl ws::Handler for AuthHandler {
            type Id = Request;
            type Response = Result<bool, String>;

            async fn open_channel(&self, channel: musli_net::protocol::ChannelId) {
                _ = self.channels.send((super::BY_AUTH, channel));
            }

            async fn handle(
                &self,
                id: Self::Id,
                incoming: &mut ws::Incoming<'_>,
                outgoing: &mut ws::Outgoing<'_>,
            ) -> Self::Response {
                match id {
                    Request::Login => {
                        let Some(request) = incoming.read::<LoginRequest<'_>>() else {
                            return Ok(false);
                        };

                        if request.user == "intruder" {
                            return Err(String::from("Go away"));
                        }

                        outgoing.write(LoginResponse {
                            ok: request.user == "admin",
                            by: super::BY_AUTH,
                        });

                        Ok(true)
                    }
                    Request::Unknown(..) => Ok(false),
                }
            }
        }
    }

    /// The application's own list.
    pub mod app {
        use musli::{Decode, Encode};
        use musli_net::api;

        #[derive(Debug, Encode, Decode)]
        pub struct PingRequest;

        #[derive(Debug, Encode, Decode)]
        pub struct PingResponse {
            pub by: u8,
        }

        api::define! {
            pub type Ping;

            impl Endpoint for Ping {
                impl Request for PingRequest;
                type Response<'de> = PingResponse;
            }
        }
    }

    /// The application's list, including the library's.
    pub mod composed {
        use musli::{Decode, Encode};
        use musli_net::api;

        #[derive(Debug, Encode, Decode)]
        pub struct PingRequest;

        #[derive(Debug, Encode, Decode)]
        pub struct PingResponse {
            pub by: u8,
        }

        api::define! {
            pub type Ping;

            impl Endpoint for Ping {
                impl Request for PingRequest;
                type Response<'de> = PingResponse;
            }

            include super::auth as Auth;
        }
    }

    /// A list the server knows nothing about.
    pub mod stray {
        use musli::{Decode, Encode};
        use musli_net::api;

        #[derive(Debug, Encode, Decode)]
        pub struct StrayRequest;

        api::define! {
            #![musli(namespace = "stray")]

            pub type Stray;

            impl Endpoint for Stray {
                impl Request for StrayRequest;
                type Response<'de> = ();
            }
        }
    }

    /// The application's handler for its own list only, combined with the
    /// library's handler through `ws::Handler::or`.
    #[derive(Clone)]
    struct AppHandler {
        channels: mpsc::UnboundedSender<(u8, ChannelId)>,
    }

    impl ws::Handler for AppHandler {
        type Id = app::Request;
        type Response = Result<bool, String>;

        async fn open_channel(&self, channel: ChannelId) {
            _ = self.channels.send((BY_APP, channel));
        }

        async fn handle(
            &self,
            id: Self::Id,
            _: &mut ws::Incoming<'_>,
            outgoing: &mut ws::Outgoing<'_>,
        ) -> Self::Response {
            match id {
                app::Request::Ping => {
                    outgoing.write(app::PingResponse { by: BY_APP });
                    Ok(true)
                }
                app::Request::Unknown(..) => Ok(false),
            }
        }
    }

    /// The application's handler for the composed list, which passes the
    /// requests of the included list on to the library's handler.
    #[derive(Clone)]
    struct ComposedHandler {
        auth: auth::AuthHandler,
    }

    impl ws::Handler for ComposedHandler {
        type Id = composed::Request;
        type Response = Result<bool, String>;

        async fn handle(
            &self,
            id: Self::Id,
            incoming: &mut ws::Incoming<'_>,
            outgoing: &mut ws::Outgoing<'_>,
        ) -> Self::Response {
            match id {
                composed::Request::Ping => {
                    outgoing.write(composed::PingResponse { by: BY_APP });
                    Ok(true)
                }
                composed::Request::Auth(id) => self.auth.handle(id, incoming, outgoing).await,
                composed::Request::Unknown(..) => Ok(false),
            }
        }
    }

    /// Serve `handler` on a random local port, returning the websocket url.
    async fn serve<H>(handler: H) -> (String, JoinHandle<()>)
    where
        H: ws::Handler + Sync,
    {
        async fn upgrade<H>(ws: WebSocketUpgrade, State(handler): State<H>) -> Response
        where
            H: ws::Handler + Sync,
        {
            ws.on_upgrade(move |socket| async move {
                let Ok(mut server) = musli_net::axum08::server(socket, handler).connect().await
                else {
                    return;
                };

                _ = server.run().await;
            })
        }

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("Failed to bind");
        let addr = listener.local_addr().expect("Missing local address");

        let app = Router::new().route("/ws", any(upgrade::<H>).with_state(handler));

        let task = tokio::spawn(async move {
            _ = axum::serve(listener, app).await;
        });

        (format!("ws://{addr}/ws"), task)
    }

    async fn login(handle: &Handle, user: &str) -> Result<auth::LoginResponse, client::Error> {
        let packet = timeout!(handle.request().body(auth::LoginRequest { user }).send())?;
        packet.decode()
    }

    async fn ping(handle: &Handle) -> app::PingResponse {
        let packet =
            timeout!(handle.request().body(app::PingRequest).send()).expect("Ping request failed");
        packet.decode().expect("Failed to decode ping")
    }

    async fn stray(handle: &Handle) -> String {
        let error = timeout!(handle.request().body(stray::StrayRequest).send())
            .expect_err("Expected the stray request to fail");

        error
            .as_server_error()
            .expect("Expected a server reported error")
            .to_owned()
    }

    #[test]
    fn ids_route_to_the_handler_whose_list_knows_them() {
        type Routed = <ws::Or<AppHandler, auth::AuthHandler> as Handler>::Id;

        assert_eq!(
            Routed::from_id(app::Ping::ID),
            ws::Either::First(app::Request::Ping)
        );
        assert_eq!(
            Routed::from_id(auth::Login::ID),
            ws::Either::Second(auth::Request::Login)
        );
        assert_eq!(
            Routed::from_id(stray::Stray::ID),
            ws::Either::First(app::Request::Unknown(stray::Stray::ID))
        );
        assert_eq!(Routed::try_from_id(stray::Stray::ID), None);
        assert_eq!(Routed::from_id(auth::Login::ID).id(), auth::Login::ID);

        assert_eq!(
            composed::Request::from_id(auth::Login::ID),
            composed::Request::Auth(auth::Request::Login)
        );
        assert_eq!(
            composed::Request::from_id(stray::Stray::ID),
            composed::Request::Unknown(stray::Stray::ID)
        );
    }

    #[tokio::test]
    async fn or_routes_requests_to_the_handler_whose_list_knows_them() {
        let (channels, mut opened) = mpsc::unbounded_channel();

        let handler = AppHandler {
            channels: channels.clone(),
        }
        .or(auth::AuthHandler { channels });

        let (url, server) = serve(handler).await;
        let client = TestClient::new(&url);
        let handle = client.open().await;

        assert_eq!(ping(handle).await.by, BY_APP);

        let response = login(handle, "admin").await.expect("Login failed");
        assert!(response.ok);
        assert_eq!(response.by, BY_AUTH);

        // An error of the second handler reaches the client.
        let error = login(handle, "intruder")
            .await
            .expect_err("Expected the login to fail");
        assert_eq!(error.as_server_error(), Some("Go away"));

        // An id neither list knows is unsupported.
        let message = stray(handle).await;
        assert!(
            message.contains("No support for request"),
            "Unexpected error message: {message}"
        );

        // Both handlers are told about a channel, the first one first.
        let channel = timeout!(handle.channel()).expect("Failed to open channel");
        assert_eq!(timeout!(opened.recv()), Some((BY_APP, channel.id())));
        assert_eq!(timeout!(opened.recv()), Some((BY_AUTH, channel.id())));

        client.close().await;
        server.abort();
    }

    #[tokio::test]
    async fn composed_list_routes_included_requests() {
        let (channels, _opened) = mpsc::unbounded_channel();

        let handler = ComposedHandler {
            auth: auth::AuthHandler { channels },
        };

        let (url, server) = serve(handler).await;
        let client = TestClient::new(&url);
        let handle = client.open().await;

        let packet = timeout!(handle.request().body(composed::PingRequest).send())
            .expect("Ping request failed");
        let response = packet.decode().expect("Failed to decode ping");
        assert_eq!(response.by, BY_APP);

        let response = login(handle, "guest").await.expect("Login failed");
        assert!(!response.ok);
        assert_eq!(response.by, BY_AUTH);

        let message = stray(handle).await;
        assert!(
            message.contains("No support for request"),
            "Unexpected error message: {message}"
        );

        client.close().await;
        server.abort();
    }
}

/// Headers added to the websocket handshake through
/// `ServiceBuilder::header`, checked by a server which reads them from the
/// upgrade request.
mod headers {
    use super::*;

    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;

    /// The cookie the server requires on the upgrade.
    const COOKIE: &str = "session=4b0c2d";

    /// The authorization the server records next to the cookie.
    const AUTHORIZATION: &str = "Bearer 1a2b3c";

    /// The headers a server saw on one upgrade request.
    #[derive(Debug, PartialEq, Eq)]
    struct Seen {
        cookie: Option<String>,
        authorization: Option<String>,
        repeated: Vec<String>,
    }

    #[derive(Clone)]
    struct HeaderState {
        seen: mpsc::UnboundedSender<Seen>,
        handler: TestHandler,
        shutdown: watch::Receiver<bool>,
    }

    fn header(headers: &HeaderMap, name: &str) -> Option<String> {
        let value = headers.get(name)?;
        Some(value.to_str().expect("Header is not a string").to_owned())
    }

    /// Record the headers of the upgrade, and refuse it unless it carries the
    /// session cookie.
    async fn upgrade(
        ws: WebSocketUpgrade,
        headers: HeaderMap,
        State(state): State<HeaderState>,
    ) -> Response {
        let seen = Seen {
            cookie: header(&headers, "cookie"),
            authorization: header(&headers, "authorization"),
            repeated: headers
                .get_all("x-repeated")
                .iter()
                .map(|value| value.to_str().expect("Header is not a string").to_owned())
                .collect(),
        };

        let authorized = seen.cookie.as_deref() == Some(COOKIE);
        _ = state.seen.send(seen);

        if !authorized {
            return StatusCode::UNAUTHORIZED.into_response();
        }

        ws.on_upgrade(move |socket| async move {
            let mut shutdown = state.shutdown.clone();

            let Ok(mut server) = musli_net::axum08::server(socket, state.handler.clone())
                .connect()
                .await
            else {
                return;
            };

            tokio::select! {
                _ = shutdown.changed() => {}
                _ = server.run() => {}
            }
        })
    }

    /// A server which requires the session cookie on the upgrade.
    struct HeaderServer {
        addr: SocketAddr,
        seen: mpsc::UnboundedReceiver<Seen>,
        _events: mpsc::UnboundedReceiver<Event>,
        shutdown: watch::Sender<bool>,
        task: JoinHandle<()>,
    }

    impl HeaderServer {
        async fn new() -> Self {
            Self::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await
        }

        async fn bind(addr: SocketAddr) -> Self {
            let listener = TcpListener::bind(addr).await.expect("Failed to bind");
            let addr = listener.local_addr().expect("Missing local address");

            let (seen_tx, seen) = mpsc::unbounded_channel();
            let (events_tx, events) = mpsc::unbounded_channel();
            let (shutdown, shutdown_rx) = watch::channel(false);

            let state = HeaderState {
                seen: seen_tx,
                handler: TestHandler { events: events_tx },
                shutdown: shutdown_rx.clone(),
            };

            let app = Router::new().route("/ws", any(upgrade).with_state(state));

            let task = tokio::spawn(async move {
                let mut shutdown_rx = shutdown_rx;

                let result = axum::serve(listener, app)
                    .with_graceful_shutdown(async move {
                        while !*shutdown_rx.borrow_and_update() {
                            if shutdown_rx.changed().await.is_err() {
                                break;
                            }
                        }
                    })
                    .await;

                if let Err(error) = result {
                    tracing::error!("Serve error: {error}");
                }
            });

            Self {
                addr,
                seen,
                _events: events,
                shutdown,
                task,
            }
        }

        fn url(&self) -> String {
            format!("ws://{}/ws", self.addr)
        }

        /// The headers of the next upgrade request.
        async fn seen(&mut self) -> Seen {
            timeout!(self.seen.recv()).expect("Server is gone")
        }

        async fn shutdown(self) {
            _ = self.shutdown.send(true);
            timeout!(self.task).expect("Server task panicked");
        }
    }

    fn authorized() -> Seen {
        Seen {
            cookie: Some(COOKIE.to_owned()),
            authorization: Some(AUTHORIZATION.to_owned()),
            repeated: Vec::new(),
        }
    }

    /// Drive `service` in the background until it is closed.
    fn spawn(mut service: tungstenite029::prelude::ws::Service) -> (Handle, JoinHandle<()>) {
        let handle = service.handle().clone();

        let task = tokio::spawn(async move {
            service.run().await.expect("Client service failed");
        });

        (handle, task)
    }

    /// The headers reach the server on the upgrade, which accepts it, and are
    /// sent again when the service reconnects.
    #[tokio::test]
    async fn headers_are_sent_on_every_connect() {
        let mut server = HeaderServer::new().await;
        let addr = server.addr;

        let service = tungstenite029::connect(server.url())
            .header("Cookie", COOKIE)
            .header("Authorization", AUTHORIZATION)
            .build();

        let (handle, task) = spawn(service);

        timeout!(handle.wait_until_open()).expect("Failed to open connection");
        assert_eq!(server.seen().await, authorized());

        let (message, _) = hello(&handle, "Authorized").await;
        assert_eq!(message, "Authorized");

        let mut states = handle.on_state_change();
        server.shutdown().await;
        assert!(timeout!(states.wait_until(ClientState::Closed)));

        let mut server = HeaderServer::bind(addr).await;
        assert!(timeout!(states.wait_until(ClientState::Open)));
        assert_eq!(server.seen().await, authorized());

        let (message, _) = hello(&handle, "Reconnected").await;
        assert_eq!(message, "Reconnected");

        handle.close();
        timeout!(task).expect("Client task panicked");
        server.shutdown().await;
    }

    /// Headers are sent over a caller-supplied stream too, also across a
    /// reconnect.
    #[tokio::test]
    async fn headers_are_sent_over_a_caller_supplied_stream() {
        let mut server = HeaderServer::new().await;
        let addr = server.addr;

        let service =
            tungstenite029::connect_with("ws://localhost/ws", move || TcpStream::connect(addr))
                .header("Cookie", COOKIE)
                .header("Authorization", AUTHORIZATION)
                .build();

        let (handle, task) = spawn(service);

        timeout!(handle.wait_until_open()).expect("Failed to open connection");
        assert_eq!(server.seen().await, authorized());

        let mut states = handle.on_state_change();
        server.shutdown().await;
        assert!(timeout!(states.wait_until(ClientState::Closed)));

        let mut server = HeaderServer::bind(addr).await;
        assert!(timeout!(states.wait_until(ClientState::Open)));
        assert_eq!(server.seen().await, authorized());

        let (message, _) = hello(&handle, "Over a stream").await;
        assert_eq!(message, "Over a stream");

        handle.close();
        timeout!(task).expect("Client task panicked");
        server.shutdown().await;
    }

    /// Adding a header again adds another value instead of replacing it.
    #[tokio::test]
    async fn a_repeated_header_sends_every_value() {
        let mut server = HeaderServer::new().await;

        let mut service = tungstenite029::connect(server.url())
            .header("Cookie", COOKIE)
            .header("X-Repeated", "first")
            .header("x-repeated", "second")
            .reconnect(false)
            .build();

        timeout!(service.try_connect()).expect("Failed to connect");

        let seen = server.seen().await;
        assert_eq!(seen.repeated, ["first", "second"]);
        assert_eq!(seen.authorization, None);

        drop(service);
        server.shutdown().await;
    }

    /// Without the cookie the server refuses the upgrade, which is a failure
    /// to connect like any other.
    #[tokio::test]
    async fn the_upgrade_is_refused_without_the_cookie() {
        let mut server = HeaderServer::new().await;

        let mut service = tungstenite029::connect(server.url())
            .header("Cookie", "session=wrong")
            .reconnect(false)
            .build();

        let error =
            timeout!(service.try_connect()).expect_err("Expected the upgrade to be refused");
        assert!(!error.is_invalid_header());

        let source = core::error::Error::source(&error).expect("Missing transport error");
        assert!(source.to_string().contains("401"), "{source}");

        assert_eq!(server.seen().await.cookie.as_deref(), Some("session=wrong"));

        drop(service);
        server.shutdown().await;
    }

    /// Assert that a service with the given header fails without connecting,
    /// both through `try_connect` and `run`, and despite reconnecting being
    /// enabled.
    async fn assert_invalid_header(name: &str, value: &str) {
        // NB: Nothing listens here, so connecting would be a transport error.
        let mut service = tungstenite029::connect("ws://127.0.0.1:1/ws")
            .header("Cookie", COOKIE)
            .header(name, value)
            .header("Authorization", "\0")
            .build();

        let error = timeout!(service.try_connect()).expect_err("Expected an invalid header");
        assert!(error.is_invalid_header(), "{error}");
        assert!(!error.is_not_connected());
        // NB: The first invalid header is the one reported.
        assert_eq!(
            error.to_string(),
            format!("Invalid handshake header `{name}`")
        );
        assert!(core::error::Error::source(&error).is_some());

        let error = timeout!(service.run()).expect_err("Expected an invalid header");
        assert!(error.is_invalid_header(), "{error}");
        assert_eq!(service.handle().state(), ClientState::Closed);
    }

    #[tokio::test]
    async fn an_invalid_header_value_fails_without_connecting() {
        assert_invalid_header("Cookie", "session=4b0c2d\r\nX-Injected: yes").await;
    }

    #[tokio::test]
    async fn an_invalid_header_name_fails_without_connecting() {
        assert_invalid_header("Bad Name", "value").await;
        assert_invalid_header("", "value").await;
    }

    /// The headers the handshake is made of are set by the client and cannot
    /// be added, whatever their case.
    #[tokio::test]
    async fn a_handshake_header_cannot_be_added() {
        for name in [
            "Host",
            "connection",
            "UPGRADE",
            "Sec-WebSocket-Key",
            "Sec-WebSocket-Version",
        ] {
            assert_invalid_header(name, "value").await;
        }
    }
}

/// Connection metadata stated by the client, read by the server's connect
/// hook, which accepts or refuses the connection.
mod metadata {
    use super::*;

    use musli_net::protocol::Metadata;

    /// What the connect hook saw on one connection, in order.
    type Seen = Vec<(String, String)>;

    /// The principal a connection has before its connect hook ran, as if it
    /// had been taken from the upgrade.
    const UPGRADE: &str = "upgrade";

    /// The close code the hook refuses with.
    const REFUSED: u16 = 4403;

    /// A handler whose state is replaced by its connect hook.
    #[derive(Clone)]
    struct MetaHandler {
        seen: mpsc::UnboundedSender<Seen>,
        principal: String,
    }

    impl ws::Handler for MetaHandler {
        type Id = api::Request;
        type Response = bool;

        async fn connect(&mut self, metadata: &Metadata) -> Result<(), ws::Refuse> {
            let seen = metadata
                .iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect();

            _ = self.seen.send(seen);

            if let Some(reason) = metadata.get("refuse") {
                return Err(ws::Refuse::with_code(REFUSED, reason));
            }

            if let Some(session) = metadata.get("session") {
                self.principal = session.to_owned();
            }

            Ok(())
        }

        async fn handle(
            &self,
            id: api::Request,
            incoming: &mut ws::Incoming<'_>,
            outgoing: &mut ws::Outgoing<'_>,
        ) -> bool {
            let api::Request::Hello = id else {
                return false;
            };

            let Some(request) = incoming.read::<api::HelloRequest<'_>>() else {
                return false;
            };

            let message = format!("{}:{}", self.principal, request.message);

            outgoing.write(api::HelloResponse {
                message: &message,
                channel: incoming.channel(),
                format: incoming.format().mime_type(),
            });

            true
        }
    }

    #[derive(Clone)]
    struct MetaState {
        handler: MetaHandler,
        upgrades: Arc<AtomicUsize>,
        kick: watch::Receiver<usize>,
        errors: mpsc::UnboundedSender<String>,
        shutdown: watch::Receiver<bool>,
    }

    async fn upgrade(ws: WebSocketUpgrade, State(state): State<MetaState>) -> Response {
        state.upgrades.fetch_add(1, Ordering::SeqCst);

        ws.on_upgrade(move |socket| async move {
            let mut shutdown = state.shutdown.clone();
            let mut kick = state.kick.clone();
            _ = kick.borrow_and_update();

            let mut server = match musli_net::axum08::server(socket, state.handler.clone())
                .connect()
                .await
            {
                Ok(server) => server,
                Err(error) => {
                    assert!(error.is_refused(), "{error}");
                    _ = state.errors.send(error.to_string());
                    return;
                }
            };

            tokio::select! {
                _ = shutdown.changed() => {}
                _ = kick.changed() => {}
                _ = server.run() => {}
            }
        })
    }

    /// A server whose handler reads connection metadata.
    struct MetaServer {
        addr: SocketAddr,
        seen: mpsc::UnboundedReceiver<Seen>,
        errors: mpsc::UnboundedReceiver<String>,
        upgrades: Arc<AtomicUsize>,
        kick: watch::Sender<usize>,
        shutdown: watch::Sender<bool>,
        task: JoinHandle<()>,
    }

    impl MetaServer {
        async fn new() -> Self {
            let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
                .await
                .expect("Failed to bind");
            let addr = listener.local_addr().expect("Missing local address");

            let (seen_tx, seen) = mpsc::unbounded_channel();
            let (errors_tx, errors) = mpsc::unbounded_channel();
            let (kick, kick_rx) = watch::channel(0);
            let (shutdown, shutdown_rx) = watch::channel(false);
            let upgrades = Arc::new(AtomicUsize::new(0));

            let state = MetaState {
                handler: MetaHandler {
                    seen: seen_tx,
                    principal: UPGRADE.to_owned(),
                },
                upgrades: upgrades.clone(),
                kick: kick_rx,
                errors: errors_tx,
                shutdown: shutdown_rx.clone(),
            };

            let app = Router::new().route("/ws", any(upgrade).with_state(state));

            let task = tokio::spawn(async move {
                let mut shutdown_rx = shutdown_rx;

                let result = axum::serve(listener, app)
                    .with_graceful_shutdown(async move {
                        while !*shutdown_rx.borrow_and_update() {
                            if shutdown_rx.changed().await.is_err() {
                                break;
                            }
                        }
                    })
                    .await;

                if let Err(error) = result {
                    tracing::error!("Serve error: {error}");
                }
            });

            Self {
                addr,
                seen,
                errors,
                upgrades,
                kick,
                shutdown,
                task,
            }
        }

        fn url(&self) -> String {
            format!("ws://{}/ws", self.addr)
        }

        /// The metadata the connect hook saw on the next connection.
        async fn seen(&mut self) -> Seen {
            timeout!(self.seen.recv()).expect("Server is gone")
        }

        /// The error the next refused connection failed with.
        async fn error(&mut self) -> String {
            timeout!(self.errors.recv()).expect("Server is gone")
        }

        fn upgrades(&self) -> usize {
            self.upgrades.load(Ordering::SeqCst)
        }

        /// Drop every open connection.
        fn kick(&self) {
            self.kick.send_modify(|n| *n += 1);
        }

        async fn shutdown(self) {
            _ = self.shutdown.send(true);
            timeout!(self.task).expect("Server task panicked");
        }
    }

    fn entries(entries: &[(&str, &str)]) -> Seen {
        entries
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    /// Spawn a client stating the metadata `build` inserts.
    fn spawn_client<F>(
        url: &str,
        mode: Mode,
        build: F,
    ) -> (Handle, JoinHandle<Result<(), client::Error>>)
    where
        F: 'static + Send + Sync + Fn(&mut Metadata),
    {
        let format = match mode {
            Mode::Text => Format::Json,
            _ => Format::DEFAULT,
        };

        let mut service = tungstenite029::connect(url)
            .format(format)
            .mode(mode)
            .metadata(build)
            .build();

        let handle = service.handle().clone();
        let task = tokio::spawn(async move { service.run().await });
        (handle, task)
    }

    async fn close(handle: Handle, task: JoinHandle<Result<(), client::Error>>) {
        handle.close();
        timeout!(task)
            .expect("Client task panicked")
            .expect("Client failed");
    }

    /// Metadata set by the closure reaches the connect hook, which replaces
    /// the state of the handler before the first request sees it.
    #[tokio::test]
    async fn metadata_reaches_the_connect_hook() {
        for mode in [Mode::Binary, Mode::Text] {
            let mut server = MetaServer::new().await;

            let (handle, task) = spawn_client(&server.url(), mode, |metadata| {
                metadata.insert("session", "page-1");
                metadata.insert("x.trace-id", "a: b");
            });

            timeout!(handle.wait_until_open()).expect("Failed to open connection");
            assert_eq!(handle.mode(), mode);

            assert_eq!(
                server.seen().await,
                entries(&[("session", "page-1"), ("x.trace-id", "a: b")]),
                "{mode}"
            );

            let (message, _) = hello(&handle, "Hello").await;
            assert_eq!(message, "page-1:Hello", "{mode}");

            close(handle, task).await;
            server.shutdown().await;
        }
    }

    /// A client which states no metadata still connects, and the hook sees an
    /// empty block.
    #[tokio::test]
    async fn no_metadata_still_connects() {
        let mut server = MetaServer::new().await;

        let client = TestClient::new(&server.url());
        let (message, _) = hello(client.open().await, "Hello").await;
        assert_eq!(message, format!("{UPGRADE}:Hello"));
        assert_eq!(server.seen().await, Seen::new());
        client.close().await;

        // A closure which inserts nothing is the same.
        let (handle, task) = client_empty(&server.url());
        timeout!(handle.wait_until_open()).expect("Failed to open connection");
        let (message, _) = hello(&handle, "Hello").await;
        assert_eq!(message, format!("{UPGRADE}:Hello"));
        assert_eq!(server.seen().await, Seen::new());
        close(handle, task).await;

        server.shutdown().await;
    }

    fn client_empty(url: &str) -> (Handle, JoinHandle<Result<(), client::Error>>) {
        spawn_client(url, Mode::Binary, |_| {})
    }

    /// A refusal reaches the client with the code and reason of the server,
    /// and the client gives up rather than connect again.
    #[tokio::test]
    async fn a_refusal_is_not_retried() {
        for mode in [Mode::Binary, Mode::Text] {
            let mut server = MetaServer::new().await;

            let (handle, task) = spawn_client(&server.url(), mode, |metadata| {
                metadata.insert("refuse", "Impersonation has ended");
            });

            let states = handle.on_state_change();

            let error = timeout!(handle.wait_until_open()).expect_err("Must not open");
            assert!(error.is_refused(), "{error}");

            // NB: Reconnecting is enabled, and still the service stops.
            let error = timeout!(task)
                .expect("Client task panicked")
                .expect_err("Client must fail");
            assert!(error.is_refused(), "{error}");
            assert!(!error.is_connection_lost());

            let refused = error.as_refused().expect("Must be refused");
            assert_eq!(refused.code(), REFUSED);
            assert_eq!(refused.reason(), "Impersonation has ended");

            let ClientState::Refused(state) = handle.state() else {
                panic!("Expected a refusal, got {:?}", handle.state());
            };

            assert_eq!(&state, refused);
            assert!(handle.state().is_refused());
            assert!(states.state().is_refused());

            assert_eq!(
                server.seen().await,
                entries(&[("refuse", "Impersonation has ended")])
            );
            assert!(server.error().await.contains("Impersonation has ended"));

            // NB: Longer than the first reconnect would have waited.
            tokio::time::sleep(Duration::from_millis(600)).await;
            assert_eq!(server.upgrades(), 1, "{mode}");

            server.shutdown().await;
        }
    }

    /// A reconnect calls the closure again, so the server sees what is
    /// current rather than what the first connection stated.
    #[tokio::test]
    async fn a_reconnect_calls_the_closure_again() {
        let mut server = MetaServer::new().await;

        let session = Arc::new(Mutex::new(String::from("page-1")));

        let (handle, task) = spawn_client(&server.url(), Mode::Binary, {
            let session = session.clone();
            move |metadata| {
                metadata.insert("session", &session.lock().unwrap());
            }
        });

        timeout!(handle.wait_until_open()).expect("Failed to open connection");
        assert_eq!(server.seen().await, entries(&[("session", "page-1")]));
        let (message, _) = hello(&handle, "Before").await;
        assert_eq!(message, "page-1:Before");

        *session.lock().unwrap() = String::from("page-2");

        let mut states = handle.on_state_change();
        server.kick();
        assert!(timeout!(states.wait_until(ClientState::Closed)));
        assert!(timeout!(states.wait_until(ClientState::Open)));

        assert_eq!(server.seen().await, entries(&[("session", "page-2")]));
        let (message, _) = hello(&handle, "After").await;
        assert_eq!(message, "page-2:After");
        assert_eq!(server.upgrades(), 2);

        close(handle, task).await;
        server.shutdown().await;
    }

    /// Metadata which cannot be sent fails the service without retrying.
    #[tokio::test]
    async fn invalid_metadata_is_not_retried() {
        let server = MetaServer::new().await;

        let (handle, task) = spawn_client(&server.url(), Mode::Binary, |metadata| {
            metadata.insert("Upper", "x");
        });

        let error = timeout!(task)
            .expect("Client task panicked")
            .expect_err("Client must fail");
        assert!(error.is_invalid_metadata(), "{error}");
        assert_eq!(handle.state(), ClientState::Closed);

        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(server.upgrades(), 1);

        server.shutdown().await;
    }
}

/// What the native client does with channels, against a server which hands out
/// ids of its own choosing.
mod client_channels {
    use super::*;

    use crate::raw_server::{RawPeer, RawServer};

    /// Open a channel which `peer` gives the id `id`.
    async fn open(handle: &Handle, peer: &mut RawPeer, id: u16) -> client::Channel {
        let (channel, ()) = tokio::join!(
            async { timeout!(handle.channel()) },
            peer.open_channel(u32::from(id))
        );

        let channel = channel.expect("Failed to open channel");
        assert_eq!(channel.id(), ChannelId::from_u16(id));
        channel
    }

    /// Perform a request over `channel`, which has to be the next thing `peer`
    /// receives.
    async fn assert_usable(channel: &client::Channel, peer: &mut RawPeer) {
        let (result, ()) = tokio::join!(
            async { timeout!(channel.request().body(api::HangRequest).send()) },
            async {
                let (serial, id) = peer.request().await;
                assert_eq!(id, Some(api::Hang::ID));
                peer.respond(serial, 0).await;
            }
        );

        result.expect("Request failed");
    }

    async fn assert_disconnected(peer: &mut RawPeer) {
        let (_, id) = peer.request().await;
        assert_eq!(id, Some(musli_net::protocol::DISCONNECT));
    }

    /// The server gives a new channel the id one had before the client
    /// reconnected. Dropping the old one must not close the new one.
    #[tokio::test]
    async fn a_stale_channel_leaves_the_new_connection_alone() {
        let server = RawServer::bind().await;
        let client = TestClient::new(&server.url());

        let mut peer = server.accept().await;
        let handle = client.open().await;
        let mut states = handle.on_state_change();
        let stale = open(handle, &mut peer, 7).await;

        drop(peer);
        assert!(timeout!(states.wait_until(ClientState::Closed)));

        let mut peer = server.accept().await;
        assert!(timeout!(states.wait_until(ClientState::Open)));
        let channel = open(handle, &mut peer, 7).await;

        let error = timeout!(stale.request().body(api::HangRequest).send())
            .expect_err("Expected the stale channel to be refused");
        assert!(error.is_not_connected(), "{error}");

        drop(stale);
        assert_usable(&channel, &mut peer).await;

        drop(channel);
        assert_disconnected(&mut peer).await;
        client.close().await;
    }

    /// A channel dropped while the client is connecting must not be
    /// disconnected ahead of the negotiation, which the server refuses.
    #[tokio::test]
    async fn a_channel_dropped_while_connecting_sends_nothing() {
        let server = RawServer::bind().await;
        let client = TestClient::new(&server.url());

        let mut peer = server.accept().await;
        let handle = client.open().await;
        let mut states = handle.on_state_change();
        let stale = open(handle, &mut peer, 7).await;

        drop(peer);
        assert!(timeout!(states.wait_until(ClientState::Closed)));

        let stream = server.accept_stream().await;
        drop(stale);

        // NB: This asserts that the first message is the negotiation.
        let mut peer = RawServer::handshake(stream, 0).await;
        let (serial, content_type, _) = peer.negotiation().await;
        peer.ack(serial, content_type.as_deref()).await;

        assert!(timeout!(states.wait_until(ClientState::Open)));
        let channel = open(handle, &mut peer, 8).await;
        assert_usable(&channel, &mut peer).await;
        client.close().await;
    }
}

/// A server which vanishes or stalls without closing the connection.
mod unresponsive {
    use super::*;

    use crate::raw_server::RawServer;

    /// Run `service` in the background.
    fn spawn(mut service: tungstenite029::prelude::ws::Service) -> (Handle, JoinHandle<()>) {
        let handle = service.handle().clone();

        let task = tokio::spawn(async move {
            service.run().await.expect("Client service failed");
        });

        (handle, task)
    }

    /// The connection is replaced once nothing has arrived for too long.
    #[tokio::test]
    async fn a_silent_server_is_reconnected_to() {
        let server = RawServer::bind().await;

        let service = tungstenite029::connect(server.url())
            .idle_timeout(Some(Duration::from_millis(500)))
            .build();

        let (handle, task) = spawn(service);

        // NB: Kept around, so that the connection is never closed.
        let _silent = server.accept().await;
        timeout!(handle.wait_until_open()).expect("Failed to open connection");
        let mut states = handle.on_state_change();

        assert!(timeout!(states.wait_until(ClientState::Closed)));
        let _peer = server.accept().await;
        assert!(timeout!(states.wait_until(ClientState::Open)));

        handle.close();
        timeout!(task).expect("Client task panicked");
    }

    /// A server which accepts the connection but never answers the handshake
    /// does not keep the service from closing.
    #[tokio::test]
    async fn close_during_the_handshake() {
        let server = RawServer::bind().await;
        let (handle, task) = spawn(tungstenite029::connect(server.url()).build());

        let _stream = server.accept_stream().await;
        handle.close();
        timeout!(task).expect("Client task panicked");
    }

    /// While the server does not read a large request, what it sends is still
    /// received and the service can be closed.
    #[tokio::test]
    async fn a_stuck_request_blocks_nothing_else() {
        let server = RawServer::bind().await;
        let (handle, task) = spawn(tungstenite029::connect(server.url()).build());

        let mut peer = server.accept().await;
        timeout!(handle.wait_until_open()).expect("Failed to open connection");
        let mut listener = handle.on_broadcast::<api::Tick>();

        let request = tokio::spawn({
            let handle = handle.clone();

            async move {
                // NB: More than the buffers of both ends of a socket hold.
                let message = "x".repeat(32 * 1024 * 1024);
                let request = api::HelloRequest { message: &message };
                handle.request().body(request).send().await.map(|_| ())
            }
        });

        // Give the request time to fill up the buffers.
        tokio::time::sleep(Duration::from_millis(500)).await;

        peer.broadcast(api::Tick::ID).await;

        timeout!(listener.recv_raw())
            .expect("Listener is closed")
            .expect("Broadcast failed");

        assert!(!request.is_finished());

        handle.close();
        timeout!(task).expect("Client task panicked");

        let error = timeout!(request)
            .expect("Request task panicked")
            .expect_err("The request was never answered");
        assert!(error.is_connection_lost(), "{error}");
    }
}
