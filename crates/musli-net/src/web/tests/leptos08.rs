//! Tests for the leptos `0.8.x` integration over a mocked connection.

use std::thread;

use ::leptos08::prelude::{Callback as LeptosCallback, GetUntracked, IsDisposed, Owner};

use crate::leptos08::{
    Provided, use_channel, use_keyed_requests, use_open, use_request, use_requests,
};

use super::*;

/// Build a service which is not open yet.
fn service() -> Service<MockImpl> {
    let (builder, _) = builder(Connect::url(String::from(URL)));
    let service = builder.build();
    take_ops();
    service
}

fn state_listeners(service: &Service<MockImpl>) -> usize {
    service.shared.g.state_listeners.borrow().len()
}

fn pending(service: &Service<MockImpl>) -> usize {
    service.shared.g.requests.borrow().len()
}

/// Call the closure when dropped.
struct OnDrop<F>
where
    F: Fn(),
{
    f: F,
}

impl<F> Drop for OnDrop<F>
where
    F: Fn(),
{
    fn drop(&mut self) {
        (self.f)();
    }
}

/// Send a request whose callback calls `f` when it is dropped.
fn send_on_drop(service: &Service<MockImpl>, f: impl Fn() + 'static) -> Request {
    let on_drop = OnDrop { f };

    service
        .handle()
        .request()
        .body(Hello)
        .on_raw_packet(move |_: Result<RawPacket>| {
            let _ = &on_drop;
        })
        .send()
}

#[test]
fn open_follows_the_connection() {
    let service = service();
    let owner = Owner::new();
    let open = owner.with(|| use_open(service.handle()));
    assert_eq!(open.get_untracked(), None);

    open_session(&service);
    assert_eq!(open.get_untracked(), Some(1));

    // One which is set up while the connection is open starts out open.
    let late = owner.with(|| use_open(service.handle()));
    assert_eq!(late.get_untracked(), Some(1));

    service.shared.close_and_reconnect().unwrap();
    assert_eq!(open.get_untracked(), None);
    assert_eq!(late.get_untracked(), None);

    assert_eq!(fire_timers(), 1);
    open_session(&service);
    assert_eq!(open.get_untracked(), Some(2));
    assert_eq!(late.get_untracked(), Some(2));

    drop(service);
    assert_eq!(open.get_untracked(), None);
}

#[test]
fn cleanup_removes_the_open_listener() {
    let service = service();
    let owner = Owner::new();
    let open = owner.with(|| use_open(service.handle()));
    assert_eq!(state_listeners(&service), 1);

    owner.cleanup();
    assert_eq!(state_listeners(&service), 0);
    assert!(open.is_disposed());

    open_session(&service);
    assert_eq!(open.try_get_untracked(), None);
}

/// Dropping an owner has the same effect as cleaning it up, and also applies to
/// the owners below it.
#[test]
fn dropping_a_parent_cleans_up() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();
    let child = owner.child();

    let request = child.with(|| {
        use_open(service.handle());
        use_request()
    });

    request.set(send_hello(&service).1);
    assert_eq!(state_listeners(&service), 1);
    assert_eq!(pending(&service), 1);

    drop(owner);
    assert_eq!(state_listeners(&service), 0);
    assert_eq!(pending(&service), 0);
}

#[test]
fn request_is_replaced_and_cancelled() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();
    let request = owner.with(use_request);
    assert!(!request.is_pending());

    request.set(send_hello(&service).1);
    assert!(request.is_pending());
    assert_eq!(pending(&service), 1);

    request.set(send_hello(&service).1);
    assert_eq!(pending(&service), 1);

    request.clear();
    assert!(!request.is_pending());
    assert_eq!(pending(&service), 0);

    request.set(send_hello(&service).1);
    owner.cleanup();
    assert!(!request.is_pending());
    assert_eq!(pending(&service), 0);

    // There is nothing left to keep it.
    request.set(send_hello(&service).1);
    assert!(!request.is_pending());
    assert_eq!(pending(&service), 0);
}

