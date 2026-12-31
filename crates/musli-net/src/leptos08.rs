//! Integration with leptos `0.8.x`.
//!
//! This requires Rust 1.88, which is what leptos needs from `0.8.4`. It works
//! with any of the `csr`, `hydrate` and `ssr` features of leptos, and leaves it
//! to the application to enable the one it needs.
//!
//! # Providing the handle
//!
//! Build the [`ws::Service`] in the root component, store it for as long as the
//! application runs and provide its [`ws::Handle`] as context. The components
//! below it can then use these from their setup code:
//!
//! * [`use_handle`] gets the provided handle.
//! * [`use_open`] follows whether the connection is open as a signal, so that
//!   what a component shows can be fetched again after a reconnect.
//! * [`use_request`] keeps a [`ws::Request`], cancelling the previous one when
//!   a new one is stored.
//! * [`use_requests`] keeps any number of [`ws::Request`]s in flight at once,
//!   and [`use_keyed_requests`] keeps at most one for each key.
//! * [`use_channel`] opens a [`ws::Channel`] and follows whether it is open as a
//!   signal.
//!
//! What they return is [`Copy`], so it can be moved into any number of event
//! handlers. It belongs to the reactive [`Owner`] it was made under, usually
//! that of the component. Requests are cancelled, listeners removed and
//! channels closed once that is cleaned up, after which using what was returned
//! does nothing.
//!
//! Leptos's [`Callback`] and [`UnsyncCallback`] can be used wherever this crate
//! takes a callback. Calling one which has been disposed does nothing.
//!
//! [`Owner`]: leptos08::prelude::Owner
//! [`ws::Channel`]: crate::web::Channel
//! [`ws::Handle`]: crate::web::Handle
//! [`ws::Request`]: crate::web::Request
//! [`ws::Service`]: crate::web::Service
//!
//! ```
//! # extern crate leptos08 as leptos;
//! use leptos::prelude::*;
//! use musli_net::leptos08::{provide_handle, use_handle, use_open, use_request};
//! use musli_net::web03::prelude::*;
//!
//! mod api {
//!     use musli::{Decode, Encode};
//!     use musli_net::api;
//!
//!     #[derive(Encode, Decode)]
//!     pub struct HelloRequest<'de> {
//!         pub message: &'de str,
//!     }
//!
//!     #[derive(Encode, Decode)]
//!     pub struct HelloResponse<'de> {
//!         pub message: &'de str,
//!     }
//!
//!     api::define! {
//!         pub type Hello;
//!
//!         impl Endpoint for Hello {
//!             impl<'de> Request for HelloRequest<'de>;
//!             type Response<'de> = HelloResponse<'de>;
//!         }
//!     }
//! }
//!
//! #[component]
//! fn App() -> impl IntoView {
//!     let service = ws::connect(ws::Connect::location("ws"))
//!         .on_error(|error| tracing::error!("WebSocket error: {error}"))
//!         .build();
//!
//!     provide_handle(service.handle().clone());
//!     // Keeps the service for as long as the app runs.
//!     StoredValue::new_local(service);
//!
//!     view! { <Hello /> }
//! }
//!
//! #[component]
//! fn Hello() -> impl IntoView {
//!     // Without a provider this is a handle which is never connected.
//!     let handle = use_handle().unwrap_or_default();
//!     let open = use_open(&handle);
//!     let request = use_request();
//!     let (response, set_response) = signal(String::new());
//!
//!     let onclick = move |_| {
//!         request.set(
//!             handle
//!                 .request()
//!                 .body(api::HelloRequest { message: "Hello!" })
//!                 .on_packet(move |packet: Result<ws::Packet<api::Hello>, ws::Error>| {
//!                     if let Ok(r) = packet.and_then(|p| Ok(p.decode()?.message.to_owned())) {
//!                         set_response.set(r);
//!                     }
//!                 })
//!                 .send(),
//!         );
//!     };
//!
//!     view! {
//!         <p>
//!             {move || match open.get() {
//!                 Some(generation) => format!("Connection #{generation}"),
//!                 None => String::from("Disconnected"),
//!             }}
//!         </p>
//!         <button on:click=onclick>"Say hello"</button>
//!         <p>{response}</p>
//!     }
//! }
//! ```
//!
//! # Server side rendering
//!
//! The client only runs in a browser, so do not build a [`ws::Service`] while
//! rendering on the server. Provide `ws::Handle::default()` there instead,
//! which is never connected. Components then render as disconnected, and
//! everything in this module can be used even if the server moves the rendering
//! between threads.
//!
//! The types of the client can only be used from the thread they were made on.
//! What this module keeps of them reads as missing from any other thread,
//! rather than panicking like leptos's [`LocalStorage`]. The exception is
//! [`UnsyncCallback`], which is stored by leptos.
//!
//! [`LocalStorage`]: leptos08::prelude::LocalStorage

