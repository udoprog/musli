//! Tests for the leptos `0.8.x` context and storage.
//!
//! The handles used are not connected to a service, as is the case when
//! rendering on a server. What needs a connection is tested in the crate, over a
//! mocked one.

#![cfg(feature = "leptos08")]

extern crate leptos08 as leptos;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;

use leptos::prelude::*;
use musli_net::leptos08::{
    provide_handle, use_channel, use_handle, use_keyed_requests, use_open, use_request,
    use_requests,
};
use musli_net::web::Callback as WebCallback;
use musli_net::web03::prelude::*;

#[test]
fn handle_is_missing_without_a_provider() {
    // There is no owner at all here.
    assert!(use_handle().is_none());
    provide_handle(ws::Handle::default());
    assert!(use_handle().is_none());

    Owner::new().with(|| assert!(use_handle().is_none()));
}

#[test]
fn handle_is_provided_to_children() {
    let owner = Owner::new();
    let child = owner.child();

    owner.with(|| provide_handle(ws::Handle::default()));
    assert_eq!(owner.with(use_handle), Some(ws::Handle::default()));
    assert_eq!(child.with(use_handle), Some(ws::Handle::default()));

    // Owners which are not below it do not get it.
    assert!(Owner::new().with(use_handle).is_none());
}

#[component]
fn Status() -> impl IntoView {
    let handle = use_handle().unwrap_or_default();
    let open = use_open(&handle);
    let channel = use_channel(&handle);
    let request = use_request();

    view! {
        <p>{move || format!("{:?} {:?}", open.get(), channel.open().get())}</p>
        <button on:click=move |_| request.clear()>"Cancel"</button>
    }
}

#[test]
fn component_can_be_set_up_without_a_provider() {
    let owner = Owner::new();
    let _view = owner.with(|| Status().into_view());
}

#[test]
fn disconnected_handle_never_opens() {
    let owner = Owner::new();

    owner.with(|| {
        let handle = ws::Handle::default();
        let channel = use_channel(&handle);
        assert_eq!(use_open(&handle).get_untracked(), None);
        assert_eq!(channel.open().get_untracked(), None);
        assert!(channel.channel().is_none());
    });
}

#[test]
fn disposed_values_do_not_panic() {
    let owner = Owner::new();

    let (request, requests, keyed, channel) = owner.with(|| {
        let handle = ws::Handle::default();

        (
            use_request(),
            use_requests(),
            use_keyed_requests::<u32>(),
            use_channel(&handle),
        )
    });

    owner.cleanup();

    request.set(ws::Request::new());
    request.clear();
    assert!(!request.is_pending());

    requests.push(ws::Request::new());
    requests.clear();
    assert!(requests.is_empty());

    keyed.insert(1, ws::Request::new());
    keyed.clear();
    assert!(!keyed.remove(&1));
    assert!(!keyed.is_pending(&1));
    assert!(keyed.is_empty());

    assert!(channel.channel().is_none());
    assert_eq!(channel.open().try_get_untracked(), None);
    assert_eq!(
        format!("{request:?} {requests:?} {keyed:?} {channel:?}"),
        "UseRequest { is_pending: false } UseRequests { len: 0 } \
         UseKeyedRequests { len: 0 } UseChannel { channel: None }"
    );
}

/// A server can set a component up on one thread, and use and clean it up on
/// others.
#[test]
fn owner_can_move_between_threads() {
    let owner = Owner::new();

    let (request, channel) = owner.with(|| {
        provide_handle(ws::Handle::default());
        let handle = use_handle().unwrap();
        use_open(&handle);
        use_requests();
        use_keyed_requests::<u32>();
        (use_request(), use_channel(&handle))
    });

    thread::spawn(move || {
        assert_eq!(owner.with(use_handle), Some(ws::Handle::default()));
        request.set(ws::Request::new());
        assert!(!request.is_pending());
        assert!(channel.channel().is_none());
        owner.cleanup();
        drop(owner);
    })
    .join()
    .unwrap();
}

#[test]
fn callbacks_are_called_until_disposed() {
    let owner = Owner::new();
    let (sender, receiver) = mpsc::channel();
    let count = Rc::new(Cell::new(0));

    let (sync, unsync) = owner.with(|| {
        let count = count.clone();

        (
            Callback::new(move |value: u32| sender.send(value).unwrap()),
            UnsyncCallback::new(move |value: u32| count.set(count.get() + value)),
        )
    });

    WebCallback::call(&sync, 1);
    WebCallback::call(&unsync, 2);
    assert_eq!(receiver.try_iter().collect::<Vec<_>>(), [1]);
    assert_eq!(count.get(), 2);

    owner.cleanup();

    WebCallback::call(&sync, 1);
    WebCallback::call(&unsync, 2);
    assert_eq!(receiver.try_iter().count(), 0);
    assert_eq!(count.get(), 2);
}
