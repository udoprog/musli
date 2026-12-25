//! Client side implementation for [`web-sys`] `0.3.x`.
//!
//! [`web-sys`]: <https://docs.rs/web-sys/0.3>
//!
//! # Examples
//!
//! This example uses [`web03`]:
//!
//! [`web03`]: crate::web03
//!
//! ```no_run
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
//! let service = ws::connect(ws::Connect::location("ws"))
//!     .on_error(|error| {
//!         tracing::error!("WebSocket error: {error}");
//!     })
//!     .build();
//!
//! let request = service
//!     .handle()
//!     .request()
//!     .body(api::HelloRequest {
//!         message: "Hello!",
//!     })
//!     .on_raw_packet(move |packet: Result<ws::RawPacket, ws::Error>| {
//!         match packet {
//!             Ok(packet) => {
//!                 if let Ok(response) = packet.decode::<api::HelloResponse>() {
//!                     tracing::info!("Response: {}", response.message);
//!                 }
//!             }
//!             Err(error) => {
//!                 tracing::error!("Request error: {error}");
//!             }
//!         }
//!     })
//!     .send();
//! ```

use alloc::rc::Rc;
use alloc::rc::Weak;
use alloc::string::String;

use wasm_bindgen02::JsCast;
use wasm_bindgen02::closure::Closure;
use web_sys03::js_sys::{ArrayBuffer, Math, Uint8Array};
use web_sys03::{BinaryType, CloseEvent, MessageEvent, WebSocket, Window, XmlHttpRequest, window};

use crate::api::Mode;
use crate::web::{
    Connect, EmptyCallback, Error, Location, ServiceBuilder, Shared, SocketImpl, WebImpl,
    WindowImpl,
};

pub mod prelude {
    //! The public facing API for use with web-sys `0.3.x`.

    pub mod ws {
        //! Organization module prefixing all exported items with `ws` for
        //! convenient namespacing.

        pub use crate::api::{ChannelId, Metadata};
        pub use crate::web::{
            Call, ChannelEvent, Connect, EmptyCallback, Error, KeyedRequests, Listener, Packet,
            Probe, RawPacket, Refused, Request, Requests, State, StateListener, Unreachable,
        };

        use crate::web03::Web03Impl;

        /// Implementation alias for [`connect`].
        ///
        /// [`connect`]: crate::web03::connect
        pub fn connect(connect: Connect) -> ServiceBuilder<EmptyCallback> {
            crate::web03::connect(connect)
        }

        /// Implementation alias for [`Service`].
        ///
        /// [`Service`]: crate::web::Service
        pub type Service = crate::web::Service<Web03Impl>;

        /// Implementation alias for [`Handle`].
        ///
        /// [`Handle`]: crate::web::Handle
        pub type Handle = crate::web::Handle<Web03Impl>;

        /// Implementation alias for [`Channel`].
        ///
        /// [`Channel`]: crate::web::Channel
        pub type Channel = crate::web::Channel<Web03Impl>;

        /// Implementation alias for [`RequestBuilder`].
        ///
        /// [`RequestBuilder`]: crate::web::RequestBuilder
        pub type RequestBuilder<'a, B, C> = crate::web::RequestBuilder<'a, Web03Impl, B, C>;

        /// Implementation alias for [`ServiceBuilder`].
        ///
        /// [`ServiceBuilder`]: crate::web::ServiceBuilder
        pub type ServiceBuilder<C> = crate::web::ServiceBuilder<Web03Impl, C>;
    }
}

/// Handles for websocket implementation.
#[doc(hidden)]
pub struct Handles {
    close: Closure<dyn Fn(CloseEvent)>,
    message: Closure<dyn Fn(MessageEvent)>,
    error: Closure<dyn Fn(web_sys03::Event)>,
}

/// WebSocket implementation for web-sys `0.3.x`.
///
/// See [`connect()`].
#[derive(Clone, Copy)]
pub enum Web03Impl {}

impl crate::web::sealed_socket::Sealed for WebSocket {}

impl SocketImpl for WebSocket {
    type Handles = Handles;