use core::borrow::Borrow;
use core::fmt;
use core::hash::Hash;
use core::mem;

use leptos08::prelude::{
    Callable, Callback, ReadSignal, StoredValue, UnsyncCallback, Update, UpdateValue, WithValue,
    WriteSignal, on_cleanup, provide_context, signal, with_context,
};
use send_wrapper06::SendWrapper;

use crate::web::{
    Channel, ChannelEvent, Handle, KeyedRequests, Request, Requests, State, StateListener, WebImpl,
};
use crate::web03::Web03Impl;

impl<I> crate::web::Callback<I> for Callback<I>
where
    I: 'static,
{
    #[inline]
    fn call(&self, input: I) {
        _ = self.try_run(input);
    }
}

impl<I> crate::web::Callback<I> for UnsyncCallback<I>
where
    I: 'static,
{
    #[inline]
    fn call(&self, input: I) {
        _ = self.try_run(input);
    }
}

/// Storage for a value which can only be used from the thread it was stored
/// from, and reads as missing from any other.
///
/// Leptos's own `LocalStorage` panics if it is read or dropped on another
/// thread, even through its `try_*` accessors. While rendering on a server an
/// owner can be cleaned up on any thread, so there is nothing stored until there
/// is something which is really tied to a service.
struct Local<T> {
    value: Option<SendWrapper<T>>,
}

impl<T> Local<T> {
    const fn empty() -> Self {
        Self { value: None }
    }

    fn new(value: T) -> Self {
        Self {
            value: Some(SendWrapper::new(value)),
        }
    }

    fn get(&self) -> Option<&T> {
        let value = self.value.as_ref().filter(|value| value.valid())?;
        Some(value)
    }

    fn get_mut(&mut self) -> Option<&mut T> {
        let value = self.value.as_mut().filter(|value| value.valid())?;
        Some(value)
    }

    fn get_or_default(&mut self) -> Option<&mut T>
    where
        T: Default,
    {
        if self.value.is_none() {
            *self = Self::new(T::default());
        }

        self.get_mut()
    }

    fn take(&mut self) -> Self {
        mem::replace(self, Self::empty())
    }
}

impl<T> Drop for Local<T> {
    fn drop(&mut self) {
        // NB: Dropping the value on another thread would panic, so all that can
        // be done is to leak it.
        if let Some(value) = self.value.take_if(|value| !value.valid()) {
            mem::forget(value);
        }
    }
}

/// Store `value` until the current owner is cleaned up.
fn store<T>(value: Local<T>) -> StoredValue<Local<T>>
where
    T: 'static,
{
    let stored = StoredValue::new(value);

    // NB: Leptos would drop the value along with the owner, but can hold its own
    // locks while doing so. Dropping it calls into the client, and drops
    // callbacks which can use the arena.
    on_cleanup(move || {
        let old = stored.try_update_value(Local::take);
        drop(old);
    });

    stored
}

/// Keep `listener` until the current owner is cleaned up.
fn keep_listener<H>(handle: &Handle<H>, listener: StateListener)
where
    H: WebImpl,
{
    if *handle == Handle::default() {
        return;
    }

    let listener = Local::new(listener);
    on_cleanup(move || drop(listener));
}

/// Set the signal, only notifying its subscribers if the value changed.
fn set_open(signal: WriteSignal<Option<u64>>, open: Option<u64>) {
    _ = signal.try_maybe_update(|value| (mem::replace(value, open) != open, ()));
}