#[test]
fn requests_are_kept_and_cancelled() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();
    let requests = owner.with(use_requests);
    assert!(requests.is_empty());

    requests.push(Request::new());
    assert!(requests.is_empty());

    requests.push(send_hello(&service).1);
    requests.push(send_hello(&service).1);
    assert_eq!(requests.len(), 2);

    requests.clear();
    assert!(requests.is_empty());
    assert_eq!(pending(&service), 0);

    requests.push(send_hello(&service).1);
    owner.cleanup();
    assert!(requests.is_empty());
    assert_eq!(pending(&service), 0);

    requests.push(send_hello(&service).1);
    assert_eq!(pending(&service), 0);
}

#[test]
fn keyed_requests_are_kept_by_key_and_cancelled() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();
    let requests = owner.with(use_keyed_requests::<String>);

    requests.insert(String::from("a"), send_hello(&service).1);
    requests.insert(String::from("b"), send_hello(&service).1);
    requests.insert(String::from("a"), send_hello(&service).1);
    assert_eq!(requests.len(), 2);
    assert_eq!(pending(&service), 2);
    assert!(requests.is_pending("a"));
    assert!(!requests.is_pending("c"));

    assert!(requests.remove("a"));
    assert!(!requests.remove("a"));
    assert_eq!(pending(&service), 1);

    // One which is not pending still cancels the one before it.
    requests.insert(String::from("b"), Request::new());
    assert!(requests.is_empty());
    assert_eq!(pending(&service), 0);

    requests.insert(String::from("a"), send_hello(&service).1);
    requests.clear();
    assert_eq!(pending(&service), 0);

    requests.insert(String::from("a"), send_hello(&service).1);
    owner.cleanup();
    assert!(requests.is_empty());
    assert_eq!(pending(&service), 0);

    requests.insert(String::from("a"), send_hello(&service).1);
    assert_eq!(pending(&service), 0);
}

/// Cancelling a request drops its callback, which can use what it was stored
/// in.
#[test]
fn cancelled_callbacks_can_use_the_storage() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();
    let (request, requests, keyed) =
        owner.with(|| (use_request(), use_requests(), use_keyed_requests::<u32>()));
    let dropped = Rc::new(Cell::new(0));

    let send = || {
        let dropped = dropped.clone();

        send_on_drop(&service, move || {
            request.is_pending();
            requests.len();
            // Takes the same lock as storing a request.
            keyed.remove(&0);
            dropped.set(dropped.get() + 1);
        })
    };

    request.set(send());
    request.set(send());
    assert_eq!(dropped.get(), 1);
    request.clear();
    assert_eq!(dropped.get(), 2);

    requests.push(send());
    requests.clear();
    assert_eq!(dropped.get(), 3);

    keyed.insert(1, send());
    keyed.insert(1, send());
    assert_eq!(dropped.get(), 4);
    keyed.remove(&1);
    assert_eq!(dropped.get(), 5);

    request.set(send());
    requests.push(send());
    keyed.insert(1, send());
    owner.cleanup();
    assert_eq!(dropped.get(), 8);
    assert_eq!(pending(&service), 0);
}

#[test]
fn channel_follows_the_connection() {
    let service = service();
    let owner = Owner::new();
    let channel = owner.with(|| use_channel(service.handle()));
    let open = channel.open();
    assert_eq!(open.get_untracked(), None);
    assert!(!channel.channel().unwrap().is_open());

    open_session(&service);
    assert_eq!(open.get_untracked(), None);
    accept_channel(&service, 7);
    assert_eq!(open.get_untracked(), Some(1));
    assert_eq!(channel.channel().unwrap().id(), ChannelId::from_u16(7));

    service.shared.close_and_reconnect().unwrap();
    assert_eq!(open.get_untracked(), None);

    // The generation changes even if the server hands out the same id.
    assert_eq!(fire_timers(), 1);
    open_session(&service);
    accept_channel(&service, 7);
    assert_eq!(open.get_untracked(), Some(2));
}