    #[inline]
    fn new(url: &str, handles: &Self::Handles) -> Result<Self, Error> {
        let this = WebSocket::new(url)?;
        this.set_binary_type(BinaryType::Arraybuffer);
        this.set_onclose(Some(handles.close.as_ref().unchecked_ref()));
        this.set_onmessage(Some(handles.message.as_ref().unchecked_ref()));
        this.set_onerror(Some(handles.error.as_ref().unchecked_ref()));
        Ok(this)
    }

    #[inline]
    fn send(&self, mode: Mode, data: &[u8]) -> Result<(), Error> {
        match mode {
            Mode::Binary => {
                self.send_with_u8_array(data)?;
            }
            Mode::Text => {
                // NB: A text frame is only ever written in a mode which
                // guarantees that everything in it is valid UTF-8, so the lossy
                // path is never taken.
                self.send_with_str(&String::from_utf8_lossy(data))?;
            }
            _ => {
                return Err(Error::encoding_header(
                    crate::format::Error::unsupported_mode(mode),
                ));
            }
        }

        Ok(())
    }

    #[inline]
    fn close(self) -> Result<(), Error> {
        // Clear event listeners to ensure they don't fire when we dispose of
        // the socket.
        WebSocket::set_onclose(&self, None);
        WebSocket::set_onmessage(&self, None);
        WebSocket::set_onerror(&self, None);
        WebSocket::close(&self)?;
        Ok(())
    }
}

impl crate::web::sealed_window::Sealed for Window {}

impl WindowImpl for Window {
    type Timeout = Timeout;
    type OnBeforeUnload = Event;
    type Probe = ProbeRequest;

    #[inline]
    fn new() -> Result<Self, Error> {
        let Some(window) = window() else {
            return Err(Error::message("No window in web-sys 0.3.x context"));
        };

        Ok(window)
    }

    #[inline]
    fn location(&self) -> Result<Location, Error> {
        let location = Window::location(self);

        Ok(Location {
            protocol: location.protocol()?,
            host: location.hostname()?,
            port: location.port()?,
        })
    }

    #[inline]
    fn onbeforeunload(&self, callback: impl Fn() + 'static) -> Result<Self::OnBeforeUnload, Error> {
        let closure = Closure::new(callback);

        // NB: Added next to any other listener, since the page can have one of
        // its own.
        self.add_event_listener_with_callback(BEFORE_UNLOAD, closure.as_ref().unchecked_ref())?;

        Ok(Event {
            window: self.clone(),
            closure,
        })
    }

    #[inline]
    fn set_timeout(
        &self,
        millis: u32,
        callback: impl Fn() + 'static,
    ) -> Result<Self::Timeout, Error> {
        let closure = Closure::new(callback);

        let id = self.set_timeout_with_callback_and_timeout_and_arguments_0(
            closure.as_ref().unchecked_ref(),
            // NB: A browser takes a negative timeout to mean straight away.
            i32::try_from(millis).unwrap_or(i32::MAX),
        )?;

        Ok(Timeout {
            window: self.clone(),
            id: Some(id),
            closure: Some(closure),
        })
    }

    #[inline]
    fn probe(
        &self,
        url: &str,
        callback: impl Fn(Result<u16, Error>) + 'static,
    ) -> Result<Self::Probe, Error> {
        let request = XmlHttpRequest::new()?;
        request.open_with_async("GET", url, true)?;
        request.set_request_header("X-Requested-With", "XMLHttpRequest")?;

        let closure = Closure::<dyn Fn()>::new({
            let request = request.clone();

            move || {
                // NB: A request which did not complete, such as one which
                // failed on the network or was refused by the browser, has the
                // status 0.
                let result = match request.status() {
                    Ok(0) => Err(Error::message("Request did not complete")),
                    Ok(status) => Ok(status),
                    Err(error) => Err(Error::from(error)),
                };

                callback(result);
            }
        });

        request.set_onloadend(Some(closure.as_ref().unchecked_ref()));
        request.send()?;

        Ok(ProbeRequest {
            request,
            _closure: closure,
        })
    }
}

/// An HTTP request sent by a probe, aborted when dropped.
#[doc(hidden)]
pub struct ProbeRequest {
    request: XmlHttpRequest,
    _closure: Closure<dyn Fn()>,
}