/// The context set by [`provide_handle`], which is empty for a handle that was
/// never connected to a service.
pub(crate) struct Provided<H>
where
    H: WebImpl,
{
    handle: Local<Handle<H>>,
}

impl<H> Provided<H>
where
    H: WebImpl,
{
    pub(crate) fn new(handle: Handle<H>) -> Self {
        let handle = if handle == Handle::default() {
            Local::empty()
        } else {
            Local::new(handle)
        };

        Self { handle }
    }

    pub(crate) fn get(&self) -> Option<Handle<H>> {
        if self.handle.value.is_none() {
            return Some(Handle::default());
        }

        self.handle.get().cloned()
    }
}

/// Provide a [`ws::Handle`] to the current component and every component below
/// it, which get it with [`use_handle`].
///
/// The handle is usually that of a [`ws::Service`] which the root component
/// stores for as long as the application runs, see the [module
/// documentation](self) for an example.
///
/// [`ws::Handle`]: crate::web::Handle
/// [`ws::Service`]: crate::web::Service
pub fn provide_handle(handle: Handle<Web03Impl>) {
    provide_context(Provided::new(handle));
}

/// Get the [`ws::Handle`] provided by the closest call to [`provide_handle`].
///
/// This is `None` if there is none, or if it was provided from another thread.
/// Use `use_handle().unwrap_or_default()` to treat that like a connection which
/// never opens.
///
/// [`ws::Handle`]: crate::web::Handle
///
/// # Examples
///
/// ```
/// # extern crate leptos08 as leptos;
/// use leptos::prelude::*;
/// use musli_net::leptos08::{provide_handle, use_handle};
/// use musli_net::web03::prelude::*;
///
/// let owner = Owner::new();
///
/// owner.with(|| {
///     assert!(use_handle().is_none());
///     provide_handle(ws::Handle::default());
///     assert!(use_handle().is_some());
/// });
/// ```
pub fn use_handle() -> Option<Handle<Web03Impl>> {
    with_context(Provided::get)?
}

/// Follow whether the connection of `handle` is open.
///
/// The signal is `Some` with the connection's [generation] while it is open, and
/// `None` while it is not. An [`Effect`] which reads it runs again every time
/// the connection opens, which is the point at which to fetch what the component
/// shows again, see [refetching after a reconnect].
///
/// [`Effect`]: leptos08::prelude::Effect
/// [generation]: crate::web::Handle::generation
/// [refetching after a reconnect]: crate::web#refetching-after-a-reconnect
///
/// # Examples
///
/// ```
/// # extern crate leptos08 as leptos;
/// use leptos::prelude::*;
/// use musli_net::leptos08::{use_handle, use_open, use_request};
///
/// #[component]
/// fn Status() -> impl IntoView {
///     let handle = use_handle().unwrap_or_default();
///     let open = use_open(&handle);
///     let request = use_request();
///
///     Effect::new(move |_| {
///         if open.get().is_some() {
///             // Send the requests this component shows the result of with
///             // `handle.request()` and store them in `request`.
///         }
///     });
///
///     move || match open.get() {
///         Some(generation) => format!("Connection #{generation}"),
///         None => String::from("Disconnected"),
///     }
/// }
/// ```
pub fn use_open<H>(handle: &Handle<H>) -> ReadSignal<Option<u64>>
where
    H: WebImpl,
{
    let (open, write) = signal(None);

    let (state, listener) = handle.on_state_change({
        let handle = handle.clone();

        move |state: State| {
            set_open(write, state.is_open().then(|| handle.generation()));
        }
    });

    set_open(write, state.is_open().then(|| handle.generation()));
    keep_listener(handle, listener);
    open
}

/// Keep a [`ws::Request`] until the current owner is cleaned up.
///
/// A request is cancelled when its [`ws::Request`] is dropped. Store a sent
/// request with [`UseRequest::set`], which cancels the request stored before it.
///
/// See the [module documentation](self) for an example.
///
/// [`ws::Request`]: crate::web::Request
pub fn use_request() -> UseRequest {
    UseRequest {
        inner: store(Local::empty()),
    }
}

/// The request kept by [`use_request`].
///
/// Every copy refers to the same stored request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UseRequest {
    inner: StoredValue<Local<Request>>,
}