#[test]
fn cleanup_closes_the_channel() {
    let service = service();
    let owner = Owner::new();
    let channel = owner.with(|| use_channel(service.handle()));
    assert_eq!(state_listeners(&service), 1);

    open_session(&service);
    accept_channel(&service, 7);
    take_ops();

    let weak = Rc::downgrade(&channel.channel().unwrap().inner);
    owner.cleanup();

    assert!(weak.upgrade().is_none());
    assert!(channel.channel().is_none());
    assert_eq!(state_listeners(&service), 0);
    assert!(disconnects(&take_ops(), 7));
}

/// What a callback tells about can clean up the owner it was set up under.
#[test]
fn callbacks_can_clean_up() {
    let service = service();
    let owner = Owner::new();

    let (_, _listener) = service.handle().on_state_change({
        let owner = owner.clone();
        move |_: State| owner.cleanup()
    });

    let request = owner.with(|| {
        use_open(service.handle());
        use_channel(service.handle());
        use_request()
    });

    open_session(&service);
    assert!(!request.is_pending());
    assert_eq!(state_listeners(&service), 1);
}

#[test]
fn leptos_callback_gets_state_changes() {
    let service = service();
    let owner = Owner::new();
    let (sender, receiver) = std::sync::mpsc::channel();

    let callback = owner.with(|| {
        LeptosCallback::new(move |state: State| {
            sender.send(state.is_open()).unwrap();
        })
    });

    let (_, _listener) = service.handle().on_state_change(callback);
    open_session(&service);
    assert_eq!(receiver.try_iter().collect::<Vec<_>>(), [true]);

    // It outlives the owner here, after which nothing is called.
    owner.cleanup();
    service.close();
    assert_eq!(receiver.try_iter().count(), 0);
}

/// A provided handle is only handed out on the thread of its service.
#[test]
fn provided_handle_is_missing_from_other_threads() {
    let service = service();
    let provided = Provided::new(service.handle().clone());
    assert!(provided.get().as_ref() == Some(service.handle()));

    thread::scope(|s| {
        s.spawn(|| assert!(provided.get().is_none()))
            .join()
            .unwrap();
    });

    let detached = Provided::new(Handle::<MockImpl>::default());

    thread::spawn(move || {
        assert!(detached.get() == Some(Handle::default()));
    })
    .join()
    .unwrap();
}

/// Everything stored reads as missing from another thread, and is left alone
/// there.
#[test]
fn stored_values_are_missing_from_other_threads() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();
    let (request, requests, keyed, channel) = owner.with(|| {
        (
            use_request(),
            use_requests(),
            use_keyed_requests::<u32>(),
            use_channel(service.handle()),
        )
    });

    request.set(send_hello(&service).1);
    requests.push(send_hello(&service).1);
    keyed.insert(1, send_hello(&service).1);

    thread::spawn(move || {
        assert!(!request.is_pending());
        assert!(requests.is_empty());
        assert!(!keyed.is_pending(&1));
        assert!(!keyed.remove(&1));
        assert!(channel.channel().is_none());
        assert_eq!(channel.open().get_untracked(), None);
    })
    .join()
    .unwrap();

    assert!(request.is_pending());
    assert_eq!(requests.len(), 1);
    assert!(keyed.is_pending(&1));
    assert!(channel.channel().is_some());

    owner.cleanup();
    // NB: The request to open the channel cannot be cancelled.
    assert_eq!(pending(&service), 1);
}

/// An owner can be cleaned up on another thread than the one its values were
/// stored from.
#[test]
#[cfg_attr(miri, ignore = "values dropped on another thread are leaked")]
fn cleanup_on_another_thread_does_not_panic() {
    let service = service();
    open_session(&service);

    let owner = Owner::new();

    let request = owner.with(|| {
        use_open(service.handle());
        use_channel(service.handle());
        use_requests().push(send_hello(&service).1);
        use_keyed_requests().insert(1, send_hello(&service).1);
        use_request()
    });

    request.set(send_hello(&service).1);

    thread::spawn(move || {
        owner.cleanup();
        drop(owner);
    })
    .join()
    .unwrap();

    assert!(!request.is_pending());

    // What was left behind does nothing once the state changes.
    service.close();
    drop(service);
}