impl Drop for ProbeRequest {
    fn drop(&mut self) {
        // NB: The handler is cleared first, since aborting a request fires
        // its `loadend` event straight away.
        self.request.set_onloadend(None);
        _ = self.request.abort();
    }
}

pub struct Timeout {
    window: Window,
    id: Option<i32>,
    #[allow(dead_code)]
    closure: Option<Closure<dyn FnMut()>>,
}

impl Drop for Timeout {
    /// Disposes of the timeout, dually cancelling this timeout by calling
    /// `clearTimeout` directly.
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.window.clear_timeout_with_handle(id);
        }
    }
}

const BEFORE_UNLOAD: &str = "beforeunload";

/// A `beforeunload` listener, removed when dropped.
pub struct Event {
    window: Window,
    closure: Closure<dyn FnMut()>,
}

impl Drop for Event {
    fn drop(&mut self) {
        _ = self.window.remove_event_listener_with_callback(
            BEFORE_UNLOAD,
            self.closure.as_ref().unchecked_ref(),
        );
    }
}

impl crate::web::sealed_web::Sealed for Web03Impl {}

impl WebImpl for Web03Impl {
    type Window = Window;
    type Handles = Handles;
    type Socket = WebSocket;

    #[inline]
    fn random(range: u32) -> u32 {
        ((Math::random() * range as f64).round() as u32).min(range)
    }

    #[inline]
    #[allow(private_interfaces)]
    fn handles(shared: &Weak<Shared<Self>>) -> Self::Handles {
        let close = {
            let shared = shared.clone();

            Closure::new(move |e: CloseEvent| {
                if let Some(shared) = shared.upgrade() {
                    shared.web03_close(e);
                }
            })
        };

        let message = {
            let shared = shared.clone();

            Closure::new(move |e: MessageEvent| {
                if let Some(shared) = shared.upgrade() {
                    shared.web03_message(e);
                }
            })
        };

        let error = {
            let shared = shared.clone();

            // NB: A socket fires a plain event, which says nothing about what
            // went wrong.
            Closure::new(move |_: web_sys03::Event| {
                if let Some(shared) = shared.upgrade() {
                    shared.web03_error();
                }
            })
        };

        Self::Handles {
            close,
            message,
            error,
        }
    }
}

/// Construct a new [`ServiceBuilder`] associated with the given [`Connect`]
/// strategy.
#[inline]
pub fn connect(connect: Connect) -> ServiceBuilder<Web03Impl, EmptyCallback> {
    crate::web::connect(connect)
}

impl Shared<Web03Impl> {
    fn web03_close(self: &Rc<Self>, e: CloseEvent) {
        let code = e.code();
        let reason = e.reason();
        tracing::debug!(code, reason, "Close event");

        if let Err(e) = self.socket_closed(code, &reason) {
            self.on_error.call(e);
        }
    }

    fn web03_message(self: &Rc<Shared<Web03Impl>>, e: MessageEvent) {
        tracing::debug!("Message event");

        let data = e.data();

        // NB: The browser hands a text frame over as a string and a binary one
        // as an `ArrayBuffer`, which is what tells the two modes apart.
        let result = if let Some(text) = data.as_string() {
            self.text_message(&text)
        } else {
            let Ok(array_buffer) = data.dyn_into::<ArrayBuffer>() else {
                self.on_error
                    .call(Error::message("Expected message as ArrayBuffer or string"));
                return;
            };

            let array = Uint8Array::new(&array_buffer);
            let needed = array.length() as usize;

            let mut buf = self.next_buffer(needed);

            // SAFETY: We've sized the buffer appropriately above, and recycled
            // buffers are empty so nothing is left uninitialized.
            unsafe {
                array.raw_copy_to_ptr(buf.data.as_mut_ptr());
                buf.data.set_len(needed);
            }

            self.message(Mode::Binary, buf)
        };

        if let Err(e) = result {
            self.on_error.call(e);
        }
    }

    fn web03_error(self: &Rc<Self>) {
        tracing::debug!("Error event");

        if let Err(e) = self.close_and_reconnect() {
            self.on_error.call(e);
        }
    }
}