impl UseRequest {
    /// Store `request`, cancelling the request stored before it.
    ///
    /// If the owner has been cleaned up, `request` is cancelled instead.
    pub fn set(&self, request: Request) {
        let new = if request.is_pending() {
            Local::new(request)
        } else {
            Local::empty()
        };

        let old = self
            .inner
            .try_update_value(move |stored| mem::replace(stored, new));

        // NB: Dropped once the value is no longer borrowed, since cancelling the
        // old request drops its callback.
        drop(old);
    }

    /// Cancel the stored request, if any.
    pub fn clear(&self) {
        self.set(Request::new());
    }

    /// Whether the stored request is still waiting for its response.
    ///
    /// This is not reactive, set a signal in the response callback for that.
    pub fn is_pending(&self) -> bool {
        self.inner
            .try_with_value(|stored| stored.get().is_some_and(Request::is_pending))
            .unwrap_or_default()
    }
}

impl fmt::Debug for UseRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UseRequest")
            .field("is_pending", &self.is_pending())
            .finish()
    }
}

/// Keep any number of [`ws::Request`]s until the current owner is cleaned up.
///
/// This is [`use_request`] for a component which keeps several requests in
/// flight at once. Storing a request with [`UseRequests::push`] leaves the
/// requests stored before it alone, and each one is forgotten once it completes.
///
/// [`ws::Request`]: crate::web::Request
pub fn use_requests() -> UseRequests {
    UseRequests {
        inner: store(Local::empty()),
    }
}

/// The requests kept by [`use_requests`].
///
/// Every copy refers to the same set of requests.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UseRequests {
    inner: StoredValue<Local<Requests>>,
}

impl UseRequests {
    /// Keep `request` until it completes, see [`Requests::push`].
    ///
    /// If the owner has been cleaned up, `request` is cancelled instead.
    ///
    /// [`Requests::push`]: crate::web::Requests::push
    pub fn push(&self, request: Request) {
        if !request.is_pending() {
            return;
        }

        let mut request = Some(request);

        self.inner.try_update_value(|stored| {
            if let Some(requests) = stored.get_or_default() {
                requests.push(request.take().unwrap_or_default());
            }
        });
    }

    /// Cancel every pending request.
    pub fn clear(&self) {
        let old = self.inner.try_update_value(Local::take);
        drop(old);
    }

    /// The number of requests which are still pending.
    ///
    /// This is not reactive, set a signal in the response callbacks for that.
    pub fn len(&self) -> usize {
        self.inner
            .try_with_value(|stored| stored.get().map_or(0, Requests::len))
            .unwrap_or_default()
    }

    /// Whether no request is pending.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl fmt::Debug for UseRequests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UseRequests")
            .field("len", &self.len())
            .finish()
    }
}

/// Keep at most one [`ws::Request`] for each key until the current owner is
/// cleaned up.
///
/// Storing a request with [`UseKeyedRequests::insert`] cancels the request
/// stored under the same key before it, and leaves the other keys alone. Each
/// request is forgotten once it completes.
///
/// [`ws::Request`]: crate::web::Request
///
/// # Examples
///
/// ```
/// # extern crate leptos08 as leptos;
/// use leptos::prelude::*;
/// use musli_net::leptos08::{use_handle, use_keyed_requests};
/// use musli_net::web03::prelude::*;
///
/// mod api {
///     use musli::{Decode, Encode};
///     use musli_net::api;
///
///     #[derive(Encode, Decode)]
///     pub struct ToggleRequest {
///         pub id: u32,
///         pub on: bool,
///     }
///
///     api::define! {
///         pub type Toggle;
///
///         impl Endpoint for Toggle {
///             impl Request for ToggleRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// #[component]
/// fn Toggles(ids: Vec<u32>) -> impl IntoView {
///     let handle = use_handle().unwrap_or_default();
///     let requests = use_keyed_requests::<u32>();
///
///     let toggle = move |id: u32, on: bool| {
///         // Toggling an id again cancels its earlier toggle, but a toggle of
///         // another id stays in flight.
///         requests.insert(
///             id,
///             handle
///                 .request()
///                 .body(api::ToggleRequest { id, on })
///                 .on_packet(|packet: Result<ws::Packet<api::Toggle>, ws::Error>| {
///                     if let Err(error) = packet {
///                         tracing::error!("Toggle failed: {error}");
///                     }
///                 })
///                 .send(),
///         );
///     };
///
///     ids.into_iter()
///         .map(|id| {
///             let toggle = toggle.clone();
///
///             view! {
///                 <input
///                     type="checkbox"
///                     on:change=move |e| toggle(id, event_target_checked(&e))
///                 />
///             }
///         })
///         .collect::<Vec<_>>()
/// }
/// ```
pub fn use_keyed_requests<K>() -> UseKeyedRequests<K>
where
    K: 'static,
{
    UseKeyedRequests {
        inner: store(Local::empty()),
    }
}

/// The requests kept by [`use_keyed_requests`].
///
/// Every copy refers to the same set of requests.
pub struct UseKeyedRequests<K>
where
    K: 'static,
{
    inner: StoredValue<Local<KeyedRequests<K>>>,
}

impl<K> UseKeyedRequests<K>
where
    K: 'static + Eq + Hash,
{
    /// Keep `request` under `key` until it completes, cancelling the request
    /// stored under `key` before it, see [`KeyedRequests::insert`].
    ///
    /// If the owner has been cleaned up, `request` is cancelled instead.
    ///
    /// [`KeyedRequests::insert`]: crate::web::KeyedRequests::insert
    pub fn insert(&self, key: K, request: Request) {
        if !request.is_pending() {
            self.remove(&key);
            return;
        }

        let mut entry = Some((key, request));

        let old = self.inner.try_update_value(|stored| {
            let requests = stored.get_or_default()?;
            let (key, request) = entry.take()?;
            requests.replace(key, request)
        });

        // NB: Dropped once the value is no longer borrowed, since cancelling the
        // old request drops its callback.
        drop(old);
    }

    /// Cancel the request stored under `key`, returning whether it was still
    /// pending.
    pub fn remove<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: ?Sized + Eq + Hash,
    {
        let old = self
            .inner
            .try_update_value(|stored| stored.get_mut()?.take(key));

        old.flatten().is_some_and(|request| request.is_pending())
    }

    /// Whether the request stored under `key` is still pending.
    ///
    /// This is not reactive, set a signal in the response callbacks for that.
    pub fn is_pending<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: ?Sized + Eq + Hash,
    {
        self.inner
            .try_with_value(|stored| stored.get().is_some_and(|r| r.is_pending(key)))
            .unwrap_or_default()
    }
}

impl<K> UseKeyedRequests<K>
where
    K: 'static,
{
    /// Cancel every pending request.
    pub fn clear(&self) {
        let old = self.inner.try_update_value(Local::take);
        drop(old);
    }

    /// The number of keys whose request is still pending.
    pub fn len(&self) -> usize {
        self.inner
            .try_with_value(|stored| stored.get().map_or(0, KeyedRequests::len))
            .unwrap_or_default()
    }

    /// Whether no request is pending.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<K> Clone for UseKeyedRequests<K> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> Copy for UseKeyedRequests<K> {}

impl<K> PartialEq for UseKeyedRequests<K> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.inner == other.inner
    }
}

impl<K> Eq for UseKeyedRequests<K> {}

impl<K> fmt::Debug for UseKeyedRequests<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UseKeyedRequests")
            .field("len", &self.len())
            .finish()
    }
}

/// Open a [`ws::Channel`] through `handle` until the current owner is cleaned
/// up.
///
/// The channel opens again by itself every time the connection does, which
/// [`UseChannel::open`] follows. To be told why a channel failed to open, open it
/// with [`Handle::channel`] and [`ChannelBuilder::on_change`] instead.
///
/// [`ws::Channel`]: crate::web::Channel
/// [`Handle::channel`]: crate::web::Handle::channel
/// [`ChannelBuilder::on_change`]: crate::web::ChannelBuilder::on_change
///
/// # Examples
///
/// ```
/// # extern crate leptos08 as leptos;
/// use leptos::prelude::*;
/// use musli_net::leptos08::{use_channel, use_handle, use_request};
/// use musli_net::web03::prelude::*;
///
/// mod api {
///     use musli::{Decode, Encode};
///     use musli_net::api;
///
///     #[derive(Encode, Decode)]
///     pub struct Subscribe;
///
///     #[derive(Encode, Decode)]
///     pub struct Subscribed {
///         pub count: u32,
///     }
///
///     api::define! {
///         pub type Counter;
///
///         impl Endpoint for Counter {
///             impl Request for Subscribe;
///             type Response<'de> = Subscribed;
///         }
///     }
/// }
///
/// #[component]
/// fn Counter() -> impl IntoView {
///     let handle = use_handle().unwrap_or_default();
///     let channel = use_channel(&handle);
///     let open = channel.open();
///     let request = use_request();
///     let (count, set_count) = signal(None::<u32>);
///
///     // Runs again every time the channel opens.
///     Effect::new(move |_| {
///         if open.get().is_none() {
///             return;
///         }
///
///         if let Some(channel) = channel.channel() {
///             request.set(
///                 channel
///                     .request()
///                     .body(api::Subscribe)
///                     .on_packet(move |packet: Result<ws::Packet<api::Counter>, ws::Error>| {
///                         if let Ok(response) = packet.and_then(|p| p.decode()) {
///                             set_count.set(Some(response.count));
///                         }
///                     })
///                     .send(),
///             );
///         }
///     });
///
///     move || match (open.get(), count.get()) {
///         (None, _) => String::from("Connecting..."),
///         (Some(..), None) => String::from("Loading..."),
///         (Some(..), Some(count)) => format!("Count: {count}"),
///     }
/// }
/// ```
pub fn use_channel<H>(handle: &Handle<H>) -> UseChannel<H>
where
    H: WebImpl,
{
    let (open, write) = signal(None);

    let channel = if *handle == Handle::default() {
        Local::empty()
    } else {
        let channel = handle
            .channel()
            .on_change({
                let handle = handle.clone();

                move |event: ChannelEvent| {
                    let opened = matches!(event, ChannelEvent::Opened(..));
                    set_open(write, opened.then(|| handle.generation()));
                }
            })
            .open();

        Local::new(channel)
    };

    UseChannel {
        channel: store(channel),
        open,
    }
}

/// The channel opened by [`use_channel`].
///
/// Every copy refers to the same channel.
pub struct UseChannel<H = Web03Impl>
where
    H: WebImpl,
{
    channel: StoredValue<Local<Channel<H>>>,
    open: ReadSignal<Option<u64>>,
}

impl<H> UseChannel<H>
where
    H: WebImpl,
{
    /// Follow whether the channel is open.
    ///
    /// The signal is `Some` while it is open, with the [generation] of the
    /// connection it was opened over, and `None` while it is not. An [`Effect`]
    /// which reads it runs again every time the channel opens, which is the point
    /// at which to send the requests which need it.
    ///
    /// [`Effect`]: leptos08::prelude::Effect
    /// [generation]: crate::web::Handle::generation
    pub fn open(&self) -> ReadSignal<Option<u64>> {
        self.open
    }

    /// Get the channel, for sending requests over it.
    ///
    /// This is `None` if the owner has been cleaned up, if the handle was never
    /// connected to a service, or from another thread than the one the channel
    /// was opened on.
    ///
    /// The channel stays open for as long as there is a clone of it, so do not
    /// keep the returned one around. A request made in response to the user can
    /// be queued with [`Channel::when_open`], so that it is sent even if the
    /// channel happens to be closed at the time.
    ///
    /// [`Channel::when_open`]: crate::web::Channel::when_open
    pub fn channel(&self) -> Option<Channel<H>> {
        self.channel
            .try_with_value(|stored| stored.get().cloned())
            .flatten()
    }
}

impl<H> Clone for UseChannel<H>
where
    H: WebImpl,
{
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<H> Copy for UseChannel<H> where H: WebImpl {}

impl<H> PartialEq for UseChannel<H>
where
    H: WebImpl,
{
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.channel == other.channel
    }
}

impl<H> Eq for UseChannel<H> where H: WebImpl {}

impl<H> fmt::Debug for UseChannel<H>
where
    H: WebImpl,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UseChannel")
            .field("channel", &self.channel())
            .finish()
    }
}
