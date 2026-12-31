//! The server side of the websocket protocol.
//!
//! See [`server()`] for how to use with [axum].
//!
//! A connection starts life as a [`Connect`], which cannot send anything.
//! [`Connect::connect`] performs the [negotiation protocol] and hands back the
//! [`Server`], so by the time there is anything able to write a message the
//! [`Format`] it will be encoded with has been agreed with the client. A client
//! which does not negotiate never gets a [`Server`] at all.
//!
//! Handlers are implemented via the [`Handler`] trait, which allows returning
//! various forms of responses dictated through the [`IntoResponse`] trait. This
//! is primarily implemented for `bool`, where returning `false` indicates that
//! the given request kind is not supported.
//!
//! A handler can also fail a request by returning an error, see
//! [Errors](#errors) below.
//!
//! A connection can carry the lists of several [`define!`] invocations, such
//! as one shipped by a library beside the application's own. Either one list
//! [includes] the other and its handler routes the included requests by
//! matching on their variant, or the handlers of the two lists are combined
//! with [`Handler::or`], which routes each request to the handler whose list
//! knows its id. In both cases a clash between the ids of the lists fails to
//! compile.
//!
//! [`define!`]: crate::api::define
//! [includes]: crate::api::define#including-other-lists
//!
//! ```
//! use musli_net::api::MessageId;
//! use musli_net::ws;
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
//!     #[derive(Encode, Decode)]
//!     pub struct TickEvent<'de> {
//!         pub message: &'de str,
//!         pub tick: u32,
//!     }
//!
//!     api::define! {
//!         pub type Hello;
//!
//!         impl Endpoint for Hello {
//!             impl<'de> Request for HelloRequest<'de>;
//!             type Response<'de> = HelloResponse<'de>;
//!         }
//!
//!         pub type Tick;
//!
//!         impl Broadcast for Tick {
//!             impl<'de> Event for TickEvent<'de>;
//!         }
//!     }
//! }
//!
//! #[derive(Debug, Clone)]
//! enum Broadcast {
//!     Tick { tick: u32 },
//! }
//!
//! #[derive(Clone)]
//! struct MyHandler;
//!
//! impl ws::Handler for MyHandler {
//!     type Id = api::Request;
//!     type Response = Option<()>;
//!
//!     async fn handle(
//!         &self,
//!         id: Self::Id,
//!         incoming: &mut ws::Incoming<'_>,
//!         outgoing: &mut ws::Outgoing<'_>,
//!     ) -> Self::Response {
//!         tracing::info!("Handling: {id:?}");
//!
//!         match id {
//!             api::Request::Hello => {
//!                 let request = incoming.read::<api::HelloRequest<'_>>()?;
//!
//!                 outgoing.write(api::HelloResponse {
//!                     message: request.message,
//!                 });
//!
//!                 Some(())
//!             }
//!             api::Request::Unknown(id) => {
//!                 tracing::info!("Unknown request id: {id}");
//!                 None
//!             }
//!         }
//!     }
//! }
//! ```
//!
//! # Errors
//!
//! A handler whose [`Handler::Response`] is a `Result<T, E>` fails the request
//! it is handling by returning `Err(E)`. What reaches the client depends on
//! `E`, see [`ResponseError`]:
//!
//! * Anything which implements [`fmt::Display`], such as a `String` or an
//!   `anyhow::Error`, is sent as *text*. The client sees the message through
//!   `web::Error::as_server_error`.
//! * A [`TypedError<E>`] is sent as a *typed error*. The value it wraps is
//!   encoded in the body format of the connection, just like a response, so
//!   the client can decode it back into `E` with `web::Error::server_error`
//!   instead of parsing a message. Its [`fmt::Display`] text is sent along as
//!   the message, so code which only looks at the message keeps working.
//! * An error type which implements [`ResponseError`] by hand decides for each
//!   error whether it is typed, which keeps internal failures out of what the
//!   client is told. See [`ResponseError`] for an example.
//!
//! Putting the error type in the API crate shared by the server and the client
//! keeps the two in agreement:
//!
//! ```
//! use core::fmt;
//!
//! use musli_net::ws::{self, TypedError};
//!
//! mod api {
//!     use musli::{Decode, Encode};
//!     use musli_net::api;
//!
//!     /// Why the server refused a request.
//!     #[derive(Debug, PartialEq, Encode, Decode)]
//!     pub enum ServerError {
//!         NotFound,
//!         Forbidden { reason: String },
//!     }
//!
//!     #[derive(Encode, Decode)]
//!     pub struct DeleteRequest {
//!         pub id: u32,
//!     }
//!
//!     #[derive(Encode, Decode)]
//!     pub struct DeleteResponse;
//!
//!     api::define! {
//!         pub type Delete;
//!
//!         impl Endpoint for Delete {
//!             impl Request for DeleteRequest;
//!             type Response<'de> = DeleteResponse;
//!         }
//!     }
//! }
//!
//! impl fmt::Display for api::ServerError {
//!     fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
//!         match self {
//!             Self::NotFound => write!(f, "Not found"),
//!             Self::Forbidden { reason } => write!(f, "Forbidden: {reason}"),
//!         }
//!     }
//! }
//!
//! #[derive(Clone)]
//! struct MyHandler;
//!
//! impl ws::Handler for MyHandler {
//!     type Id = api::Request;
//!     type Response = Result<bool, TypedError<api::ServerError>>;
//!
//!     async fn handle(
//!         &self,
//!         id: Self::Id,
//!         incoming: &mut ws::Incoming<'_>,
//!         outgoing: &mut ws::Outgoing<'_>,
//!     ) -> Self::Response {
//!         match id {
//!             api::Request::Delete => {
//!                 let Some(request) = incoming.read::<api::DeleteRequest>() else {
//!                     return Ok(false);
//!                 };
//!
//!                 if request.id == 0 {
//!                     // `?` converts into a `TypedError` too.
//!                     return Err(TypedError(api::ServerError::Forbidden {
//!                         reason: String::from("The root cannot be deleted"),
//!                     }));
//!                 }
//!
//!                 outgoing.write(api::DeleteResponse);
//!                 Ok(true)
//!             }
//!             api::Request::Unknown(..) => Ok(false),
//!         }
//!     }
//! }
//! ```
//!
//! On the client, the error such a request fails with decodes back with
//! `error.server_error::<api::ServerError>()`, which returns `Ok(None)` for an
//! error which is not typed. See `web::Error::server_error` and
//! `client::Error::server_error`.
//!
//! Errors the server produces on its own, such as for a request no handler
//! supports or one which could not be decoded, are always text, so a client
//! should be prepared for a server error which carries no payload.
//!
//! # Broadcast origin
//!
//! A broadcast can say which channel caused it. When a request over a
//! channel changes something every client shows, write the resulting
//! broadcast with [`Server::broadcast_from`] and the [`Incoming::channel`] of
//! that request as its origin. The client reads the origin back as the
//! channel of the broadcast packet, so the page which made the change can
//! recognize its own echo with `web::Packet::is_from` and skip it, while every
//! other page applies it. There is no need to carry the origin in the body of
//! the event.
//!
//! This relies on channel ids being unique across every connection, since
//! the broadcast is written by the [`Server`] of each connection and not only
//! the one the request came in over. That is the default, see
//! [`ChannelAllocator`].
//!
//! ```
//! use musli_net::protocol::ChannelId;
//! use musli_net::ws;
//! use tokio::sync::broadcast::Sender;
//!
//! mod api {
//!     use musli::{Decode, Encode};
//!     use musli_net::api;
//!
//!     #[derive(Encode, Decode)]
//!     pub struct RenameRequest<'de> {
//!         pub name: &'de str,
//!     }
//!
//!     #[derive(Encode, Decode)]
//!     pub struct RenameResponse;
//!
//!     #[derive(Encode, Decode)]
//!     pub struct RenamedEvent<'de> {
//!         pub name: &'de str,
//!     }
//!
//!     api::define! {
//!         pub type Rename;
//!
//!         impl Endpoint for Rename {
//!             impl<'de> Request for RenameRequest<'de>;
//!             type Response<'de> = RenameResponse;
//!         }
//!
//!         pub type Renamed;
//!
//!         impl Broadcast for Renamed {
//!             impl<'de> Event for RenamedEvent<'de>;
//!         }
//!     }
//! }
//!
//! /// A change which every connection forwards to its client.
//! #[derive(Clone)]
//! struct Change {
//!     name: String,
//!     /// The channel whose request made the change.
//!     origin: ChannelId,
//! }
//!
//! #[derive(Clone)]
//! struct MyHandler {
//!     changes: Sender<Change>,
//! }
//!
//! impl ws::Handler for MyHandler {
//!     type Id = api::Request;
//!     type Response = Option<()>;
//!
//!     async fn handle(
//!         &self,
//!         id: Self::Id,
//!         incoming: &mut ws::Incoming<'_>,
//!         outgoing: &mut ws::Outgoing<'_>,
//!     ) -> Self::Response {
//!         match id {
//!             api::Request::Rename => {
//!                 let request = incoming.read::<api::RenameRequest<'_>>()?;
//!
//!                 _ = self.changes.send(Change {
//!                     name: request.name.to_owned(),
//!                     origin: incoming.channel(),
//!                 });
//!
//!                 outgoing.write(api::RenameResponse);
//!                 Some(())
//!             }
//!             api::Request::Unknown(..) => None,
//!         }
//!     }
//! }
//!
//! /// Called by the connection loop of every connection for each change it
//! /// receives from the shared sender.
//! fn forward<S>(server: &mut ws::Server<S, MyHandler>, change: &Change) -> Result<(), ws::Error>
//! where
//!     S: ws::ServerImpl,
//!     ws::Error: From<S::Error>,
//! {
//!     server.broadcast_from(api::RenamedEvent { name: &change.name }, change.origin)
//! }
//! ```
//!
//! The client which sent the request compares the origin to its own channel:
//!
//! ```text
//! if packet.is_from(channel.id()) {
//!     // Our own change, which is already shown.
//!     return;
//! }
//! ```
//!
//! `is_from` is never true for [`ChannelId::NONE`], so a page which has not
//! opened its channel yet, or a broadcast written with [`Server::broadcast`],
//! never counts as an echo.
//!
//! [`server()`]: crate::axum08::server
//! [axum]: <https://docs.rs/axum>
//! [negotiation protocol]: crate::protocol#negotiating-the-format

use core::convert::Infallible;
use core::fmt::{self, Write};
use core::future::Future;
use core::mem;
use core::num::NonZeroU16;
use core::ops::ControlFlow;
use core::pin::Pin;
use core::task::{Context, Poll};

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque, btree_map};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use bytes::Bytes;
use musli::alloc::Global;
use rand::prelude::*;
use rand::rngs::SmallRng;
use tokio::task::{self, JoinError, JoinSet};
use tokio::time::{Duration, Instant, Sleep};

use crate::Buf;
use crate::api::{Broadcast, DecodeBody, EncodeBody, Event, Id, IdSet, MessageId};
use crate::buf::{BufPool, InvalidFrame};
use crate::format::{self, Format};
use crate::protocol::{
    self, ChannelId, ErrorMessage, Metadata, Mode, RequestHeader, ResponseHeader, VERSION,
};

const MAX_CAPACITY: usize = 1048576;
const DEFAULT_MAX_IN_FLIGHT: usize = 128;
const DEFAULT_MAX_OUTBOUND: usize = 8 * 1048576;
/// The default number of channels one client may hold open at once.
const DEFAULT_MAX_CHANNELS: usize = 1024;
const CLOSE_NORMAL: u16 = 1000;
const CLOSE_PROTOCOL_ERROR: u16 = 1002;
const CLOSE_POLICY_VIOLATION: u16 = 1008;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(30);
const PING_TIMEOUT: Duration = Duration::from_secs(10);
/// A shorter ping interval would keep [`Server::run`] busy doing nothing else.
const MIN_PING_INTERVAL: Duration = Duration::from_millis(1);
/// Stands in for a deadline too far out to be represented by an [`Instant`].
const FAR_FUTURE: Duration = Duration::from_secs(86400 * 365 * 30);
const DEFAULT_SEED: u64 = 0xdeadbeef;

/// A websocket message.
#[derive(Debug)]
pub(crate) enum Message {
    /// A text message.
    Text(Bytes),
    /// A binary message.
    Binary(Bytes),
    /// A ping message.
    Ping,
    /// A pong message.
    Pong(Bytes),
    /// A close message.
    Close,
}

pub(crate) mod socket_sealed {
    pub trait Sealed {}
}

pub(crate) trait SocketImpl
where
    Self: self::socket_sealed::Sealed,
{
    #[doc(hidden)]
    type Message;

    #[doc(hidden)]
    type Error: fmt::Debug;

    #[doc(hidden)]
    fn poll_next(
        self: Pin<&mut Self>,
        ctx: &mut Context<'_>,
    ) -> Poll<Option<Result<Message, Self::Error>>>;

    #[doc(hidden)]
    fn poll_ready(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>>;

    #[doc(hidden)]
    fn start_send(self: Pin<&mut Self>, item: Self::Message) -> Result<(), Self::Error>;

    #[doc(hidden)]
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>>;
}

pub(crate) mod server_sealed {
    pub trait Sealed {}
}

/// The details of how a [`Server`] is implemented.
///
/// See [`AxumServer`] for an example.
///
/// [`AxumServer`]: crate::axum08::AxumServer
pub trait ServerImpl
where
    Self: self::server_sealed::Sealed,
{
    #[doc(hidden)]
    type Error: fmt::Debug;

    #[doc(hidden)]
    type Message;

    #[doc(hidden)]
    #[allow(private_bounds)]
    type Socket: SocketImpl<Message = Self::Message, Error = Self::Error>;

    #[doc(hidden)]
    fn ping(data: Bytes) -> Self::Message;

    #[doc(hidden)]
    fn binary(data: &[u8]) -> Self::Message;

    #[doc(hidden)]
    fn text(data: &[u8]) -> Self::Message;

    #[doc(hidden)]
    fn close(code: u16, reason: &str) -> Self::Message;
}

#[derive(Debug)]
enum ErrorKind {
    #[cfg(feature = "axum-core05")]
    AxumCore05 {
        error: axum_core05::Error,
    },
    FormatError,
    InvalidFrame {
        error: InvalidFrame,
    },
    Incoming {
        error: format::Error,
    },
    Outgoing {
        error: format::Error,
    },
    EncodeBroadcastHeader {
        error: format::Error,
    },
    EncodeBroadcast {
        error: format::Error,
    },
    EncodeConnectHeader {
        error: format::Error,
    },
    ErrorMessageHeader {
        error: format::Error,
    },
    ErrorMessage {
        error: format::Error,
    },
    EncodeErrorPayload {
        error: format::Error,
    },
    OutOfBounds {
        offset: usize,
        len: usize,
    },
    /// The connection went away before the format had been negotiated.
    NotNegotiated,
    /// The client sent a message other than a negotiation as its first message.
    ExpectedNegotiate {
        id: Option<MessageId>,
    },
    /// The client sent a malformed envelope during negotiation.
    NegotiateHeader {
        error: format::Error,
    },
    /// The client wrote a header this build does not know about, which means it
    /// is speaking a protocol this server does not have.
    UnknownHeader {
        error: format::Error,
    },
    /// The client stated a protocol version this server does not speak.
    UnsupportedVersion {
        error: format::Error,
    },
    /// The client stated an application version other than the one this
    /// server states, see [`Connect::app_version`].
    Incompatible {
        server: u32,
        client: u32,
    },
    /// The client sent invalid connection metadata.
    InvalidMetadata {
        error: format::Error,
    },
    /// [`Handler::connect`] refused the connection.
    Refused {
        code: u16,
        reason: String,
    },
}

/// The error produced by the server side of the websocket protocol
#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
}

impl Error {
    #[inline]
    const fn new(kind: ErrorKind) -> Self {
        Self { kind }
    }

    pub(crate) fn incoming(error: format::Error) -> Self {
        Self::new(ErrorKind::Incoming { error })
    }

    pub(crate) fn outgoing(error: format::Error) -> Self {
        Self::new(ErrorKind::Outgoing { error })
    }

    pub(crate) fn encode_broadcast_header(error: format::Error) -> Self {
        Self::new(ErrorKind::EncodeBroadcastHeader { error })
    }

    pub(crate) fn encode_broadcast(error: format::Error) -> Self {
        Self::new(ErrorKind::EncodeBroadcast { error })
    }

    pub(crate) fn encode_connect_header(error: format::Error) -> Self {
        Self::new(ErrorKind::EncodeConnectHeader { error })
    }

    pub(crate) fn encode_error_message_header(error: format::Error) -> Self {
        Self::new(ErrorKind::ErrorMessageHeader { error })
    }

    pub(crate) fn encode_error_message(error: format::Error) -> Self {
        Self::new(ErrorKind::ErrorMessage { error })
    }

    /// Test if the connection was refused because the client speaks another
    /// version of the protocol, or states an application version other than
    /// the one this server states.
    ///
    /// This is what [`Connect::connect`] fails with for a client built against
    /// a different version of this crate or of the application's API, see
    /// [`Error::unsupported_version`] and [`Connect::app_version`].
    /// [`Server::run`] fails with it too, if the client changes protocol
    /// version after the negotiation. It is the client which is out of date (or
    /// the server), not the connection which is broken, so it is usually worth
    /// logging at a lower level than other errors.
    ///
    /// A message which states no protocol version at all is malformed, and
    /// this does not hold for it.
    #[inline]
    pub fn is_incompatible(&self) -> bool {
        matches!(self.kind, ErrorKind::Incompatible { .. }) || self.unsupported_version().is_some()
    }

    /// Check if the client speaks a version of the protocol other than
    /// [`protocol::VERSION`], and if so return the version it states.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::ws;
    ///
    /// fn report(error: ws::Error) {
    ///     match error.unsupported_version() {
    ///         Some(version) => println!("Client speaks protocol version {version}"),
    ///         None => println!("{error}"),
    ///     }
    /// }
    /// # let _ = report;
    /// ```
    #[inline]
    pub fn unsupported_version(&self) -> Option<u32> {
        match &self.kind {
            // NB: Zero means that no version is stated, so the message is
            // malformed rather than from a client of another version.
            ErrorKind::UnsupportedVersion { error } => {
                error.unsupported_version().filter(|&version| version != 0)
            }
            _ => None,
        }
    }

    /// Test if the connection was refused by [`Handler::connect`].
    ///
    /// This is what [`Connect::connect`] fails with once the close frame
    /// carrying the [`Refuse`] has been sent.
    #[inline]
    pub fn is_refused(&self) -> bool {
        matches!(self.kind, ErrorKind::Refused { .. })
    }
}

impl fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            #[cfg(feature = "axum-core05")]
            ErrorKind::AxumCore05 { .. } => write!(f, "Error in axum-core"),
            ErrorKind::FormatError => write!(f, "Error formatting error response"),
            ErrorKind::InvalidFrame { error } => error.fmt(f),
            ErrorKind::Incoming { .. } => {
                write!(f, "Encoding error when decoding incoming message")
            }
            ErrorKind::Outgoing { .. } => {
                write!(f, "Encoding error when encoding outgoing message")
            }
            ErrorKind::EncodeBroadcastHeader { .. } => {
                write!(f, "Encoding error when encoding broadcast header")
            }
            ErrorKind::EncodeBroadcast { .. } => {
                write!(f, "Encoding error when broadcasting message")
            }
            ErrorKind::EncodeConnectHeader { .. } => {
                write!(f, "Encoding error when encoding connect header")
            }
            ErrorKind::ErrorMessageHeader { .. } => {
                write!(f, "Encoding error when encoding error message header")
            }
            ErrorKind::ErrorMessage { .. } => {
                write!(f, "Encoding error when encoding error message")
            }
            ErrorKind::EncodeErrorPayload { .. } => {
                write!(f, "Encoding error when encoding typed error")
            }
            ErrorKind::OutOfBounds { offset, len } => {
                write!(
                    f,
                    "Error when reading message: offset {} is out of bounds for length {}",
                    offset, len
                )
            }
            ErrorKind::NotNegotiated => {
                write!(f, "Connection closed before the format was negotiated")
            }
            ErrorKind::ExpectedNegotiate { id } => match id {
                Some(id) => write!(
                    f,
                    "Expected a negotiation as the first message, but got message id `{id}`"
                ),
                None => write!(
                    f,
                    "Expected a negotiation as the first message, but got no message id"
                ),
            },
            ErrorKind::NegotiateHeader { .. } => {
                write!(f, "Encoding error when decoding negotiation header")
            }
            ErrorKind::UnknownHeader { error } => {
                write!(f, "Client sent a header this server does not know: {error}")
            }
            ErrorKind::UnsupportedVersion { error } => {
                write!(f, "Client speaks a different protocol: {error}")
            }
            ErrorKind::Incompatible { server, client } => {
                write!(
                    f,
                    "Client states application version {client}, this server states {server}"
                )
            }
            ErrorKind::InvalidMetadata { error } => {
                write!(f, "Client sent invalid connection metadata: {error}")
            }
            ErrorKind::Refused { code, reason } => {
                write!(f, "Connection refused with code {code}: {reason}")
            }
        }
    }
}

impl core::error::Error for Error {
    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match &self.kind {
            #[cfg(feature = "axum-core05")]
            ErrorKind::AxumCore05 { error } => Some(error),
            ErrorKind::Incoming { error } => Some(error),
            ErrorKind::Outgoing { error } => Some(error),
            ErrorKind::EncodeBroadcastHeader { error } => Some(error),
            ErrorKind::EncodeBroadcast { error } => Some(error),
            ErrorKind::EncodeConnectHeader { error } => Some(error),
            ErrorKind::ErrorMessageHeader { error } => Some(error),
            ErrorKind::ErrorMessage { error } => Some(error),
            ErrorKind::EncodeErrorPayload { error } => Some(error),
            ErrorKind::NegotiateHeader { error } => Some(error),
            ErrorKind::UnknownHeader { error } => Some(error),
            ErrorKind::UnsupportedVersion { error } => Some(error),
            ErrorKind::InvalidMetadata { error } => Some(error),
            _ => None,
        }
    }
}

#[cfg(feature = "axum-core05")]
impl From<axum_core05::Error> for Error {
    #[inline]
    fn from(error: axum_core05::Error) -> Self {
        Self::new(ErrorKind::AxumCore05 { error })
    }
}

impl From<ErrorKind> for Error {
    #[inline]
    fn from(kind: ErrorKind) -> Self {
        Self::new(kind)
    }
}

impl From<InvalidFrame> for Error {
    #[inline]
    fn from(error: InvalidFrame) -> Self {
        Self::new(ErrorKind::InvalidFrame { error })
    }
}

type Result<T, E = Error> = core::result::Result<T, E>;

/// The refusal of a connection by [`Handler::connect`].
///
/// The connection is closed with a close frame carrying the code and reason,
/// and [`Connect::connect`] fails with an error for which
/// [`Error::is_refused`] holds.
///
/// # Examples
///
/// ```
/// use musli_net::ws::Refuse;
///
/// let refuse = Refuse::new("Impersonation has ended");
/// assert_eq!(refuse.code(), Refuse::CODE);
///
/// let refuse = Refuse::with_code(4401, "Unauthorized");
/// assert_eq!(refuse.code(), 4401);
/// assert_eq!(refuse.reason(), "Unauthorized");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refuse {
    code: u16,
    reason: String,
}

impl Refuse {
    /// The close code used by [`Refuse::new`].
    pub const CODE: u16 = 4000;

    /// The most bytes of a reason a close frame carries.
    const MAX_REASON: usize = 123;

    /// Refuse with [`Refuse::CODE`] and `reason`.
    ///
    /// The reason is cut to the 123 bytes a close frame can carry.
    #[inline]
    pub fn new(reason: impl AsRef<str>) -> Self {
        Self::with_code(Self::CODE, reason)
    }

    /// Refuse with `code` and `reason`.
    ///
    /// The reason is cut to the 123 bytes a close frame can carry.
    ///
    /// # Panics
    ///
    /// Panics if `code` is outside of `4000..=4999`, the range RFC 6455 leaves
    /// to applications.
    pub fn with_code(code: u16, reason: impl AsRef<str>) -> Self {
        assert!(
            (4000..=4999).contains(&code),
            "Refusal close code {code} is outside of 4000..=4999"
        );

        let reason = reason.as_ref();
        let mut end = reason.len().min(Self::MAX_REASON);

        while !reason.is_char_boundary(end) {
            end -= 1;
        }

        Self {
            code,
            reason: reason[..end].into(),
        }
    }

    /// The close code.
    #[inline]
    pub fn code(&self) -> u16 {
        self.code
    }

    /// The reason, as sent in the close frame.
    #[inline]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// The response meta from handling a request.
pub struct Response {
    handled: bool,
}

/// An error a handler can fail a request with.
///
/// This decides what the client receives, see [Errors](self#errors). It is
/// implemented for:
///
/// * Every type which implements [`fmt::Display`], which is sent as text. The
///   client sees it through `web::Error::as_server_error`.
/// * [`TypedError<E>`], which is sent as a typed error. The client can decode
///   it back into `E` with `web::Error::server_error`.
///
/// It can also be implemented by hand for an error type which does not
/// implement [`fmt::Display`], to decide per error whether it is typed. This is
/// useful to keep internal failures out of the typed error the client sees.
///
/// # Examples
///
/// ```
/// use core::fmt;
///
/// use musli::{Decode, Encode};
/// use musli_net::ws::{self, ErrorPayload, ResponseError};
///
/// /// The error the client is told about, shared through the API crate.
/// #[derive(Debug, Encode, Decode)]
/// pub enum AuthError {
///     Expired,
///     Denied,
/// }
///
/// /// What the handler fails with.
/// enum HandlerError {
///     Auth(AuthError),
///     Internal(String),
/// }
///
/// impl ResponseError for HandlerError {
///     fn fmt_message(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         match self {
///             HandlerError::Auth(AuthError::Expired) => write!(f, "Session expired"),
///             HandlerError::Auth(AuthError::Denied) => write!(f, "Access denied"),
///             // NB: The details stay on the server.
///             HandlerError::Internal(..) => write!(f, "Internal error"),
///         }
///     }
///
///     fn encode_payload(&self, payload: ErrorPayload<'_>) -> Result<(), ws::Error> {
///         match self {
///             HandlerError::Auth(error) => payload.encode(error),
///             // Not encoding anything sends the message alone.
///             HandlerError::Internal(..) => Ok(()),
///         }
///     }
/// }
/// ```
pub trait ResponseError
where
    Self: 'static + Send,
{
    /// Write the human readable message of the error.
    ///
    /// This is sent for every error, typed or not. The client shows it in the
    /// [`fmt::Display`] of its error and returns it from
    /// `web::Error::as_server_error`.
    fn fmt_message(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result;

    /// Encode the typed payload of the error, if it has one, by calling
    /// [`ErrorPayload::encode`].
    ///
    /// Returning without encoding anything, which is what the default
    /// implementation does, sends the message alone. If this errors the
    /// message is sent alone as well, since the client is better served by
    /// the message than by no response at all.
    #[inline]
    fn encode_payload(&self, payload: ErrorPayload<'_>) -> Result<(), Error> {
        _ = payload;
        Ok(())
    }
}

impl<E> ResponseError for E
where
    E: 'static + Send + fmt::Display,
{
    #[inline]
    fn fmt_message(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl<E> ResponseError for TypedError<E>
where
    E: 'static + Send + fmt::Display + EncodeBody,
{
    #[inline]
    fn fmt_message(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }

    #[inline]
    fn encode_payload(&self, payload: ErrorPayload<'_>) -> Result<(), Error> {
        payload.encode(&self.0)
    }
}

/// Where [`ResponseError::encode_payload`] writes the typed payload of an
/// error.
pub struct ErrorPayload<'a> {
    format: Format,
    out: &'a mut Vec<u8>,
    encoded: &'a mut bool,
}

impl ErrorPayload<'_> {
    /// The format the payload is encoded with, which is the format of the
    /// connection.
    #[inline]
    pub fn format(&self) -> Format {
        self.format
    }

    /// Encode `value` as the typed payload of the error.
    ///
    /// The client decodes it with `web::Error::server_error`.
    ///
    /// # Errors
    ///
    /// Errors if `value` cannot be encoded.
    pub fn encode<T>(self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + EncodeBody,
    {
        self.out.clear();

        if let Err(error) = format::encode(self.format, self.out, value) {
            self.out.clear();
            return Err(Error::new(ErrorKind::EncodeErrorPayload { error }));
        }

        *self.encoded = true;
        Ok(())
    }
}

/// Display adapter for the message of a [`ResponseError`].
struct ErrorMessageDisplay<'a, E>(&'a E)
where
    E: ?Sized;

impl<E> fmt::Display for ErrorMessageDisplay<'_, E>
where
    E: ?Sized + ResponseError,
{
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt_message(f)
    }
}

/// A handler error which reaches the client as a typed value.
///
/// The wrapped error is encoded in the body format of the connection, and the
/// client decodes it back with `web::Error::server_error` (or
/// `client::Error::server_error`). Its [`fmt::Display`] text is sent along as
/// the message of the error, which is what a client that does not decode the
/// payload sees. See [Errors](self#errors) for an example.
///
/// If the error cannot be encoded the client receives the message alone, as
/// if it was a plain text error.
///
/// This deliberately does not implement [`fmt::Display`] itself, since that
/// would make it a text error. Use [`TypedError::get`] or the public field to
/// get at the error.
///
/// # Examples
///
/// ```
/// use musli_net::ws::TypedError;
///
/// fn check(value: u32) -> Result<u32, TypedError<String>> {
///     if value == 0 {
///         // Converted with `From` by the question mark operator.
///         Err::<(), _>(String::from("Zero is not allowed"))?;
///     }
///
///     Ok(value)
/// }
///
/// let error = check(0).unwrap_err();
/// assert_eq!(error.get(), "Zero is not allowed");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TypedError<E>(pub E);

impl<E> TypedError<E> {
    /// Wrap an error.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::ws::TypedError;
    ///
    /// let error = TypedError::new(42u32);
    /// assert_eq!(error.into_inner(), 42);
    /// ```
    #[inline]
    pub const fn new(error: E) -> Self {
        Self(error)
    }

    /// Get a reference to the wrapped error.
    #[inline]
    pub const fn get(&self) -> &E {
        &self.0
    }

    /// Unwrap the error.
    #[inline]
    pub fn into_inner(self) -> E {
        self.0
    }
}

impl<E> From<E> for TypedError<E> {
    #[inline]
    fn from(error: E) -> Self {
        Self(error)
    }
}

/// Trait governing how something can be converted into a response.
pub trait IntoResponse
where
    Self: 'static + Send,
{
    /// The error variant being produced, see [`ResponseError`].
    type Error: ResponseError;

    /// Convert self into a response.
    fn into_response(self) -> Result<Response, Self::Error>;
}

/// Implement [`IntoResponse`] for unit types `()`.
///
/// This indicates that the request has been handled.
impl IntoResponse for () {
    type Error = Infallible;

    #[inline]
    fn into_response(self) -> Result<Response, Self::Error> {
        Ok(Response { handled: true })
    }
}

/// Implement [`IntoResponse`] for `bool`.
///
/// On `true`, this means that the request was supported `false` means that it
/// wasn't.
impl IntoResponse for bool {
    type Error = Infallible;

    #[inline]
    fn into_response(self) -> Result<Response, Self::Error> {
        Ok(Response { handled: self })
    }
}

/// Implement [`IntoResponse`] for [`Result`] types.
///
/// The [`Err`] variant fails the request, and is sent to the client as
/// described by [`ResponseError`]: anything which implements [`fmt::Display`]
/// as a text message, and a [`TypedError`] as a typed error.
///
/// [`Result`]: core::result::Result
impl<T, E> IntoResponse for Result<T, E>
where
    T: IntoResponse<Error = Infallible>,
    E: ResponseError,
{
    type Error = E;

    #[inline]
    fn into_response(self) -> Result<Response, E> {
        match self {
            Ok(into_response) => match IntoResponse::into_response(into_response) {
                Ok(response) => Ok(response),
                Err(error) => match error {},
            },
            Err(error) => Err(error),
        }
    }
}

/// Implement [`IntoResponse`] for [`Option`] types.
///
/// This will propagate any responses for the interior value if present. If the
/// value is [`None`] this will be treated as unhandled. This can be useful when
/// used in combination with [`Incoming::read`] since it returns an [`Option`].
impl<T> IntoResponse for Option<T>
where
    T: IntoResponse,
{
    type Error = T::Error;

    #[inline]
    fn into_response(self) -> Result<Response, Self::Error> {
        match self {
            Some(value) => value.into_response(),
            None => Ok(Response { handled: false }),
        }
    }
}

/// A handler for incoming requests.
///
/// See [`server()`] for how to use with `axum`.
///
/// [`server()`]: crate::axum08::server
pub trait Handler
where
    Self: 'static + Send + Clone,
{
    /// The type of message id used.
    type Id: Id;
    /// The response type returned by the handler.
    type Response: IntoResponse;

    /// Indicates that a `channel` has been opened.
    ///
    /// This indicates that you are communicating with a client that has opened
    /// a channel with [`Handle::channel`].
    ///
    /// After this has been called, you can expected to receive requests from
    /// the [`ChannelId`] corresponding to `channel`. The channel id of incoming
    /// requests can be inspected with [`Incoming::channel`].
    ///
    /// The channel is open once this completes. Requests which do not use the
    /// channel are handled in the meantime, but the channel hooks of one
    /// connection run one at a time, in the order the client opened and closed
    /// its channels. If this panics the client is told that the channel could
    /// not be opened.
    ///
    /// [`Handle::channel`]: crate::web::Handle::channel
    fn open_channel<'this>(
        &'this self,
        channel: ChannelId,
    ) -> impl Future<Output = ()> + Send + 'this {
        async {
            _ = channel;
        }
    }

    /// Indicates that a `channel` has been cleanly closed.
    ///
    /// This indicates that communicating with a client that has opened a
    /// channel with [`Handle::channel`] has been cleanly closed, which occurs
    /// when the channel is cleanly closed by dropping the last handle to it.
    ///
    /// The id of the channel is not used for another one until this completes.
    /// If the connection ends in the meantime, [`Server::run`] waits for this
    /// for at most [`Connect::close_timeout`].
    ///
    /// [`Handle::channel`]: crate::web::Handle::channel
    fn close_channel<'this>(
        &'this self,
        channel: ChannelId,
    ) -> impl Future<Output = ()> + Send + 'this {
        async {
            _ = channel;
        }
    }

    /// Accept or refuse a connection given the [`Metadata`] the client
    /// stated, see [connection metadata].
    ///
    /// This is called exactly once per connection from [`Connect::connect`],
    /// after the protocol and application versions have been checked and
    /// before the negotiation is answered, so it can set up or replace the
    /// per-connection state held by the handler before any request reaches
    /// [`Handler::handle`]. Returning [`Refuse`] closes the connection.
    ///
    /// Keepalive is not serviced while this runs, so it should not take long.
    ///
    /// By default every connection is accepted.
    ///
    /// [connection metadata]: crate::protocol#connection-metadata
    fn connect<'this>(
        &'this mut self,
        metadata: &'this Metadata,
    ) -> impl Future<Output = Result<(), Refuse>> + Send + 'this {
        async {
            _ = metadata;
            Ok(())
        }
    }

    /// Handle a request.
    ///
    /// A response which reports the request as handled (such as `()`, `true`
    /// or `Ok(())`) must have written a response with [`Outgoing::write`].
    /// If it did not, the client is sent an error stating that the handler
    /// wrote no response, rather than being left waiting for one.
    ///
    /// If this panics, the client is sent an error for the request and the
    /// connection stays up.
    ///
    /// The requests of one connection are handled concurrently, so they can
    /// complete in a different order than they were sent. Setting
    /// [`Connect::max_in_flight`] to 1 handles them one at a time, in order.
    ///
    /// # Cancellation
    ///
    /// Dropping the [`Server`] cancels this at any `.await`. That usually follows
    /// the connection closing, which the client can cause at any time, since
    /// [`Server::run`] does not wait for requests which are being handled. Work
    /// which has to complete should be spawned as a task of its own.
    fn handle<'this>(
        &'this self,
        id: Self::Id,
        incoming: &'this mut Incoming<'_>,
        outgoing: &'this mut Outgoing<'_>,
    ) -> impl Future<Output = Self::Response> + Send + 'this;

    /// Combine this handler with `other`, routing each request to the
    /// handler whose list of ids knows it.
    ///
    /// See [`Or`] for how requests are routed.
    #[inline]
    fn or<H>(self, other: H) -> Or<Self, H>
    where
        H: Handler,
    {
        Or::new(self, other)
    }
}

/// A [`Handler`] which routes each request to one of two handlers, by the ids
/// their [`Handler::Id`] types know. Constructed with [`Handler::or`].
///
/// This is how a library which ships its own [`define!`] list, and a handler
/// for it, is carried on the same connection as an application's own list.
///
/// A request is handled by:
///
/// * The first handler if its id is in the [`Id::IDS`] of the first handler.
/// * Otherwise the second handler if its id is in the [`Id::IDS`] of the
///   second handler.
/// * Otherwise the first handler, as an unknown id, such as the `Unknown`
///   variant of a `Request` enum generated by [`define!`].
///
/// Both handlers are told about every channel which is opened and closed,
/// the first one first.
///
/// The [`Handler::Id`] of this handler is an [`Either`] of the two, and so is
/// its [`Handler::Response`].
///
/// # Id collisions
///
/// The two lists may not share an id. This is checked at compile time where
/// the handler is constructed, once the code doing so is built: being generic,
/// the check is evaluated when the code is compiled to a binary, so `cargo
/// check` does not report it. To check it earlier, assert that the [`Id::IDS`]
/// of the two lists are disjoint in a `const` item, see [`IdSet`].
///
/// A handler whose list [includes] the list of the other handler shares every
/// one of its ids, so it fails to compile as well. Such a handler instead
/// routes the requests of the included list itself, by matching on the
/// variant the list was included as.
///
/// ```compile_fail
/// use musli_net::ws::{self, Handler};
///
/// mod a {
///     # use musli::{Decode, Encode};
///     # use musli_net::api;
///     # #[derive(Encode, Decode)] pub struct HelloRequest;
///     api::define! {
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl Request for HelloRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// mod b {
///     # use musli::{Decode, Encode};
///     # use musli_net::api;
///     # #[derive(Encode, Decode)] pub struct HelloRequest;
///     // Its default id is `"Hello"`, just like `a::Hello`.
///     api::define! {
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl Request for HelloRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// # #[derive(Clone)] struct A;
/// # impl ws::Handler for A {
/// #     type Id = a::Request;
/// #     type Response = bool;
/// #     async fn handle(&self, _: Self::Id, _: &mut ws::Incoming<'_>, _: &mut ws::Outgoing<'_>) -> bool { false }
/// # }
/// # #[derive(Clone)] struct B;
/// # impl ws::Handler for B {
/// #     type Id = b::Request;
/// #     type Response = bool;
/// #     async fn handle(&self, _: Self::Id, _: &mut ws::Incoming<'_>, _: &mut ws::Outgoing<'_>) -> bool { false }
/// # }
/// let handler = A.or(B);
/// ```
///
/// [`define!`]: crate::api::define
/// [includes]: crate::api::define#including-other-lists
///
/// # Examples
///
/// ```
/// use musli_net::ws::{self, Handler};
///
/// /// A library with its own list, scoped with a namespace so it does not
/// /// clash with the application's own names.
/// mod auth {
///     use musli::{Decode, Encode};
///     use musli_net::{api, ws};
///
///     #[derive(Encode, Decode)]
///     pub struct LoginRequest<'de> {
///         pub user: &'de str,
///     }
///
///     #[derive(Encode, Decode)]
///     pub struct LoginResponse {
///         pub ok: bool,
///     }
///
///     api::define! {
///         #![musli(namespace = "auth")]
///
///         pub type Login;
///
///         impl Endpoint for Login {
///             impl<'de> Request for LoginRequest<'de>;
///             type Response<'de> = LoginResponse;
///         }
///     }
///
///     /// The handler the library ships for its list.
///     #[derive(Clone)]
///     pub struct AuthHandler;
///
///     impl ws::Handler for AuthHandler {
///         type Id = Request;
///         type Response = Option<()>;
///
///         async fn handle(
///             &self,
///             id: Self::Id,
///             incoming: &mut ws::Incoming<'_>,
///             outgoing: &mut ws::Outgoing<'_>,
///         ) -> Self::Response {
///             match id {
///                 Request::Login => {
///                     let request = incoming.read::<LoginRequest<'_>>()?;
///                     outgoing.write(LoginResponse { ok: request.user == "admin" });
///                     Some(())
///                 }
///                 Request::Unknown(..) => None,
///             }
///         }
///     }
/// }
///
/// mod api {
///     use musli::{Decode, Encode};
///     use musli_net::api;
///
///     #[derive(Encode, Decode)]
///     pub struct HelloRequest;
///
///     api::define! {
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl Request for HelloRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// #[derive(Clone)]
/// struct AppHandler;
///
/// impl ws::Handler for AppHandler {
///     type Id = api::Request;
///     type Response = Result<bool, String>;
///
///     async fn handle(
///         &self,
///         id: Self::Id,
///         incoming: &mut ws::Incoming<'_>,
///         outgoing: &mut ws::Outgoing<'_>,
///     ) -> Self::Response {
///         match id {
///             api::Request::Hello => {
///                 outgoing.write(());
///                 Ok(true)
///             }
///             // Ids which neither list knows.
///             api::Request::Unknown(..) => Ok(false),
///         }
///     }
/// }
///
/// let handler = AppHandler.or(auth::AuthHandler);
///
/// // This is what the server constructs for every request it receives.
/// use musli_net::api::Id;
///
/// assert_eq!(
///     <ws::Or<AppHandler, auth::AuthHandler> as Handler>::Id::from_id(auth::Login::ID),
///     ws::Either::Second(auth::Request::Login),
/// );
/// ```
///
/// With axum, the combined handler is what the server is constructed with:
///
/// ```no_run
/// # mod app {
/// #     #[derive(musli::Encode, musli::Decode)] pub struct HelloRequest;
/// #     musli_net::api::define! {
/// #         pub type Hello;
/// #         impl Endpoint for Hello { impl Request for HelloRequest; type Response<'de> = (); }
/// #     }
/// # }
/// # mod auth {
/// #     #[derive(musli::Encode, musli::Decode)] pub struct LoginRequest;
/// #     musli_net::api::define! {
/// #         #![musli(namespace = "auth")]
/// #         pub type Login;
/// #         impl Endpoint for Login { impl Request for LoginRequest; type Response<'de> = (); }
/// #     }
/// # }
/// # #[derive(Clone)] struct AppHandler;
/// # impl ws::Handler for AppHandler {
/// #     type Id = app::Request;
/// #     type Response = bool;
/// #     async fn handle(&self, _: Self::Id, _: &mut ws::Incoming<'_>, _: &mut ws::Outgoing<'_>) -> bool { false }
/// # }
/// # #[derive(Clone)] struct AuthHandler;
/// # impl ws::Handler for AuthHandler {
/// #     type Id = auth::Request;
/// #     type Response = bool;
/// #     async fn handle(&self, _: Self::Id, _: &mut ws::Incoming<'_>, _: &mut ws::Outgoing<'_>) -> bool { false }
/// # }
/// # extern crate axum08 as axum;
/// use axum::extract::ws::WebSocket;
/// use musli_net::axum08;
/// use musli_net::ws::{self, Handler};
///
/// async fn run(socket: WebSocket) -> Result<(), ws::Error> {
///     let mut server = axum08::server(socket, AppHandler.or(AuthHandler))
///         .connect()
///         .await?;
///
///     server.run().await
/// }
/// ```
#[derive(Clone)]
pub struct Or<A, B> {
    first: A,
    second: B,
}

impl<A, B> Or<A, B>
where
    A: Handler,
    B: Handler,
{
    /// Combine `first` and `second`, see [`Handler::or`].
    ///
    /// This fails to build if the ids of the two handlers overlap, see [Id
    /// collisions](Or#id-collisions).
    #[inline]
    pub const fn new(first: A, second: B) -> Self {
        const {
            assert!(
                <A::Id as Id>::IDS.is_disjoint(&<B::Id as Id>::IDS),
                "The ids of the handlers combined with `ws::Or` overlap"
            );
        }

        Self { first, second }
    }

    /// Get the first handler.
    #[inline]
    pub const fn first(&self) -> &A {
        &self.first
    }

    /// Get the second handler.
    #[inline]
    pub const fn second(&self) -> &B {
        &self.second
    }
}

impl<A, B> Handler for Or<A, B>
where
    A: Handler,
    B: Handler,
{
    type Id = Either<A::Id, B::Id>;
    type Response = Either<A::Response, B::Response>;

    // NB: Handlers are not `Sync`, so the futures of the inner handlers are
    // constructed up front rather than holding on to `&self` across an await.

    /// Calls the hook of the first handler and then the second, and the first
    /// refusal wins.
    #[inline]
    async fn connect(&mut self, metadata: &Metadata) -> Result<(), Refuse> {
        self.first.connect(metadata).await?;
        self.second.connect(metadata).await
    }

    #[inline]
    fn open_channel<'this>(
        &'this self,
        channel: ChannelId,
    ) -> impl Future<Output = ()> + Send + 'this {
        let first = self.first.open_channel(channel);
        let second = self.second.open_channel(channel);

        async move {
            first.await;
            second.await;
        }
    }

    #[inline]
    fn close_channel<'this>(
        &'this self,
        channel: ChannelId,
    ) -> impl Future<Output = ()> + Send + 'this {
        let first = self.first.close_channel(channel);
        let second = self.second.close_channel(channel);

        async move {
            first.await;
            second.await;
        }
    }

    #[inline]
    fn handle<'this>(
        &'this self,
        id: Self::Id,
        incoming: &'this mut Incoming<'_>,
        outgoing: &'this mut Outgoing<'_>,
    ) -> impl Future<Output = Self::Response> + Send + 'this {
        let future = match id {
            Either::First(id) => Either::First(self.first.handle(id, incoming, outgoing)),
            Either::Second(id) => Either::Second(self.second.handle(id, incoming, outgoing)),
        };

        async move {
            match future {
                Either::First(future) => Either::First(future.await),
                Either::Second(future) => Either::Second(future.await),
            }
        }
    }
}

/// One of two values, used by [`Or`] for its ids, responses and errors.
///
/// As an [`Id`], an id is [`Either::First`] if the first id type knows it,
/// [`Either::Second`] if only the second one does, and an unknown id of the
/// first id type otherwise, see [`Or`].
///
/// As an [`IntoResponse`] and a [`ResponseError`] it is whichever of the two
/// it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Either<A, B> {
    /// The first value.
    First(A),
    /// The second value.
    Second(B),
}

impl<A, B> Id for Either<A, B>
where
    A: Id,
    B: Id,
{
    const IDS: IdSet = IdSet::new(&[], &[&A::IDS, &B::IDS]);

    #[inline]
    fn id(&self) -> MessageId {
        match self {
            Either::First(id) => id.id(),
            Either::Second(id) => id.id(),
        }
    }

    #[inline]
    fn from_id(id: MessageId) -> Self {
        match Self::try_from_id(id) {
            Some(id) => id,
            None => Either::First(A::from_id(id)),
        }
    }

    #[inline]
    fn try_from_id(id: MessageId) -> Option<Self> {
        if let Some(id) = A::try_from_id(id) {
            return Some(Either::First(id));
        }

        Some(Either::Second(B::try_from_id(id)?))
    }
}

impl<A, B> IntoResponse for Either<A, B>
where
    A: IntoResponse,
    B: IntoResponse,
{
    type Error = Either<A::Error, B::Error>;

    #[inline]
    fn into_response(self) -> Result<Response, Self::Error> {
        match self {
            Either::First(response) => response.into_response().map_err(Either::First),
            Either::Second(response) => response.into_response().map_err(Either::Second),
        }
    }
}

impl<A, B> ResponseError for Either<A, B>
where
    A: ResponseError,
    B: ResponseError,
{
    #[inline]
    fn fmt_message(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Either::First(error) => error.fmt_message(f),
            Either::Second(error) => error.fmt_message(f),
        }
    }

    #[inline]
    fn encode_payload(&self, payload: ErrorPayload<'_>) -> Result<(), Error> {
        match self {
            Either::First(error) => error.encode_payload(payload),
            Either::Second(error) => error.encode_payload(payload),
        }
    }
}

/// The instant `after` from `now`, without overflowing on durations such as
/// [`Duration::MAX`].
fn deadline(now: Instant, after: Duration) -> Instant {
    now.checked_add(after)
        .or_else(|| now.checked_add(FAR_FUTURE))
        .unwrap_or(now)
}

struct Pinned<S> {
    socket: S,
    close_sleep: Sleep,
    ping_sleep: Sleep,
}

impl<S> Pinned<S> {
    #[inline]
    fn project(self: Pin<&mut Self>) -> (Pin<&mut Sleep>, Pin<&mut Sleep>, Pin<&mut S>) {
        unsafe {
            let this = self.get_unchecked_mut();
            (
                Pin::new_unchecked(&mut this.close_sleep),
                Pin::new_unchecked(&mut this.ping_sleep),
                Pin::new_unchecked(&mut this.socket),
            )
        }
    }
}

/// The output of a handler task: its result, whether it wrote a response, and
/// the buffer it wrote into.
type HandlerOutput<H> = (Result<<H as Handler>::Response, Error>, bool, Buf);

/// A call to one of the channel hooks of a [`Handler`].
enum Hook {
    /// [`Handler::open_channel`], for the request being answered.
    Open(RequestHeader),
    /// [`Handler::close_channel`].
    Close(ChannelId),
}

/// Trait which governs how channel identifiers are allocated with a [`Server`].
///
/// Every [`Server`] hands the ids it allocates for its client to the
/// [`Handler`], and a broadcast names the channel it is sent in. For an id to
/// say which connection a channel belongs to it has to be unique among every
/// connection the application talks to, so by default every [`Server`] in the
/// process allocates from one shared pool, [`Channels::global()`]. Two
/// connections never hold the same id at the same time.
///
/// To scope ids differently, for example to keep the connections of one
/// service apart from those of another or to give a test its own ids, pass
/// another allocator to [`Connect::with_channel_allocator`]. A
/// [`Channels::new()`] is an independent pool which is shared by every clone of
/// it.
///
/// A [`Server`] only frees the ids it allocated itself: when the client closes
/// one of its channels, and for every channel still open when the [`Server`]
/// is dropped. An id the client names but does not own is ignored, so one
/// client cannot release a channel which belongs to another. How many channels
/// a client may hold at once is limited by [`Connect::max_channels`].
///
/// # Examples
///
/// Giving the connections of one route their own pool of ids:
///
/// ```
/// # extern crate axum08 as axum;
/// use axum::extract::ws::WebSocket;
/// use musli_net::axum08;
/// use musli_net::ws::{self, Channels};
///
/// # mod api {
/// #     use musli::{Decode, Encode};
/// #     use musli_net::api;
/// #     #[derive(Encode, Decode)]
/// #     pub struct HelloRequest;
/// #     #[derive(Encode, Decode)]
/// #     pub struct HelloResponse;
/// #     api::define! {
/// #         pub type Hello;
/// #         impl Endpoint for Hello {
/// #             impl Request for HelloRequest;
/// #             type Response<'de> = HelloResponse;
/// #         }
/// #     }
/// # }
/// # #[derive(Clone)]
/// # struct MyHandler;
/// # impl ws::Handler for MyHandler {
/// #     type Id = api::Request;
/// #     type Response = bool;
/// #     async fn handle(
/// #         &self,
/// #         _: Self::Id,
/// #         _: &mut ws::Incoming<'_>,
/// #         _: &mut ws::Outgoing<'_>,
/// #     ) -> bool {
/// #         false
/// #     }
/// # }
/// async fn connection(socket: WebSocket, channels: Channels) -> Result<(), ws::Error> {
///     let mut server = axum08::server(socket, MyHandler)
///         .with_channel_allocator(channels)
///         .connect()
///         .await?;
///
///     server.run().await
/// }
///
/// // Shared by every connection made with a clone of it, but distinct from
/// // the ids of connections which use the default pool.
/// let channels = Channels::new();
/// # let _ = connection;
/// ```
pub trait ChannelAllocator {
    /// Allocate an id which is not currently allocated, or `None` if every id
    /// is in use.
    ///
    /// Using `0` is equivalent to [`ChannelId::NONE`] so the allocator must
    /// never hand out an identifier with this value, since it is equivalent
    /// to no channel. A [`Server`] which is handed [`ChannelId::NONE`], or an
    /// id it already holds, refuses to open the channel.
    fn next(&self) -> Option<ChannelId>;

    /// Return an id previously handed out by [`ChannelAllocator::next`] so it
    /// can be allocated again.
    ///
    /// A [`Server`] calls this exactly once for every id it allocated, which
    /// can happen while it is being dropped.
    fn free(&self, channel: ChannelId);
}

/// A connection which has not yet completed the [negotiation protocol].
///
/// This is what [`server()`] hands back, and it is the only way to obtain a
/// [`Server`]. Configuration lives here rather than on [`Server`], since every
/// setting has to be in place before the first byte goes over the wire.
///
/// Crucially this type cannot send messages. A [`Server`] — which can — only
/// exists once [`Connect::connect`] has resolved, which is precisely the point
/// at which the [`Format`] for the connection has been settled. Attempting to
/// broadcast before that is a compile error rather than a message the client
/// cannot read.
///
/// [`server()`]: crate::axum08::server
/// [negotiation protocol]: crate::protocol#negotiating-the-format
///
/// # Examples
///
/// ```
/// # extern crate axum08 as axum;
/// # use axum::extract::ws::WebSocket;
/// use musli_net::Format;
/// use musli_net::{axum08, ws};
///
/// mod api {
///     use musli::{Decode, Encode};
///     use musli_net::api;
///
///     #[derive(Encode, Decode)]
///     pub struct HelloRequest<'de> {
///         pub message: &'de str,
///     }
///
///     #[derive(Encode, Decode)]
///     pub struct HelloResponse<'de> {
///         pub message: &'de str,
///     }
///
///     api::define! {
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl<'de> Request for HelloRequest<'de>;
///             type Response<'de> = HelloResponse<'de>;
///         }
///     }
/// }
///
/// #[derive(Clone)]
/// struct MyHandler;
///
/// impl ws::Handler for MyHandler {
///     type Id = api::Request;
///     type Response = bool;
///
///     async fn handle(
///         &self,
///         id: Self::Id,
///         incoming: &mut ws::Incoming<'_>,
///         outgoing: &mut ws::Outgoing<'_>,
///     ) -> bool {
///         false
///     }
/// }
///
/// # async fn example(socket: WebSocket) -> Result<(), ws::Error> {
/// let mut server = axum08::server(socket, MyHandler)
///     .with_formats(&[Format::Wire, Format::Json])
///     .connect()
///     .await?;
///
/// // Only reachable once the client has negotiated a format.
/// server.run().await?;
/// # Ok(())
/// # }
/// ```
///
/// Skipping the connection step does not compile, since a [`Connect`] has
/// nothing to broadcast with:
///
/// ```compile_fail
/// # extern crate axum08 as axum;
/// # use axum::extract::ws::WebSocket;
/// use musli_net::{axum08, ws};
///
/// mod api {
///     use musli::{Decode, Encode};
///     use musli_net::api;
///
///     #[derive(Encode, Decode)]
///     pub struct HelloRequest<'de> {
///         pub message: &'de str,
///     }
///
///     #[derive(Encode, Decode)]
///     pub struct HelloResponse<'de> {
///         pub message: &'de str,
///     }
///
///     #[derive(Encode, Decode)]
///     pub struct TickEvent {
///         pub tick: u32,
///     }
///
///     api::define! {
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl<'de> Request for HelloRequest<'de>;
///             type Response<'de> = HelloResponse<'de>;
///         }
///
///         pub type Tick;
///
///         impl Broadcast for Tick {
///             impl Event for TickEvent;
///         }
///     }
/// }
///
/// #[derive(Clone)]
/// struct MyHandler;
///
/// impl ws::Handler for MyHandler {
///     type Id = api::Request;
///     type Response = bool;
///
///     async fn handle(
///         &self,
///         id: Self::Id,
///         incoming: &mut ws::Incoming<'_>,
///         outgoing: &mut ws::Outgoing<'_>,
///     ) -> bool {
///         false
///     }
/// }
///
/// # async fn example(socket: WebSocket) -> Result<(), ws::Error> {
/// let mut server = axum08::server(socket, MyHandler);
/// // `Connect` has no `broadcast`, only the `Server` that `connect()` hands
/// // back does.
/// server.broadcast(api::TickEvent { tick: 1 })?;
/// # Ok(())
/// # }
/// ```
pub struct Connect<S, H, C = Channels>
where
    S: ServerImpl,
    H: Handler,
{
    handler: H,
    socket: S::Socket,
    channels: C,
    seed: u64,
    max_capacity: usize,
    max_in_flight: usize,
    max_outbound: usize,
    max_channels: usize,
    ping_interval: Duration,
    close_timeout: Duration,
    /// Formats this server is willing to negotiate, or `None` to accept every
    /// format it was built with support for.
    formats: Option<&'static [Format]>,
    /// The application version this server states, or zero for none.
    app: u32,
}

impl<S, H> Connect<S, H, Channels>
where
    S: ServerImpl,
    H: Handler,
{
    /// Construct a new pending connection with the specified handler.
    #[inline]
    pub(crate) fn new(socket: S::Socket, handler: H) -> Self {
        Self {
            handler,
            socket,
            channels: Channels::global(),
            seed: DEFAULT_SEED,
            max_capacity: MAX_CAPACITY,
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            max_outbound: DEFAULT_MAX_OUTBOUND,
            max_channels: DEFAULT_MAX_CHANNELS,
            ping_interval: PING_TIMEOUT,
            close_timeout: CLOSE_TIMEOUT,
            formats: None,
            app: 0,
        }
    }
}

impl<S, H, C> Connect<S, H, C>
where
    S: ServerImpl,
    H: Handler,
{
    /// Associate the specified seed with the connection.
    ///
    /// This affects the random number generation used for ping messages.
    ///
    /// By default the seed is a constant value.
    #[inline]
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Allocate the channel ids of this connection from `channels`.
    ///
    /// By default ids come from [`Channels::global()`], which makes them
    /// unique across every connection in the process. Use this to scope them
    /// differently, see [`ChannelAllocator`].
    #[inline]
    pub fn with_channel_allocator<U>(self, channels: U) -> Connect<S, H, U>
    where
        U: ChannelAllocator,
    {
        Connect {
            handler: self.handler,
            socket: self.socket,
            channels,
            seed: self.seed,
            max_capacity: self.max_capacity,
            max_in_flight: self.max_in_flight,
            max_outbound: self.max_outbound,
            max_channels: self.max_channels,
            ping_interval: self.ping_interval,
            close_timeout: self.close_timeout,
            formats: self.formats,
            app: self.app,
        }
    }

    /// Get a reference to the handler.
    #[inline]
    pub fn handler(&self) -> &H {
        &self.handler
    }

    /// Restrict the set of [`Format`]s this server is willing to negotiate.
    ///
    /// By default every format the crate was built with support for is
    /// accepted. A client which asks for a format outside of this set is
    /// rejected during the [negotiation protocol] and the connection settles on
    /// [`Format::DEFAULT`] instead.
    ///
    /// Note that this cannot widen the set, a format which was not compiled in
    /// is never accepted.
    ///
    /// [negotiation protocol]: crate::protocol#negotiating-the-format
    #[inline]
    pub fn with_formats(mut self, formats: &'static [Format]) -> Self {
        self.formats = Some(formats);
        self
    }

    /// Test if this server is willing to negotiate `format`.
    #[inline]
    pub fn accepts(&self, format: Format) -> bool {
        accepts(self.formats, format)
    }

    /// State the version of the application's API this server speaks.
    ///
    /// This is a version of *your* protocol, the requests and broadcasts
    /// defined with [`api::define!`], as opposed to [`VERSION`] which is the
    /// version of the envelope this crate puts around them. Bump it whenever
    /// the API changes in a way an older client cannot cope with.
    ///
    /// The server states it in [`protocol::SERVER_HELLO`], and a client which
    /// was given one too through its own `ServiceBuilder::app_version` compares
    /// the two before it negotiates. If they differ the client reports the
    /// connection as incompatible instead of opening it, which is what lets a
    /// page served by an older build learn that it has to reload. A client
    /// which states a different version is also refused here: it gets a close
    /// frame and [`Connect::connect`] fails with an error for which
    /// [`Error::is_incompatible`] holds. It holds for a client speaking
    /// another version of the protocol too, whether or not an application
    /// version is stated.
    ///
    /// Zero, which is the default, states no version. The check only applies
    /// when both peers state one, so a server or a client which does not opt
    /// in behaves exactly as if this did not exist. See [application
    /// versions].
    ///
    /// [`api::define!`]: crate::api::define
    /// [application versions]: crate::protocol#application-versions
    ///
    /// # Examples
    ///
    /// ```
    /// # extern crate axum08 as axum;
    /// use axum::extract::ws::WebSocket;
    /// use musli_net::axum08;
    /// use musli_net::ws;
    ///
    /// # mod api {
    /// #     use musli::{Decode, Encode};
    /// #     use musli_net::api;
    /// #     #[derive(Encode, Decode)]
    /// #     pub struct HelloRequest;
    /// #     #[derive(Encode, Decode)]
    /// #     pub struct HelloResponse;
    /// #     api::define! {
    /// #         pub type Hello;
    /// #         impl Endpoint for Hello {
    /// #             impl Request for HelloRequest;
    /// #             type Response<'de> = HelloResponse;
    /// #         }
    /// #     }
    /// # }
    /// # #[derive(Clone)]
    /// # struct MyHandler;
    /// # impl ws::Handler for MyHandler {
    /// #     type Id = api::Request;
    /// #     type Response = bool;
    /// #     async fn handle(
    /// #         &self,
    /// #         _: Self::Id,
    /// #         _: &mut ws::Incoming<'_>,
    /// #         _: &mut ws::Outgoing<'_>,
    /// #     ) -> bool {
    /// #         false
    /// #     }
    /// # }
    /// /// Bumped whenever the API changes in a way old pages cannot cope with.
    /// const APP_VERSION: u32 = 7;
    ///
    /// async fn connection(socket: WebSocket) -> Result<(), ws::Error> {
    ///     let server = axum08::server(socket, MyHandler).app_version(APP_VERSION);
    ///
    ///     let mut server = match server.connect().await {
    ///         Ok(server) => server,
    ///         // A page from another build, which has to reload.
    ///         Err(error) if error.is_incompatible() => return Ok(()),
    ///         Err(error) => return Err(error),
    ///     };
    ///
    ///     server.run().await
    /// }
    /// # let _ = connection;
    /// ```
    #[inline]
    pub fn app_version(mut self, version: u32) -> Self {
        self.app = version;
        self
    }

    /// Modify the max allocated capacity of the buffers used for outgoing
    /// messages.
    ///
    /// This is not a hard limit. A message larger than this is still written,
    /// but once it has been flushed the allocation is released back down to the
    /// specified value rather than being kept for the lifetime of the
    /// connection.
    ///
    /// By default, the capacity is 1 MiB.
    #[inline]
    pub fn max_capacity(mut self, max_capacity: usize) -> Self {
        self.max_capacity = max_capacity;
        self
    }

    /// Modify the max allocated capacity of the outgoing buffers.
    ///
    /// This is an alias for [`Connect::max_capacity`].
    #[inline]
    pub fn with_max_capacity(self, max_capacity: usize) -> Self {
        self.max_capacity(max_capacity)
    }

    /// Limit the number of requests which are handled concurrently.
    ///
    /// Once this many handlers are running, the server stops reading from the
    /// socket until one of them has completed. The peer is slowed down rather
    /// than disconnected, and nothing it sent is lost.
    ///
    /// A handler which waits for another request on the same connection to
    /// arrive needs this to be large enough for that request to be read.
    ///
    /// By default, the limit is 128.
    ///
    /// # Panics
    ///
    /// Panics if `max_in_flight` is zero, since no request could then ever be
    /// handled.
    #[inline]
    pub fn max_in_flight(mut self, max_in_flight: usize) -> Self {
        assert!(max_in_flight > 0, "max_in_flight must be non-zero");
        self.max_in_flight = max_in_flight;
        self
    }

    /// Limit the number of bytes queued for the peer before the server stops
    /// reading from it.
    ///
    /// A peer which keeps sending requests but never reads the responses would
    /// otherwise make the server buffer an unbounded amount of data. Once this
    /// many bytes of responses, errors and broadcasts are waiting to be
    /// written, the server stops reading from the socket until the peer has
    /// caught up. The peer is slowed down rather than disconnected.
    ///
    /// This is not a hard limit on memory use. Requests already being handled
    /// still queue their responses, and [`Server::broadcast`] is never refused.
    ///
    /// By default, the limit is 8 MiB.
    #[inline]
    pub fn max_outbound(mut self, max_outbound: usize) -> Self {
        self.max_outbound = max_outbound;
        self
    }

    /// Limit the number of channels the client may hold open at once.
    ///
    /// Channel ids come from a pool shared with other connections, see
    /// [`ChannelAllocator`], so without a limit a single client could take
    /// every id there is. A request to open a channel beyond the limit is
    /// answered with an error and the connection stays up. Zero refuses every
    /// channel.
    ///
    /// By default, the limit is 1024.
    #[inline]
    pub fn max_channels(mut self, max_channels: usize) -> Self {
        self.max_channels = max_channels;
        self
    }

    /// Modify how often the peer is pinged.
    ///
    /// This should be well below [`Connect::close_timeout`], since only the
    /// answer to a ping keeps the connection open. Intervals below one
    /// millisecond are raised to it.
    ///
    /// By default, the interval is 10 seconds.
    #[inline]
    pub fn ping_interval(mut self, ping_interval: Duration) -> Self {
        self.ping_interval = ping_interval.max(MIN_PING_INTERVAL);
        self
    }

    /// Modify how long the connection stays open without the peer answering a
    /// ping, and how long the client may take to negotiate.
    ///
    /// This is not counted while the server has stopped reading, see
    /// [`Connect::max_in_flight`] and [`Connect::max_outbound`], since it does
    /// not see the answers either. The connection is then only closed if the
    /// peer does not take what is being written to it for this long, or up to
    /// twice as long.
    ///
    /// Once the connection is closing, this also bounds how long the server
    /// waits to send what it has left and for channel hooks to complete. The
    /// server does not wait for requests which are being handled, see
    /// [`Handler::handle`].
    ///
    /// By default, the timeout is 30 seconds.
    #[inline]
    pub fn close_timeout(mut self, close_timeout: Duration) -> Self {
        self.close_timeout = close_timeout;
        self
    }
}

impl<S, H, C> Connect<S, H, C>
where
    S: ServerImpl,
    Error: From<S::Error>,
    H: Handler,
    C: ChannelAllocator,
{
    /// Perform the [negotiation protocol] and hand back the [`Server`] it
    /// produced.
    ///
    /// This sends [`protocol::SERVER_HELLO`] and then drives the socket —
    /// including keepalive pings — until the client has answered with a
    /// [`protocol::NEGOTIATE`] request and the reply to it has been flushed.
    ///
    /// Until that has happened the connection has no [`Server`], so there is no
    /// way to write a message which the client might not be able to decode.
    ///
    /// # Errors
    ///
    /// Errors if the connection goes away before the format has been
    /// negotiated, if that takes longer than [`Connect::close_timeout`], or if
    /// the client sends anything other than a negotiation as its first message.
    /// All of them tear the connection down, since a peer which does not
    /// negotiate cannot be talked to safely.
    ///
    /// Errors with [`Error::is_refused`] if [`Handler::connect`] refused the
    /// connection, once the close frame saying so has been flushed.
    ///
    /// [negotiation protocol]: crate::protocol#negotiating-the-format
    pub async fn connect(self) -> Result<Server<S, H, C>, Error> {
        let now = Instant::now();

        let mut server = Server {
            handler: self.handler,
            pinned: Box::pin(Pinned {
                socket: self.socket,
                close_sleep: tokio::time::sleep_until(deadline(now, self.close_timeout)),
                ping_sleep: tokio::time::sleep_until(deadline(now, self.ping_interval)),
            }),
            channels: OwnedChannels::new(self.channels, self.max_channels),
            closing: false,
            close: None,
            pool: BufPool::new(self.max_capacity),
            outbound: VecDeque::new(),
            outbound_bytes: 0,
            max_in_flight: self.max_in_flight,
            max_outbound: self.max_outbound,
            ping_interval: self.ping_interval,
            close_timeout: self.close_timeout,
            error: String::new(),
            error_payload: Vec::new(),
            error_typed: false,
            last_ping: SmallRng::seed_from_u64(self.seed).random(),
            unanswered: 0,
            held: false,
            stalled: false,
            out: VecDeque::new(),
            socket_send: false,
            socket_flush: false,
            pong_pending: false,
            set: JoinSet::new(),
            requests: HashMap::new(),
            hooks: VecDeque::new(),
            hook: None,
            hook_set: JoinSet::new(),
            connected: true,
            format: Format::DEFAULT,
            mode: Mode::DEFAULT,
            failure: None,
            formats: self.formats,
            app: self.app,
        };

        server.hello()?;
        server.negotiate().await?;
        Ok(server)
    }
}

/// The error for a peer which went away during negotiation.
///
/// A failure which was already held explains why better than the peer going
/// away does, since it is usually the reason it went away.
#[inline]
fn gone(failure: Option<Error>) -> Error {
    failure.unwrap_or_else(|| Error::new(ErrorKind::NotNegotiated))
}

/// Test if `formats` is willing to negotiate `format`.
#[inline]
fn accepts(formats: Option<&'static [Format]>, format: Format) -> bool {
    format::is_supported(format) && formats.is_none_or(|f| f.contains(&format))
}

/// The server side handle of the websocket protocol.
///
/// This can only be constructed by completing the [negotiation protocol]
/// through [`Connect::connect`], so its mere existence means that the
/// [`Format`] used for everything the server originates has been agreed with
/// the client.
///
/// See [`server()`] for how to use with `axum`.
///
/// [`server()`]: crate::axum08::server
/// [negotiation protocol]: crate::protocol#negotiating-the-format
pub struct Server<S, H, C = Channels>
where
    S: ServerImpl,
    H: Handler,
    C: ChannelAllocator,
{
    handler: H,
    pinned: Pin<Box<Pinned<S::Socket>>>,
    /// The channels the client holds, which are freed when the server is
    /// dropped.
    channels: OwnedChannels<C>,
    /// Whether the connection is winding down.
    ///
    /// Nothing is read any more once it is. A stream which has ended reports
    /// `Ready(None)` on every poll and registers no waker, so it would mask
    /// every arm of [`Select`] behind it.
    closing: bool,
    /// The close frame to send once everything ahead of it has been sent.
    close: Option<S::Message>,
    pool: BufPool,
    outbound: VecDeque<Buf>,
    /// The number of bytes in `outbound` which are yet to be written.
    outbound_bytes: usize,
    /// Reading stops while this many handlers are running.
    max_in_flight: usize,
    /// Reading stops while this many bytes are queued in `outbound`.
    max_outbound: usize,
    ping_interval: Duration,
    close_timeout: Duration,
    /// The message of the error response being sent.
    error: String,
    /// The typed payload of the error response being sent, which is only
    /// valid if `error_typed` is set.
    error_payload: Vec<u8>,
    /// Whether the error response being sent carries `error_payload`.
    error_typed: bool,
    /// The payload of the last ping sent. Each ping carries the one after the
    /// previous, starting from a random one.
    last_ping: u32,
    /// How many pings up until `last_ping` are yet to be answered.
    unanswered: u32,
    /// Whether the close deadline is held because the server stopped reading,
    /// and with it stopped seeing the pongs which push the deadline back.
    held: bool,
    /// Whether the deadline has already elapsed once while `held`, without
    /// anything having been written since.
    stalled: bool,
    out: VecDeque<S::Message>,
    socket_send: bool,
    socket_flush: bool,
    /// Whether the peer has sent a ping whose pong is yet to be flushed.
    ///
    /// The socket answers pings by itself, but into a buffer which has no
    /// limit. Nothing more is read or sent until that buffer has been flushed,
    /// or a peer which sends pings and never reads would grow it for as long as
    /// the connection lasts.
    pong_pending: bool,
    set: JoinSet<HandlerOutput<H>>,
    /// The header of the request each task in `set` handles, kept here so that
    /// a request can be answered even if its handler panics.
    requests: HashMap<task::Id, RequestHeader>,
    /// Channel hooks which are yet to run. They run one at a time and in
    /// order, so that a handler never sees them overlap.
    hooks: VecDeque<Hook>,
    /// The hook which is running, and the channel it runs for.
    hook: Option<(ChannelId, Hook)>,
    /// The task of `hook`.
    hook_set: JoinSet<()>,
    /// Whether messages can still be sent, which they cannot once either side
    /// has sent a close frame.
    connected: bool,
    /// The format used for messages the server originates on this connection,
    /// as agreed by the [negotiation protocol].
    ///
    /// [negotiation protocol]: crate::protocol#negotiating-the-format
    format: Format,
    /// The mode every frame on this connection is spelled in, as decided by the
    /// frame the client negotiated with.
    ///
    /// [negotiation protocol]: crate::protocol#negotiating-the-format
    mode: Mode,
    /// An error which tore the connection down, held until the close frame
    /// explaining it has been flushed.
    failure: Option<Error>,
    /// Formats this server is willing to negotiate, or `None` to accept every
    /// format it was built with support for.
    formats: Option<&'static [Format]>,
    /// The application version this server states, or zero for none.
    app: u32,
}

impl<S, H, C> Server<S, H, C>
where
    S: ServerImpl,
    H: Handler,
    C: ChannelAllocator,
{
    /// Get a reference to the handler.
    #[inline]
    pub fn handler(&self) -> &H {
        &self.handler
    }

    /// The [`Format`] used for messages this server originates, such as
    /// broadcasts.
    ///
    /// This is fixed for the lifetime of the connection and was agreed with the
    /// client by [`Connect::connect`], which is why it is never in doubt here.
    #[inline]
    pub fn format(&self) -> Format {
        self.format
    }

    /// The [`Mode`] every frame on this connection is spelled in.
    ///
    /// This is decided by the frame the client negotiated with and is fixed for
    /// the lifetime of the connection, see the [wire format].
    ///
    /// [wire format]: crate::protocol#wire-format
    #[inline]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Test if this server is willing to negotiate `format`.
    #[inline]
    pub fn accepts(&self, format: Format) -> bool {
        accepts(self.formats, format)
    }
}

impl<S, H, C> Server<S, H, C>
where
    S: ServerImpl,
    Error: From<S::Error>,
    H: Handler,
    C: ChannelAllocator,
{
    /// Drive the socket until the client has negotiated a [`Format`].
    ///
    /// This is the connection step every peer is forced through, see
    /// [`Connect::connect`]. It deliberately understands nothing but
    /// [`protocol::NEGOTIATE`] and the keepalive machinery, so no handler
    /// other than [`Handler::connect`] is ever invoked and nothing the user
    /// could write is in flight yet.
    ///
    /// It returns once the format is settled *and* the reply confirming it has
    /// been flushed, so the very next thing on the wire can safely use it.
    async fn negotiate(&mut self) -> Result<(), Error> {
        let mut negotiated = false;
        // NB: Held rather than returned immediately so that the close frame
        // explaining the violation makes it onto the wire first.
        let mut failure = None::<Error>;

        loop {
            if (negotiated || failure.is_some()) && !self.has_output() {
                break;
            }

            if let Err(error) = self.handle_send() {
                return Err(failure.unwrap_or(error));
            }

            let result = {
                let inner = Select::<S::Socket, H> {
                    pinned: self.pinned.as_mut(),
                    // NB: Only one negotiation is ever read, so the hook runs
                    // exactly once and anything the client sent after it is
                    // left for `run`.
                    wants_socket_recv: !self.pong_pending && !negotiated && failure.is_none(),
                    wants_socket_send: self.connected && !self.socket_send,
                    wants_socket_flush: self.socket_flush,
                    set: &mut self.set,
                    hook_set: &mut self.hook_set,
                };

                inner.await
            };

            match result {
                Output::Close => {
                    if negotiated || failure.is_some() {
                        return Err(gone(failure));
                    }

                    self.close(CLOSE_NORMAL, "connection timed out");
                    failure = Some(Error::new(ErrorKind::NotNegotiated));
                }
                Output::Ping => {
                    self.handle_ping()?;
                }
                Output::Recv(message) => {
                    let Some(message) = message else {
                        return Err(gone(failure));
                    };

                    let message = match message {
                        Ok(message) => message,
                        Err(error) => return Err(failure.unwrap_or_else(|| Error::from(error))),
                    };

                    // NB: The frame type is the mode, so the negotiation is what
                    // tells the server which envelope the rest of the
                    // connection is spelled in.
                    let negotiation = match message {
                        Message::Text(bytes) => Some((Mode::Text, bytes)),
                        Message::Binary(bytes) => Some((Mode::Binary, bytes)),
                        Message::Ping => {
                            self.flush_pong();
                            None
                        }
                        // NB: Does not push the close deadline back, which is
                        // what limits how long negotiating may take.
                        Message::Pong(..) => None,
                        Message::Close => {
                            return Err(gone(failure));
                        }
                    };

                    if let Some((mode, bytes)) = negotiation {
                        match self.handle_negotiate(mode, bytes).await {
                            Ok(()) => negotiated = true,
                            Err(error) => failure = Some(error),
                        }

                        // NB: What is left is to send the answer, no matter
                        // how much of the timeout is left.
                        self.reset_deadline();
                    }
                }
                Output::Send(result) => {
                    if let Err(error) = result {
                        return Err(failure.unwrap_or_else(|| Error::from(error)));
                    }

                    self.socket_send = true;
                }
                Output::Flushed(result) => {
                    if let Err(error) = result {
                        return Err(failure.unwrap_or_else(|| Error::from(error)));
                    }

                    self.socket_flush = false;
                    self.pong_pending = false;
                }
                Output::Handle(..) | Output::Hook(..) => {
                    // NB: No handler can have been spawned yet, since requests
                    // are only dispatched after negotiation.
                }
            }
        }

        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Process the single message which is legal before a format has been
    /// negotiated.
    ///
    /// Anything else closes the connection, since a peer which skips
    /// negotiation cannot be sent broadcasts safely.
    ///
    /// The metadata is handed to [`Handler::connect`] once the versions have
    /// been checked and before any reply is queued.
    async fn handle_negotiate(&mut self, mode: Mode, bytes: Bytes) -> Result<(), Error> {
        let mut at = 0;

        let header: RequestHeader = match format::decode_request_header(mode, &bytes, &mut at) {
            Ok(header) => header,
            // NB: The version is what says which headers may appear, so a peer
            // which does not agree on it is refused before anything else about
            // the message is looked at.
            Err(error) if error.unsupported_version().is_some() => {
                self.close(CLOSE_PROTOCOL_ERROR, "Unsupported protocol version");
                return Err(Error::new(ErrorKind::UnsupportedVersion { error }));
            }
            Err(error) if error.is_unknown_header() => {
                self.close(CLOSE_PROTOCOL_ERROR, "Unknown header");
                return Err(Error::new(ErrorKind::UnknownHeader { error }));
            }
            Err(error) => {
                self.close(CLOSE_PROTOCOL_ERROR, "Invalid request header");
                return Err(Error::new(ErrorKind::NegotiateHeader { error }));
            }
        };

        if header.id != Some(protocol::NEGOTIATE) {
            self.close(
                CLOSE_PROTOCOL_ERROR,
                "Expected a negotiation as the first message",
            );

            return Err(Error::new(ErrorKind::ExpectedNegotiate { id: header.id }));
        }

        // NB: Only refused when both sides state a version, so that a peer
        // which has not opted in behaves as it always has. A client which
        // states a different one was built against another API, and nothing it
        // sends can be trusted to mean what this server thinks it does.
        if self.app != 0 && header.app != 0 && header.app != self.app {
            tracing::debug!(
                server = self.app,
                client = header.app,
                "Incompatible client"
            );

            self.close(CLOSE_POLICY_VIOLATION, "Incompatible application version");

            return Err(Error::new(ErrorKind::Incompatible {
                server: self.app,
                client: header.app,
            }));
        }

        // NB: The rest of the frame is the negotiation metadata block, carrying
        // an optional `$content-type` MIME type and any application metadata.
        let (requested_mime, metadata) = match bytes
            .get(at..)
            .map(|rest| format::decode_negotiate_metadata(mode, rest))
        {
            Some(Ok(decoded)) => decoded,
            Some(Err(error)) => {
                self.close(CLOSE_PROTOCOL_ERROR, "Invalid metadata");
                return Err(Error::new(ErrorKind::InvalidMetadata { error }));
            }
            None => {
                self.close(CLOSE_PROTOCOL_ERROR, "Invalid request header");
                return Err(Error::new(ErrorKind::OutOfBounds {
                    offset: at,
                    len: bytes.len(),
                }));
            }
        };

        if let Err(refuse) = self.handler.connect(&metadata).await {
            tracing::debug!(
                code = refuse.code,
                reason = refuse.reason,
                "Refused connection"
            );
            self.close(refuse.code, &refuse.reason);

            return Err(Error::new(ErrorKind::Refused {
                code: refuse.code,
                reason: refuse.reason,
            }));
        }

        // NB: The connection stays up on a rejected format and settles on the
        // default instead, which is what the client falls back to. The error
        // tells it which formats it could have asked for.
        let format = match requested_mime {
            None => Format::DEFAULT,
            Some(ref mime) => match Format::from_mime_type(mime) {
                Some(format) => format,
                None => {
                    self.format_error_message(format_args!(
                        "Unknown format `{mime}`, supported: {}",
                        SupportedFormats(self.formats)
                    ))?;

                    self.format = Format::DEFAULT;
                    return self.send_error(&header);
                }
            },
        };

        if !self.accepts(format) {
            self.format_error_message(format_args!(
                "Unsupported format `{format}`, supported: {}",
                SupportedFormats(self.formats)
            ))?;

            tracing::debug!(?format, "Rejected format");
            self.format = Format::DEFAULT;
            return self.send_error(&header);
        }

        // NB: A text frame has to be valid UTF-8 in its entirety, so a format
        // which is not human readable cannot be carried in one. The connection
        // settles on the defaults for both, and the reply which says so goes
        // out in the default mode, which is what tells the client.
        if !format::mode_accepts(mode, format) {
            self.format_error_message(format_args!(
                "Mode `{mode}` cannot carry the `{format}` format"
            ))?;

            tracing::debug!(?mode, ?format, "Rejected mode");
            self.format = Format::DEFAULT;
            return self.send_error(&header);
        }

        tracing::debug!(?mode, ?format, "Negotiated format");
        self.format = format;
        self.mode = mode;
        // NB: Echoing `$content-type` in the reply confirms the settled MIME
        // type.
        self.send_negotiated(&header, format)
    }

    /// Answer `$negotiate` confirming the settled MIME type.
    fn send_negotiated(&mut self, header: &RequestHeader, format: Format) -> Result<(), Error> {
        let mode = self.mode;

        let buf = self.pool.with(|buf| {
            let mut writer = buf.writer();

            let result = writer.envelope(
                mode,
                &ResponseHeader {
                    version: VERSION,
                    serial: header.serial,
                    broadcast: None,
                    error: 0,
                    channel: header.channel,
                    app: 0,
                },
            );

            result.map_err(Error::encode_connect_header)?;
            format::encode_negotiate_metadata(
                mode,
                Some(format.mime_type()),
                None,
                writer.data_mut(),
            )
            .map_err(Error::encode_connect_header)?;
            writer.flush();
            Ok::<_, Error>(())
        })?;

        self.push_outbound(buf);
        Ok(())
    }

    /// Answer a request with a response which has no body.
    fn send_empty(&mut self, header: &RequestHeader, channel: ChannelId) -> Result<(), Error> {
        let mode = self.mode;

        let buf = self.pool.with(|buf| {
            let mut writer = buf.writer();

            let result = writer.envelope(
                mode,
                &ResponseHeader {
                    version: VERSION,
                    serial: header.serial,
                    broadcast: None,
                    error: 0,
                    channel,
                    app: 0,
                },
            );

            result.map_err(Error::encode_connect_header)?;
            writer.flush();
            Ok::<_, Error>(())
        })?;

        self.push_outbound(buf);
        Ok(())
    }

    /// Run the server.
    ///
    /// This must be called to handle buffered outgoing and incoming messages.
    ///
    /// Before this returns it waits for the channel hooks which are pending to
    /// complete, for at most [`Connect::close_timeout`]. It does not wait for
    /// requests which are being handled. These are cancelled when the server is
    /// dropped, see [`Handler::handle`].
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. If it is used in a `tokio::select!` and some
    /// other branch completes first, nothing is lost and calling it again
    /// picks up where it left off. Requests which are being handled and channel
    /// hooks which are pending keep running in the meantime, for as long as the
    /// server is not dropped.
    pub async fn run(&mut self) -> Result<(), Error> {
        // NB: `socket_flush` is part of this because `start_send` only hands a
        // message to the sink. Breaking as soon as the queues are empty leaves
        // the close frame in the sink's buffer, never on the wire. Waiting is
        // bounded by the deadline `begin_closing` arms.
        while !self.closing || self.has_output() || self.has_hooks() {
            match self.drive().await {
                Ok(ControlFlow::Continue(())) => {}
                Ok(ControlFlow::Break(())) => break,
                Err(error) => self.fail(error),
            }
        }

        // NB: Reported only now, so that the close frame explaining it made it
        // onto the wire first.
        match self.failure.take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Wait for the next thing to happen on the connection and act on it.
    ///
    /// NB: This must only ever wait for [`Select`], which hands out nothing
    /// unless it completes. Anything else which has to be waited for is kept in
    /// the server, since [`Server::run`] is cancelled all the time.
    async fn drive(&mut self) -> Result<ControlFlow<()>, Error> {
        self.start_hooks()?;
        self.handle_send()?;

        // NB: Not reading is what pushes back on a peer which sends faster
        // than it is answered, or which never reads what it is sent. The
        // handlers and the write side are still driven, so the connection
        // keeps making progress towards reading again.
        let hold = self.pong_pending || self.is_saturated();
        self.hold_deadline(hold);
        // NB: Nothing the peer sends is acted on once the connection is closing.
        let wants_socket_recv = !self.closing && !hold;

        let result = {
            let inner = Select::<S::Socket, H> {
                pinned: self.pinned.as_mut(),
                wants_socket_recv,
                wants_socket_send: self.connected && !self.socket_send,
                wants_socket_flush: self.socket_flush,
                set: &mut self.set,
                hook_set: &mut self.hook_set,
            };

            inner.await
        };

        match result {
            Output::Close => {
                // The deadline re-armed by `begin_closing` elapsed, so the
                // peer never picked up the close frame which was queued for
                // it. Drop the connection rather than queue another one.
                if self.closing {
                    if self.has_hooks() {
                        tracing::warn!("Gave up on waiting for channel hooks to complete");
                    }

                    return Ok(ControlFlow::Break(()));
                }

                if self.extend_deadline() {
                    return Ok(ControlFlow::Continue(()));
                }

                self.close(CLOSE_NORMAL, "connection timed out");
            }
            Output::Ping => {
                self.handle_ping()?;
            }
            Output::Recv(message) => {
                let Some(message) = message else {
                    self.disconnect();
                    return Ok(ControlFlow::Continue(()));
                };

                match message? {
                    // NB: The mode is fixed by the negotiation, so a frame
                    // of the other type carries an envelope this connection
                    // has no way to read.
                    Message::Text(bytes) => {
                        if self.mode.is_text() {
                            self.handle_message(bytes)?;
                        } else {
                            self.close(CLOSE_PROTOCOL_ERROR, "Unexpected text message");
                        }
                    }
                    Message::Binary(bytes) => {
                        if self.mode.is_text() {
                            self.close(CLOSE_PROTOCOL_ERROR, "Unexpected binary message");
                        } else {
                            self.handle_message(bytes)?;
                        }
                    }
                    Message::Ping => {
                        self.flush_pong();
                    }
                    Message::Pong(data) => {
                        self.handle_pong(data)?;
                    }
                    Message::Close => {
                        // NB: Nothing can be sent to a peer which has closed
                        // the connection, except for the answer to the close.
                        // The socket has queued that by itself.
                        self.disconnect();
                        self.socket_flush = true;
                    }
                }
            }
            Output::Send(result) => {
                if let Err(err) = result {
                    return Err(Error::from(err));
                };

                self.socket_send = true;
                self.stalled = false;
            }
            Output::Flushed(result) => {
                if let Err(err) = result {
                    if self.connected {
                        return Err(Error::from(err));
                    }

                    // NB: All that was left is a close frame, and the peer did
                    // not wait for it.
                    tracing::debug!(?err, "Failed to flush close frame");
                };

                self.socket_flush = false;
                self.pong_pending = false;
                self.stalled = false;
            }
            Output::Hook(result) => {
                self.finish_hook(result)?;
            }
            Output::Handle(id, output) => {
                let Some(header) = self.requests.remove(&id) else {
                    return Ok(ControlFlow::Continue(()));
                };

                let req_id = header.id.as_ref().map_or("", MessageId::as_str);

                let err = 'err: {
                    let (result, written, buf) = match output {
                        Ok(output) => output,
                        Err(error) => {
                            tracing::error!(id = req_id, %error, "Request handler failed");
                            self.format_error_message(format_args!(
                                "Handler for request `{req_id}` failed",
                            ))?;
                            break 'err true;
                        }
                    };

                    let res = match result {
                        Ok(res) => res,
                        Err(error) => {
                            self.format_error(error)?;
                            break 'err true;
                        }
                    };

                    let res = match res.into_response() {
                        Ok(res) => res,
                        Err(error) => {
                            self.format_response_error(&error)?;
                            break 'err true;
                        }
                    };

                    if !res.handled {
                        self.format_error_message(format_args!(
                            "No support for request `{req_id}`",
                        ))?;
                        break 'err true;
                    }

                    // NB: A handled request must be answered, otherwise
                    // the client waits for a response forever.
                    if !written {
                        self.format_error_message(format_args!(
                            "Handler for request `{req_id}` wrote no response",
                        ))?;
                        break 'err true;
                    }

                    self.push_outbound(buf);
                    false
                };

                if err {
                    self.send_error(&header)?;
                }
            }
        }

        Ok(ControlFlow::Continue(()))
    }

    /// Tear the connection down over an error, after which the socket is not
    /// used any more.
    fn fail(&mut self, error: Error) {
        self.failure.get_or_insert(error);
        self.disconnect();
    }

    /// Stop using the socket and drop everything which is queued for it.
    fn disconnect(&mut self) {
        self.connected = false;
        self.close = None;
        self.socket_flush = false;
        self.pong_pending = false;
        self.out.clear();

        while let Some(buf) = self.outbound.pop_front() {
            self.pool.put(buf);
        }

        self.outbound_bytes = 0;
        self.begin_closing();
    }

    /// Write a broadcast message which no channel is credited with.
    ///
    /// The client sees it with a channel of [`ChannelId::NONE`]. Use
    /// [`Server::broadcast_from`] when the broadcast is the result of something
    /// a client did over a channel, so that client can tell it apart.
    ///
    /// Note that the written message is buffered, and will be sent when
    /// [`Server::run`] is called.
    pub fn broadcast<T>(&mut self, message: T) -> Result<(), Error>
    where
        T: Event,
    {
        self.broadcast_from(message, ChannelId::NONE)
    }

    /// Write a broadcast message which originated from `origin`.
    ///
    /// The broadcast still reaches every listener of its kind on the client.
    /// `origin` only says which channel caused it: it is carried in the
    /// broadcast header, and the client reads it back as the channel of the
    /// packet, such as `web::Packet::channel`, or tests it with
    /// `web::Packet::is_from`. Passing [`ChannelId::NONE`] is the same as
    /// [`Server::broadcast`].
    ///
    /// The typical origin is the [`Incoming::channel`] of the request which
    /// made the change being broadcast, so that the page which made it can
    /// skip its own echo. The broadcast is usually written by the [`Server`]
    /// of every connection, not only the one the request came in over, which
    /// works because channel ids are unique across connections by default,
    /// see [`ChannelAllocator`]. See [Broadcast origin] for an example.
    ///
    /// Note that the written message is buffered, and will be sent when
    /// [`Server::run`] is called.
    ///
    /// [Broadcast origin]: self#broadcast-origin
    pub fn broadcast_from<T>(&mut self, message: T, origin: ChannelId) -> Result<(), Error>
    where
        T: Event,
    {
        tracing::debug!(id = ?<T::Broadcast as Broadcast>::ID, "Broadcast");

        let format = self.format;
        let mode = self.mode;

        let buf = self.pool.with(|buf| {
            let mut writer = buf.writer();

            writer
                .envelope(
                    mode,
                    &ResponseHeader {
                        version: VERSION,
                        serial: 0,
                        broadcast: Some(<T::Broadcast as Broadcast>::ID),
                        error: 0,
                        channel: origin,
                        app: 0,
                    },
                )
                .map_err(Error::encode_broadcast_header)?;

            writer
                .body(format, &message)
                .map_err(Error::encode_broadcast)?;
            writer.flush();
            Ok::<_, Error>(())
        })?;

        self.push_outbound(buf);
        Ok(())
    }

    /// Queue the hello which tells the client that the connection is open.
    fn hello(&mut self) -> Result<(), Error> {
        tracing::debug!("Hello");

        let app = self.app;

        let buf = self.pool.with(|buf| {
            let mut writer = buf.writer();

            writer
                // NB: Nothing has been heard from the client yet, so this is
                // the one message which cannot be spelled in a negotiated mode.
                .envelope(
                    Mode::DEFAULT,
                    &ResponseHeader {
                        version: VERSION,
                        serial: 0,
                        broadcast: Some(protocol::SERVER_HELLO),
                        error: 0,
                        channel: ChannelId::NONE,
                        // NB: Stated here, ahead of negotiation, so that a
                        // client from another build can tell before it has
                        // agreed to anything.
                        app,
                    },
                )
                .map_err(Error::encode_broadcast_header)?;

            writer.flush();
            Ok::<_, Error>(())
        })?;

        self.push_outbound(buf);
        Ok(())
    }

    /// Prepare the error response for an error returned by a handler.
    fn format_response_error<E>(&mut self, error: &E) -> Result<(), Error>
    where
        E: ResponseError,
    {
        self.format_error_message(ErrorMessageDisplay(error))?;

        let mut encoded = false;

        // NB: Encoded with the connection format, since that is what
        // `send_error` writes the rest of the error with.
        let payload = ErrorPayload {
            format: self.format,
            out: &mut self.error_payload,
            encoded: &mut encoded,
        };

        match error.encode_payload(payload) {
            Ok(()) => {
                self.error_typed = encoded;
            }
            Err(error) => {
                // NB: The message still reaches the client, which is better
                // than failing the connection over an error it could not see.
                tracing::warn!(
                    ?error,
                    "Failed to encode typed error, sending its message only"
                );
            }
        }

        Ok(())
    }

    fn format_error_message(&mut self, error: impl fmt::Display) -> Result<(), Error> {
        self.error.clear();
        self.error_typed = false;

        if write!(self.error, "{error}").is_err() {
            self.error.clear();
            return Err(Error::new(ErrorKind::FormatError));
        }

        Ok(())
    }

    fn format_error(&mut self, error: impl core::error::Error) -> Result<(), Error> {
        self.error.clear();
        self.error_typed = false;

        if write!(self.error, "{error:#}").is_err() {
            self.error.clear();
            return Err(Error::new(ErrorKind::FormatError));
        }

        Ok(())
    }

    #[tracing::instrument(skip(self, bytes))]
    fn handle_message(&mut self, bytes: Bytes) -> Result<(), Error> {
        let mut at = 0;

        let header: RequestHeader = match format::decode_request_header(self.mode, &bytes, &mut at)
        {
            Ok(header) => header,
            // NB: A header this build does not know about means the peer is
            // speaking a protocol this one does not have, so the rest of the
            // message cannot be acted on even though it parsed. The failure is
            // held so the close frame explaining it still reaches the peer.
            Err(error) if error.unsupported_version().is_some() => {
                tracing::debug!(?error, "Unsupported protocol version");
                self.close(CLOSE_PROTOCOL_ERROR, "Unsupported protocol version");
                self.failure
                    .get_or_insert_with(|| Error::new(ErrorKind::UnsupportedVersion { error }));
                return Ok(());
            }
            Err(error) if error.is_unknown_header() => {
                tracing::debug!(?error, "Unknown header");
                self.close(CLOSE_PROTOCOL_ERROR, "Unknown header");
                self.failure
                    .get_or_insert_with(|| Error::new(ErrorKind::UnknownHeader { error }));
                return Ok(());
            }
            Err(error) => {
                tracing::debug!(?error, "Invalid request header");
                self.close(CLOSE_PROTOCOL_ERROR, "Invalid request header");
                return Ok(());
            }
        };

        let err = 'err: {
            let Some(id) = header.id else {
                self.format_error_message("Missing message id")?;
                break 'err true;
            };

            match id {
                protocol::CONNECT => {
                    self.hooks.push_back(Hook::Open(header));
                    return Ok(());
                }
                protocol::DISCONNECT => {
                    // NB: Only a channel this connection opened is closed. An
                    // id which belongs to some other connection, or to none,
                    // must not go back into a pool other connections draw
                    // from.
                    if self.channels.closing(header.channel) {
                        self.hooks.push_back(Hook::Close(header.channel));
                    } else {
                        tracing::debug!(channel = ?header.channel, "Ignoring close of a channel which is not open");
                    }

                    break 'err false;
                }
                protocol::NEGOTIATE => {
                    // NB: The format is settled once and for all by the
                    // connection step, see `Connect::connect`. Letting it move
                    // afterwards would mean messages already queued for the old
                    // format go out under the new one.
                    let format = self.format;

                    self.format_error_message(format_args!(
                        "Format `{format}` has already been negotiated"
                    ))?;

                    break 'err true;
                }
                _ => {
                    // NB: Handlers rely on the channel saying who made the
                    // request, so a client cannot name one it does not hold,
                    // such as one of another connection it saw in a broadcast.
                    if header.channel != ChannelId::NONE && !self.channels.is_open(header.channel) {
                        self.format_error_message("Channel is not open")?;
                        break 'err true;
                    }

                    let id = <H::Id as Id>::from_id(id);
                    self.handle_request(bytes, at, header, id, self.format);
                    return Ok(());
                }
            }
        };

        if err {
            self.send_error(&header)?;
        }

        Ok(())
    }

    fn has_hooks(&self) -> bool {
        self.hook.is_some() || !self.hooks.is_empty()
    }

    /// Start the next channel hook unless one is already running.
    fn start_hooks(&mut self) -> Result<(), Error> {
        while self.hook.is_none() {
            let Some(hook) = self.hooks.pop_front() else {
                break;
            };

            let handler = self.handler.clone();

            let channel = match hook {
                Hook::Open(ref header) => {
                    // NB: Allocated only now, so that a channel which was
                    // closed ahead of this one no longer counts.
                    let channel = match self.channels.allocate() {
                        Ok(channel) => channel,
                        Err(error) => {
                            self.format_error_message(error)?;
                            self.send_error(header)?;
                            continue;
                        }
                    };

                    self.hook_set
                        .spawn(async move { handler.open_channel(channel).await });
                    channel
                }
                Hook::Close(channel) => {
                    self.hook_set
                        .spawn(async move { handler.close_channel(channel).await });
                    channel
                }
            };

            self.hook = Some((channel, hook));
        }

        Ok(())
    }

    fn finish_hook(&mut self, result: Result<(), JoinError>) -> Result<(), Error> {
        let Some((channel, hook)) = self.hook.take() else {
            return Ok(());
        };

        if let Err(error) = &result {
            tracing::error!(?channel, %error, "Channel hook failed");
        }

        match hook {
            Hook::Open(header) => {
                if result.is_err() {
                    self.channels.free(channel);
                    self.format_error_message("Failed to open channel")?;
                    return self.send_error(&header);
                }

                self.channels.opened(channel);
                self.send_empty(&header, channel)
            }
            Hook::Close(channel) => {
                self.channels.free(channel);
                Ok(())
            }
        }
    }

    fn send_error(&mut self, header: &RequestHeader) -> Result<(), Error> {
        // NB: Errors are encoded with the connection format rather than the
        // format the request asked for, since the request might have failed
        // precisely because that format is not supported. The client reads the
        // format back out of the response envelope either way.
        let format = self.format;
        let mode = self.mode;

        // NB: Taken so that a later error is never sent with this payload.
        let typed = mem::take(&mut self.error_typed);

        let error = if typed {
            ResponseHeader::TYPED_ERROR_MESSAGE
        } else {
            ResponseHeader::ERROR_MESSAGE
        };

        let buf = self.pool.with(|buf| {
            // Reset the buffer to the previous start point.
            let mut writer = buf.writer();

            let result = writer.envelope(
                mode,
                &ResponseHeader {
                    version: VERSION,
                    serial: header.serial,
                    broadcast: None,
                    error,
                    channel: header.channel,
                    app: 0,
                },
            );

            result.map_err(Error::encode_error_message_header)?;

            let result = writer.body(
                format,
                &ErrorMessage {
                    message: &self.error,
                },
            );

            result.map_err(Error::encode_error_message)?;

            // NB: The payload was already encoded with `format`, see
            // `format_response_error`.
            if typed {
                writer.raw(&self.error_payload);
            }

            writer.flush();
            Ok::<_, Error>(())
        })?;

        self.push_outbound(buf);
        Ok(())
    }

    /// Queue a buffer to be written to the peer.
    fn push_outbound(&mut self, buf: Buf) {
        if self.closing {
            self.pool.put(buf);
            return;
        }

        self.outbound_bytes = self.outbound_bytes.saturating_add(buf.remaining());
        self.outbound.push_back(buf);
    }

    /// Test if the connection has as much work queued as it is allowed, in
    /// which case nothing more is read from the peer until it has drained.
    fn is_saturated(&self) -> bool {
        let in_flight = self
            .set
            .len()
            .saturating_add(self.hook_set.len())
            .saturating_add(self.hooks.len());

        in_flight >= self.max_in_flight || self.outbound_bytes >= self.max_outbound
    }

    /// Close the connection, telling the peer why once everything which is
    /// already queued for it has been sent.
    fn close(&mut self, code: u16, reason: &str) {
        if self.closing {
            return;
        }

        self.close = Some(S::close(code, reason));
        self.begin_closing();
    }

    /// Test if there is anything left to send or flush.
    fn has_output(&self) -> bool {
        !self.out.is_empty()
            || !self.outbound.is_empty()
            || self.close.is_some()
            || self.socket_flush
    }

    /// Begin winding the connection down, after which nothing more is read from
    /// the peer or queued for it.
    ///
    /// This re-arms the close deadline so that draining whatever is left to
    /// send is bounded too. Re-arming is also what keeps [`Server::run`] from
    /// spinning: an elapsed [`Sleep`] reports `Ready` every time it is polled,
    /// so leaving it elapsed would make [`Select`] hand back [`Output::Close`]
    /// over and over without the loop ever making progress.
    fn begin_closing(&mut self) {
        if self.closing {
            return;
        }

        self.closing = true;
        // NB: Nobody is left to use a channel which is yet to be opened.
        self.hooks.retain(|hook| matches!(hook, Hook::Close(..)));
        self.reset_deadline();
    }

    fn reset_deadline(&mut self) {
        let (close_sleep, _, _) = self.pinned.as_mut().project();
        close_sleep.reset(deadline(Instant::now(), self.close_timeout));
    }

    /// Hold the close deadline for as long as `hold` is set.
    ///
    /// The peer is given the whole timeout once reading resumes, since the
    /// pongs it sent in the meantime are yet to be read.
    fn hold_deadline(&mut self, hold: bool) {
        if self.held == hold {
            return;
        }

        self.held = hold;
        self.stalled = false;

        if !hold && !self.closing {
            self.reset_deadline();
        }
    }

    /// Extend a close deadline which elapsed while it is held, returning
    /// `false` if the connection should be closed.
    ///
    /// A peer which is waiting for the server is not at fault, but one which
    /// has not taken anything written to it since the deadline last elapsed is
    /// gone or not reading. Keeping it would keep everything queued for it.
    fn extend_deadline(&mut self) -> bool {
        if !self.held || self.stalled {
            return false;
        }

        self.stalled = self.has_output();
        self.reset_deadline();
        true
    }

    /// Have the pong which the socket queued for a ping flushed before anything
    /// else is read or sent.
    fn flush_pong(&mut self) {
        self.socket_flush = true;
        self.pong_pending = true;
    }

    #[tracing::instrument(skip(self))]
    fn handle_ping(&mut self) -> Result<(), Error> {
        let (_, mut ping_sleep, _) = self.pinned.as_mut().project();

        let now = Instant::now();
        ping_sleep.as_mut().reset(deadline(now, self.ping_interval));

        // NB: A ping which is still waiting to be sent serves just as well, and
        // queueing another would grow the queue while the peer is not reading.
        if self.closing || !self.out.is_empty() {
            return Ok(());
        }

        self.last_ping = self.last_ping.wrapping_add(1);
        self.unanswered = self.unanswered.saturating_add(1);

        let payload = self.last_ping.to_ne_bytes();
        tracing::debug!(data = ?payload, "Sending ping");

        self.out
            .push_back(S::ping(Bytes::from_owner(Vec::from(payload))));
        Ok(())
    }

    #[tracing::instrument(skip(self, payload))]
    fn handle_pong(&mut self, payload: Bytes) -> Result<(), Error> {
        let (close_sleep, ping_sleep, _) = self.pinned.as_mut().project();

        tracing::debug!(?payload, "Pong");

        let Ok(payload) = <[u8; 4]>::try_from(&*payload) else {
            tracing::debug!("Pong doesn't match any ping");
            return Ok(());
        };

        // NB: Any ping which is yet to be answered counts, since the answer to
        // the last one never arrives in time if the round trip is longer than
        // the ping interval.
        let newer = self.last_ping.wrapping_sub(u32::from_ne_bytes(payload));

        if newer >= self.unanswered {
            tracing::debug!("Pong doesn't match any unanswered ping");
            return Ok(());
        }

        let now = Instant::now();

        close_sleep.reset(deadline(now, self.close_timeout));
        ping_sleep.reset(deadline(now, self.ping_interval));
        self.unanswered = newer;
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    fn handle_send(&mut self) -> Result<(), Error> {
        if !self.connected || self.pong_pending {
            return Ok(());
        }

        let (_, _, mut socket) = self.pinned.as_mut().project();

        if self.socket_send {
            if let Some(message) = self.out.pop_front() {
                socket.as_mut().start_send(message)?;
                self.socket_flush = true;
                self.socket_send = false;
            }
        }

        while self.socket_send {
            let Some(buf) = self.outbound.front_mut() else {
                break;
            };

            let Some(frame) = buf.read()? else {
                if let Some(buf) = self.outbound.pop_front() {
                    self.pool.put(buf);
                }

                // NB: Keeps the count from drifting if anything ever bypasses
                // `push_outbound`.
                if self.outbound.is_empty() {
                    self.outbound_bytes = 0;
                }

                continue;
            };

            self.outbound_bytes = self
                .outbound_bytes
                .saturating_sub(frame.len().saturating_add(mem::size_of::<u32>()));

            let message = match self.mode {
                Mode::Binary => S::binary(frame),
                Mode::Text => S::text(frame),
            };

            socket.as_mut().start_send(message)?;

            self.socket_flush = true;
            self.socket_send = false;
            break;
        }

        // NB: Still ready means that everything ahead of it has been sent. The
        // socket refuses anything which is sent after it.
        if self.socket_send {
            if let Some(message) = self.close.take() {
                self.connected = false;
                self.socket_flush = true;
                socket.as_mut().start_send(message)?;
            }
        }

        Ok(())
    }

    fn handle_request(
        &mut self,
        bytes: Bytes,
        offset: usize,
        header: RequestHeader,
        id: H::Id,
        format: Format,
    ) {
        tracing::debug!(header.serial, ?id, ?format, "Got request");

        let mut buf = self.pool.get();
        let handler = self.handler.clone();
        let mode = self.mode;
        let serial = header.serial;
        let channel = header.channel;

        let task = self.set.spawn(async move {
            if offset > bytes.len() {
                let kind = ErrorKind::OutOfBounds {
                    offset,
                    len: bytes.len(),
                };

                return (Err(Error::new(kind)), false, buf);
            }

            let mut incoming = Incoming {
                error: None,
                buf: &bytes,
                at: offset,
                format,
                channel,
            };

            let mut outgoing = Outgoing {
                serial: Some(serial),
                error: None,
                buf: &mut buf,
                format,
                mode,
                channel,
            };

            let response = handler.handle(id, &mut incoming, &mut outgoing).await;
            let written = outgoing.serial.is_none();

            if let Some(error) = incoming.error.take() {
                return (Err(Error::incoming(error)), written, buf);
            }

            if let Some(error) = outgoing.error.take() {
                return (Err(Error::outgoing(error)), written, buf);
            }

            (Ok(response), written, buf)
        });

        self.requests.insert(task.id(), header);
    }
}

enum Output<E, R> {
    /// The connection should be closed.
    Close,
    /// It is time to send a ping.
    Ping,
    /// A message was received.
    Recv(Option<Result<Message, E>>),
    /// A message is ready to be sent.
    Send(Result<(), E>),
    /// Outgoing messages have been successfully flushed.
    Flushed(Result<(), E>),
    /// The task handling a request has completed.
    Handle(task::Id, Result<R, JoinError>),
    /// The running channel hook has completed.
    Hook(Result<(), JoinError>),
}

struct Select<'a, S, H>
where
    H: Handler,
{
    pinned: Pin<&'a mut Pinned<S>>,
    wants_socket_recv: bool,
    wants_socket_send: bool,
    wants_socket_flush: bool,
    set: &'a mut JoinSet<HandlerOutput<H>>,
    hook_set: &'a mut JoinSet<()>,
}

impl<S, H> Future for Select<'_, S, H>
where
    S: SocketImpl,
    H: Handler,
{
    type Output = Output<S::Error, HandlerOutput<H>>;

    #[inline]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // NB: Every field is `Unpin`, the pinned state is behind a `Pin` of
        // its own.
        let this = Pin::get_mut(self);
        let (close, ping, mut socket) = this.pinned.as_mut().project();
        let wants_socket_recv = this.wants_socket_recv;
        let wants_socket_send = this.wants_socket_send;
        let wants_socket_flush = this.wants_socket_flush;
        let set = &mut this.set;

        if close.poll(cx).is_ready() {
            return Poll::Ready(Output::Close);
        }

        if ping.poll(cx).is_ready() {
            return Poll::Ready(Output::Ping);
        }

        if wants_socket_recv {
            if let Poll::Ready(output) = socket.as_mut().poll_next(cx) {
                return Poll::Ready(Output::Recv(output));
            }
        }

        if wants_socket_send {
            if let Poll::Ready(result) = socket.as_mut().poll_ready(cx) {
                return Poll::Ready(Output::Send(result));
            }
        }

        if wants_socket_flush {
            if let Poll::Ready(result) = socket.as_mut().poll_flush(cx) {
                return Poll::Ready(Output::Flushed(result));
            }
        }

        // NB: An empty `JoinSet` is `Ready(None)` and registers no waker, so
        // this drops through to `Pending` having registered nothing of its
        // own. That is only safe because the two deadlines above are polled
        // unconditionally and have registered theirs.
        if let Poll::Ready(Some(result)) = set.poll_join_next_with_id(cx) {
            let (id, result) = match result {
                Ok((id, output)) => (id, Ok(output)),
                Err(error) => (error.id(), Err(error)),
            };

            return Poll::Ready(Output::Handle(id, result));
        }

        if let Poll::Ready(Some(result)) = this.hook_set.poll_join_next(cx) {
            return Poll::Ready(Output::Hook(result));
        }

        Poll::Pending
    }
}

/// The buffer for incoming requests.
///
/// See [`server()`] for how to use with `axum`.
///
/// [`server()`]: crate::axum08::server
pub struct Incoming<'de> {
    error: Option<format::Error>,
    buf: &'de [u8],
    at: usize,
    format: Format,
    channel: ChannelId,
}

impl<'de> Incoming<'de> {
    /// The channel over which the incoming request was received.
    ///
    /// This is [`ChannelId::NONE`] unless the client sent the request over a
    /// channel, such as one opened with [`Handle::channel`]. It is always a
    /// channel which the client had open on this connection when the request
    /// was received, any other is answered with an error. Pass it to
    /// [`Server::broadcast_from`] to credit a broadcast to the channel whose
    /// request caused it.
    ///
    /// [`Handle::channel`]: crate::web::Handle::channel
    pub fn channel(&self) -> ChannelId {
        self.channel
    }

    /// The [`Format`] the incoming request body is encoded with.
    ///
    /// This is the format the client declared for this particular request, and
    /// is also the format the response will be written with.
    #[inline]
    pub fn format(&self) -> Format {
        self.format
    }

    /// Read a request and return `Some(T)` if the request was successfully
    /// decoded.
    ///
    /// Note that any failure to decode will be propagated as an error
    /// automatically, the user does not have to deal with it themselves.
    /// Instead, failure to decode should be treated as if the request was
    /// unhandled by returning for example `false` or `Option::None`.
    #[inline]
    pub fn read<T>(&mut self) -> Option<T>
    where
        T: DecodeBody<'de, Global>,
    {
        match format::decode(self.format, self.buf, &mut self.at) {
            Ok(value) => Some(value),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }
}

/// The buffer for outgoing responses.
///
/// See [`server()`] for how to use with `axum`.
///
/// [`server()`]: crate::axum08::server
pub struct Outgoing<'a> {
    serial: Option<u32>,
    error: Option<format::Error>,
    buf: &'a mut Buf,
    format: Format,
    mode: Mode,
    channel: ChannelId,
}

impl Outgoing<'_> {
    /// The [`Format`] the response will be encoded with, which is the format
    /// the corresponding request declared.
    #[inline]
    pub fn format(&self) -> Format {
        self.format
    }

    /// The [`Mode`] the response will be spelled in, which is the mode the
    /// corresponding request arrived in.
    #[inline]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Write a response.
    ///
    /// This can only be called once. Calling this multiple times has no effect.
    ///
    /// A handler which reports a request as handled must call this, otherwise
    /// the client receives an error instead of a response. See
    /// [`Handler::handle`].
    ///
    /// See [`server()`] for how to use with `axum`.
    ///
    /// [`server()`]: crate::axum08::server
    pub fn write<T>(&mut self, value: T)
    where
        T: EncodeBody,
    {
        let Some(serial) = self.serial.take() else {
            return;
        };

        let mut writer = self.buf.writer();

        let result = writer.envelope(
            self.mode,
            &ResponseHeader {
                version: VERSION,
                serial,
                broadcast: None,
                error: 0,
                channel: self.channel,
                app: 0,
            },
        );

        if let Err(error) = result {
            self.error = Some(error);
            return;
        }

        if let Err(error) = writer.body(self.format, &value) {
            self.error = Some(error);
        }

        writer.flush();
    }
}

/// Scramble a sequential channel id into a value that looks random to clients.
///
/// Uses an odd multiply followed by an XOR-shift (bijective over u16, preserves
/// 0, self-inverse).
#[inline]
fn scramble_channel(x: u16) -> u16 {
    let x = x.wrapping_mul(0x9285);
    x ^ (x >> 8)
}

/// Inverse of [`scramble_channel`].
#[inline]
#[cfg(test)]
fn unscramble_channel(x: u16) -> u16 {
    let x = x ^ (x >> 8);
    x.wrapping_mul(0x964d)
}

#[test]
fn test_scramble() {
    assert_eq!(scramble_channel(0), 0);
    assert_eq!(unscramble_channel(0), 0);

    for i in 1..=u16::MAX {
        let scrambled = scramble_channel(i);
        let unscrambled = unscramble_channel(scrambled);
        assert_eq!(i, unscrambled, "Failed to unscramble channel id");
    }
}

#[derive(Default)]
struct ChannelsInner {
    last: u16,
    free: VecDeque<NonZeroU16>,
}

/// The pool behind [`Channels::global()`].
static GLOBAL_CHANNELS: LazyLock<Channels> = LazyLock::new(Channels::new);

/// The default [`ChannelAllocator`], a pool of channel ids.
///
/// Every clone of a `Channels` allocates from the same pool, so the ids it
/// hands out are distinct from one another for as long as they are held. Ids
/// are reused once freed.
///
/// [`Channels::global()`] is the pool every [`Server`] uses unless told
/// otherwise, which makes channel ids unique across every connection in the
/// process. [`Channels::new()`] is a pool of its own, for when ids should be
/// scoped more narrowly, see [`ChannelAllocator`].
///
/// A pool holds at most [`u16::MAX`] ids at once.
#[derive(Clone)]
pub struct Channels {
    inner: Arc<Mutex<ChannelsInner>>,
}

impl Channels {
    /// Construct a new pool of channel ids which is independent of every other
    /// pool, including [`Channels::global()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::ws::{ChannelAllocator, Channels};
    ///
    /// let channels = Channels::new();
    /// let a = channels.next().unwrap();
    /// let b = channels.clone().next().unwrap();
    /// assert_ne!(a, b);
    /// ```
    #[inline]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(ChannelsInner::default())),
        }
    }

    /// The process-wide pool of channel ids, which every [`Server`] allocates
    /// from by default.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::ws::{ChannelAllocator, Channels};
    ///
    /// let a = Channels::global().next().unwrap();
    /// let b = Channels::global().next().unwrap();
    /// assert_ne!(a, b);
    /// ```
    #[inline]
    pub fn global() -> Self {
        GLOBAL_CHANNELS.clone()
    }

    #[inline]
    fn lock(&self) -> MutexGuard<'_, ChannelsInner> {
        // NB: Nothing panics while the lock is held, and the state is valid
        // between every statement anyway.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for Channels {
    /// Same as [`Channels::new()`].
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl ChannelAllocator for Channels {
    #[inline]
    fn next(&self) -> Option<ChannelId> {
        let mut inner = self.lock();

        if let Some(id) = inner.free.pop_front() {
            return Some(ChannelId::from_u16(id.get()));
        }

        let id = NonZeroU16::new(inner.last.wrapping_add(1))?;
        inner.last = id.get();

        tracing::debug!(?id, "Allocated channel id");
        Some(ChannelId::from_u16(scramble_channel(id.get())))
    }

    #[inline]
    fn free(&self, id: ChannelId) {
        tracing::debug!(?id, "Freeing channel id");

        if let Some(id) = NonZeroU16::new(id.raw()) {
            self.lock().free.push_back(id);
        }
    }
}

/// Why a channel could not be opened.
#[derive(Debug, PartialEq, Eq)]
enum OpenChannelError {
    /// The client already holds as many channels as it may.
    Limit(usize),
    /// The allocator has no id to hand out.
    Exhausted,
}

impl fmt::Display for OpenChannelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(limit) => write!(f, "Too many open channels, at most {limit} are allowed"),
            Self::Exhausted => f.write_str("No channel id is available"),
        }
    }
}

/// The channels one client holds, allocated from `C`.
///
/// This is what keeps a connection to the ids it was handed: only those are
/// ever freed, and every one still held is freed on drop.
struct OwnedChannels<C>
where
    C: ChannelAllocator,
{
    allocator: C,
    held: BTreeMap<ChannelId, ChannelState>,
    max: usize,
}

/// The state of a channel which is held by [`OwnedChannels`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelState {
    /// [`Handler::open_channel`] is yet to complete, and the client is yet to
    /// be told about the channel.
    Opening,
    Open,
    /// The client closed the channel, but [`Handler::close_channel`] is yet to
    /// complete.
    Closing,
}

impl<C> OwnedChannels<C>
where
    C: ChannelAllocator,
{
    #[inline]
    fn new(allocator: C, max: usize) -> Self {
        Self {
            allocator,
            held: BTreeMap::new(),
            max,
        }
    }

    /// Allocate and take hold of a new channel, which is not open until
    /// [`OwnedChannels::opened`] is called.
    fn allocate(&mut self) -> Result<ChannelId, OpenChannelError> {
        if self.held.len() >= self.max {
            return Err(OpenChannelError::Limit(self.max));
        }

        let id = self.allocator.next().ok_or(OpenChannelError::Exhausted)?;

        // NB: An allocator which breaks its contract by handing out no
        // channel, or one this connection already holds, is refused. Neither
        // is freed here: the first was never allocated and the second is
        // freed once, when the channel it already names closes.
        if id == ChannelId::NONE {
            return Err(OpenChannelError::Exhausted);
        }

        let btree_map::Entry::Vacant(entry) = self.held.entry(id) else {
            return Err(OpenChannelError::Exhausted);
        };

        entry.insert(ChannelState::Opening);
        Ok(id)
    }

    /// Mark a channel as open.
    fn opened(&mut self, id: ChannelId) {
        if let Some(state) = self.held.get_mut(&id) {
            *state = ChannelState::Open;
        }
    }

    fn is_open(&self, id: ChannelId) -> bool {
        matches!(self.held.get(&id), Some(ChannelState::Open))
    }

    /// Begin closing a channel, returning `false` if it is not open.
    ///
    /// Its id is held until [`OwnedChannels::free`] is called.
    fn closing(&mut self, id: ChannelId) -> bool {
        let Some(state @ ChannelState::Open) = self.held.get_mut(&id) else {
            return false;
        };

        *state = ChannelState::Closing;
        true
    }

    /// Release a channel so that its id can be used again.
    fn free(&mut self, id: ChannelId) {
        if self.held.remove(&id).is_some() {
            self.allocator.free(id);
        }
    }
}

impl<C> Drop for OwnedChannels<C>
where
    C: ChannelAllocator,
{
    fn drop(&mut self) {
        for id in mem::take(&mut self.held).into_keys() {
            self.allocator.free(id);
        }
    }
}

/// Renders the formats a server is willing to negotiate, for error messages.
struct SupportedFormats(Option<&'static [Format]>);

impl fmt::Display for SupportedFormats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;

        for format in format::supported() {
            if self.0.is_some_and(|formats| !formats.contains(&format)) {
                continue;
            }

            if !first {
                f.write_str(", ")?;
            }

            write!(f, "`{format}`")?;
            first = false;
        }

        if first {
            f.write_str("none")?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use core::cell::{Cell, RefCell};

    use alloc::collections::BTreeSet;
    use alloc::string::ToString;
    use std::thread_local;

    use super::*;

    /// How many close frames the loop is allowed to manufacture before the test
    /// concludes that it is spinning.
    ///
    /// A close frame is the only observable thing the wind-down path produces,
    /// so this is what bounds the test. Without it a regression makes
    /// [`Server::run`] loop forever inside a single poll and the test hangs
    /// rather than fails.
    const CLOSE_BUDGET: usize = 4;

    /// How many times a stream which has ended is allowed to be polled before
    /// the test concludes that [`Server::run`] is spinning on it.
    ///
    /// Such a stream reports `Ready(None)` on every poll, so a regression makes
    /// the loop poll it forever inside a single task poll and the test hangs
    /// rather than fails.
    const RECV_BUDGET: usize = 4;

    thread_local! {
        /// The number of close frames [`TestServerImpl::close`] has handed out
        /// on this thread, which is one test.
        static CLOSE_FRAMES: Cell<usize> = const { Cell::new(0) };

        /// The code and reason of every close frame handed out on this thread.
        static CLOSE_REASONS: RefCell<Vec<(u16, String)>> = const { RefCell::new(Vec::new()) };

        /// Every message any [`TestSocket`] on this thread has sent, which
        /// outlives a socket dropped by a failed [`Connect::connect`].
        static SENT: RefCell<Vec<TestMessage>> = const { RefCell::new(Vec::new()) };
    }

    #[derive(Debug)]
    enum TestError {}

    impl From<TestError> for Error {
        #[inline]
        fn from(error: TestError) -> Self {
            match error {}
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestMessage {
        Ping(Bytes),
        Binary(Vec<u8>),
        Text(Vec<u8>),
        Close(u16),
    }

    /// A socket which never hears anything from its peer, which is the state a
    /// connection is in when its close deadline elapses.
    #[derive(Default)]
    struct TestSocket {
        sent: Vec<TestMessage>,
        /// Whether the peer has gone away, which makes the stream report
        /// `Ready(None)` on every poll for the rest of its life.
        ended: bool,
        polls_after_end: usize,
        /// Whether the write side has backpressure, which is what a real sink
        /// does while the socket buffer it is writing into has not drained.
        write_blocked: bool,
        /// Messages the peer has sent which are yet to be read.
        incoming: VecDeque<Message>,
        /// Whether either side has sent a close frame, after which a real
        /// socket refuses to send anything.
        closed: bool,
    }

    impl socket_sealed::Sealed for TestSocket {}

    impl SocketImpl for TestSocket {
        type Message = TestMessage;
        type Error = TestError;

        fn poll_next(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Message, Self::Error>>> {
            // SAFETY: Nothing in this socket is structurally pinned.
            let this = unsafe { Pin::get_unchecked_mut(self) };

            if let Some(message) = this.incoming.pop_front() {
                this.closed |= matches!(message, Message::Close);
                return Poll::Ready(Some(Ok(message)));
            }

            if !this.ended {
                return Poll::Pending;
            }

            this.closed = true;

            this.polls_after_end += 1;

            assert!(
                this.polls_after_end <= RECV_BUDGET,
                "`Server::run` is spinning: an ended stream was polled {} times without any progress",
                this.polls_after_end
            );

            Poll::Ready(None)
        }

        fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            // SAFETY: Nothing in this socket is structurally pinned.
            if unsafe { Pin::get_unchecked_mut(self) }.write_blocked {
                return Poll::Pending;
            }

            Poll::Ready(Ok(()))
        }

        fn start_send(self: Pin<&mut Self>, item: Self::Message) -> Result<(), Self::Error> {
            // SAFETY: Nothing in this socket is structurally pinned.
            let this = unsafe { Pin::get_unchecked_mut(self) };
            assert!(!this.closed, "Sent {item:?} after closing");
            this.closed = matches!(item, TestMessage::Close(..));
            SENT.with(|sent| sent.borrow_mut().push(item.clone()));
            this.sent.push(item);
            Ok(())
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            // SAFETY: Nothing in this socket is structurally pinned.
            if unsafe { Pin::get_unchecked_mut(self) }.write_blocked {
                return Poll::Pending;
            }

            Poll::Ready(Ok(()))
        }
    }

    struct TestServerImpl;

    impl server_sealed::Sealed for TestServerImpl {}

    impl ServerImpl for TestServerImpl {
        type Error = TestError;
        type Message = TestMessage;
        type Socket = TestSocket;

        fn ping(data: Bytes) -> Self::Message {
            TestMessage::Ping(data)
        }

        fn binary(data: &[u8]) -> Self::Message {
            TestMessage::Binary(data.to_vec())
        }

        fn text(data: &[u8]) -> Self::Message {
            TestMessage::Text(data.to_vec())
        }

        fn close(code: u16, reason: &str) -> Self::Message {
            CLOSE_REASONS.with(|reasons| reasons.borrow_mut().push((code, reason.to_string())));

            let frames = CLOSE_FRAMES.with(|frames| {
                let count = frames.get() + 1;
                frames.set(count);
                count
            });

            assert!(
                frames <= CLOSE_BUDGET,
                "`Server::run` is spinning: {frames} close frames without any progress"
            );

            TestMessage::Close(code)
        }
    }

    #[derive(Debug)]
    struct TestId;

    impl Id for TestId {
        const IDS: IdSet = IdSet::EMPTY;

        fn id(&self) -> MessageId {
            protocol::NEGOTIATE
        }

        fn from_id(_: MessageId) -> Self {
            Self
        }

        fn try_from_id(_: MessageId) -> Option<Self> {
            None
        }
    }

    #[derive(Clone, Default)]
    struct TestHandler {
        /// Whether requests are never answered, which keeps every handler
        /// in flight.
        block: bool,
        /// Whether requests panic.
        panics: bool,
    }

    impl Handler for TestHandler {
        type Id = TestId;
        type Response = bool;

        async fn handle(&self, _: Self::Id, _: &mut Incoming<'_>, _: &mut Outgoing<'_>) -> bool {
            if self.block {
                core::future::pending::<()>().await;
            }

            assert!(!self.panics, "The handler panics");
            false
        }
    }

    /// Build a negotiated server whose close deadline elapsed `elapsed` ago.
    fn timed_out_server(elapsed: Duration) -> Server<TestServerImpl, TestHandler, Channels> {
        server_with(Instant::now() - elapsed)
    }

    /// The test socket behind the server's pinned state.
    fn socket<H>(server: &mut Server<TestServerImpl, H, Channels>) -> &mut TestSocket
    where
        H: Handler,
    {
        let (_, _, socket) = server.pinned.as_mut().project();
        // SAFETY: Nothing in this socket is structurally pinned.
        unsafe { Pin::get_unchecked_mut(socket) }
    }

    /// A response buffer of the shape a handler leaves behind in `outbound`.
    fn response(server: &Server<TestServerImpl, TestHandler, Channels>) -> Buf {
        server
            .pool
            .with(|buf| {
                let mut writer = buf.writer();

                writer
                    .envelope(
                        Mode::DEFAULT,
                        &ResponseHeader {
                            version: VERSION,
                            serial: 1,
                            broadcast: None,
                            error: 0,
                            channel: ChannelId::NONE,
                            app: 0,
                        },
                    )
                    .map_err(Error::encode_connect_header)?;

                writer.flush();
                Ok::<_, Error>(())
            })
            .unwrap()
    }

    /// Build a negotiated server which winds down at `close_deadline`.
    fn server_with(close_deadline: Instant) -> Server<TestServerImpl, TestHandler, Channels> {
        let now = Instant::now();

        Server {
            handler: TestHandler::default(),
            pinned: Box::pin(Pinned {
                socket: TestSocket::default(),
                close_sleep: tokio::time::sleep_until(close_deadline),
                ping_sleep: tokio::time::sleep_until(now + PING_TIMEOUT),
            }),
            channels: OwnedChannels::new(Channels::new(), DEFAULT_MAX_CHANNELS),
            closing: false,
            close: None,
            pool: BufPool::new(MAX_CAPACITY),
            outbound: VecDeque::new(),
            outbound_bytes: 0,
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            max_outbound: DEFAULT_MAX_OUTBOUND,
            ping_interval: PING_TIMEOUT,
            close_timeout: CLOSE_TIMEOUT,
            error: String::new(),
            error_payload: Vec::new(),
            error_typed: false,
            last_ping: 0,
            unanswered: 0,
            held: false,
            stalled: false,
            out: VecDeque::new(),
            socket_send: false,
            socket_flush: false,
            pong_pending: false,
            set: JoinSet::new(),
            requests: HashMap::new(),
            hooks: VecDeque::new(),
            hook: None,
            hook_set: JoinSet::new(),
            connected: true,
            format: Format::DEFAULT,
            mode: Mode::DEFAULT,
            failure: None,
            formats: None,
            app: 0,
        }
    }

    /// An elapsed close deadline must wind the connection down once, rather
    /// than being reported by [`Select`] over and over.
    ///
    /// A [`Sleep`] which has elapsed is `Ready` on every poll, so a close
    /// deadline which is left elapsed turns [`Server::run`] into a busy loop
    /// which queues an unbounded number of close frames and never returns.
    #[tokio::test]
    async fn close_deadline_winds_down_once() {
        let mut server = timed_out_server(Duration::from_secs(1));

        server.run().await.unwrap();

        assert_eq!(socket(&mut server).sent, [TestMessage::Close(CLOSE_NORMAL)]);
        assert!(server.out.is_empty());
        assert!(server.closing);
        // The close frame has to reach the wire, not just the sink's buffer.
        assert!(!server.socket_flush);
    }

    /// The close deadline elapsing while the connection is already winding
    /// down must tear it down instead of queueing yet another close frame.
    #[tokio::test]
    async fn close_deadline_while_closing_gives_up() {
        let mut server = timed_out_server(Duration::from_secs(1));

        // The state left behind by a close frame which the socket has not been
        // able to take yet, with the wind-down deadline elapsed on top of it.
        server.closing = true;
        server.close = Some(TestMessage::Close(CLOSE_NORMAL));

        server.run().await.unwrap();

        assert!(socket(&mut server).sent.is_empty());
        assert!(server.close.is_some());
    }

    /// A peer which is gone ends the connection at once, no matter what is still
    /// queued for it, since none of it can be sent.
    ///
    /// A stream which has ended reports `Ready(None)` on every poll, so nothing
    /// here may lean on the close deadline: a loop which keeps polling it never
    /// yields, which is exactly the condition under which the runtime cannot
    /// deliver a timer.
    #[tokio::test]
    async fn ended_stream_ends_the_connection() {
        for write_blocked in [false, true] {
            let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);

            // NB: Something the sink is still holding on to.
            server.socket_flush = true;
            server.push_outbound(response(&server));
            socket(&mut server).ended = true;
            socket(&mut server).write_blocked = write_blocked;

            tokio::time::timeout(Duration::from_secs(5), server.run())
                .await
                .expect("The connection should end")
                .unwrap();

            assert!(socket(&mut server).sent.is_empty());
            assert!(!server.has_output());
            assert_eq!(server.outbound_bytes, 0);
        }
    }

    /// Nothing can be sent to a peer which has closed the connection, so what is
    /// queued for it is dropped rather than failing the connection.
    #[tokio::test]
    async fn peer_closing_drops_queued_output() {
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        server.push_outbound(response(&server));
        server.push_outbound(response(&server));

        push(&mut server, Message::Close);
        push(&mut server, request(Mode::Binary, 1));

        server.run().await.unwrap();
        assert!(socket(&mut server).sent.is_empty());
        assert!(!server.has_output());
        assert!(close_reasons().is_empty());
        assert_eq!(socket(&mut server).incoming.len(), 1);
    }

    /// A close frame is sent once, after what was queued ahead of it, and
    /// nothing the peer sends is acted on after it.
    #[tokio::test]
    async fn a_violation_closes_once() {
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        server.push_outbound(response(&server));

        push(&mut server, request(Mode::Text, 1));
        push(&mut server, request(Mode::Text, 2));
        push(&mut server, request(Mode::Binary, 3));

        server.run().await.unwrap();

        assert_eq!(
            close_reasons(),
            [(
                CLOSE_PROTOCOL_ERROR,
                String::from("Unexpected text message")
            )]
        );

        let sent = &socket(&mut server).sent[..];
        assert!(
            matches!(
                sent,
                [
                    TestMessage::Binary(..),
                    TestMessage::Close(CLOSE_PROTOCOL_ERROR)
                ]
            ),
            "{sent:?}"
        );
        assert!(server.set.is_empty());
        assert_eq!(socket(&mut server).incoming.len(), 2);
    }

    /// Nothing which completes or is broadcast after the connection has begun
    /// to close is queued.
    #[tokio::test]
    async fn nothing_is_queued_while_closing() {
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        server.close(CLOSE_NORMAL, "done");
        server.close(CLOSE_NORMAL, "done again");
        server.push_outbound(response(&server));
        server.handle_ping().unwrap();

        server.run().await.unwrap();
        assert_eq!(socket(&mut server).sent, [TestMessage::Close(CLOSE_NORMAL)]);
        assert_eq!(close_reasons().len(), 1);
    }

    /// A peer which never takes the close frame is given up on once the close
    /// deadline elapses.
    #[tokio::test(start_paused = true)]
    async fn blocked_write_winds_down_on_deadline() {
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        socket(&mut server).write_blocked = true;
        push(&mut server, request(Mode::Text, 1));

        let start = Instant::now();
        server.run().await.unwrap();

        // Nothing could be delivered, which is the honest outcome against a
        // socket which never took the write. Ending at all is what matters.
        assert_eq!(start.elapsed(), CLOSE_TIMEOUT);
        assert!(socket(&mut server).sent.is_empty());
        assert!(server.close.is_some());
    }

    /// A peer cannot hold on to a connection without negotiating, even if it
    /// answers every ping.
    #[tokio::test(start_paused = true)]
    async fn negotiating_is_limited() {
        let window = Duration::from_secs(5);
        let mut server = server_with(Instant::now() + window);
        server.close_timeout = window;
        server.ping_interval = Duration::from_secs(1);
        let start = Instant::now();

        let error = loop {
            let step = Duration::from_millis(500);

            if let Ok(result) = tokio::time::timeout(step, server.negotiate()).await {
                break result.unwrap_err();
            }

            assert!(start.elapsed() <= window, "Still negotiating");

            for data in take_pings(&mut server) {
                push(&mut server, Message::Pong(data));
            }
        };

        assert_eq!(start.elapsed(), window);
        assert!(matches!(error.kind, ErrorKind::NotNegotiated));
        assert_eq!(
            close_reasons(),
            [(CLOSE_NORMAL, String::from("connection timed out"))]
        );
        assert_eq!(sent().last(), Some(&TestMessage::Close(CLOSE_NORMAL)));
    }

    /// The close timeout which limits negotiating starts over once negotiated.
    #[tokio::test(start_paused = true)]
    async fn negotiating_late_does_not_shorten_the_timeout() {
        let window = Duration::from_secs(5);
        let mut server = server_with(Instant::now() + window);
        server.close_timeout = window;

        let step = Duration::from_secs(4);
        assert!(
            tokio::time::timeout(step, server.negotiate())
                .await
                .is_err()
        );

        push(
            &mut server,
            negotiation(Mode::Binary, Some(Format::DEFAULT.mime_type()), &[]),
        );
        server.negotiate().await.unwrap();

        let start = Instant::now();
        server.run().await.unwrap();
        assert_eq!(start.elapsed(), window);
    }

    /// Negotiate a connection with the given timeouts against a peer which says
    /// nothing else.
    async fn connect_timed(
        ping_interval: Duration,
        close_timeout: Duration,
    ) -> Server<TestServerImpl, TestHandler, Channels> {
        let mut socket = TestSocket::default();
        socket.incoming.push_back(negotiation(
            Mode::Binary,
            Some(Format::DEFAULT.mime_type()),
            &encoded(Mode::Binary, &Metadata::new()),
        ));

        let mut server =
            Connect::<TestServerImpl, TestHandler>::new(socket, TestHandler::default())
                .ping_interval(ping_interval)
                .close_timeout(close_timeout)
                .connect()
                .await
                .unwrap();

        self::socket(&mut server).sent.clear();
        server
    }

    #[tokio::test(start_paused = true)]
    async fn custom_close_timeout_closes_the_connection() {
        let window = Duration::from_secs(2);
        let mut server = connect_timed(Duration::from_secs(60), window).await;
        let start = Instant::now();

        server.run().await.unwrap();

        assert_eq!(start.elapsed(), window);
        assert_eq!(socket(&mut server).sent, [TestMessage::Close(CLOSE_NORMAL)]);
    }

    #[tokio::test(start_paused = true)]
    async fn custom_ping_interval_sends_pings() {
        let interval = Duration::from_secs(2);
        let mut server = connect_timed(interval, Duration::from_secs(60)).await;

        let result = tokio::time::timeout(Duration::from_secs(5), server.run()).await;
        assert!(result.is_err(), "The connection should still be up");

        let sent = socket(&mut server).sent.as_slice();
        assert!(matches!(
            sent,
            [TestMessage::Ping(..), TestMessage::Ping(..)]
        ));
    }

    /// A zero ping interval must not starve the rest of the connection, and
    /// an unrepresentable close timeout must not overflow.
    #[tokio::test(start_paused = true)]
    async fn extreme_timeouts_are_bounded() {
        let mut server = connect_timed(Duration::ZERO, Duration::MAX).await;

        let result = tokio::time::timeout(Duration::from_millis(10), server.run()).await;
        assert!(result.is_err(), "The connection should still be up");

        let sent = socket(&mut server).sent.as_slice();
        assert!(!sent.is_empty() && sent.len() <= 10);
    }

    /// A request as a peer would send it.
    fn request(mode: Mode, serial: u32) -> Message {
        message(
            mode,
            serial,
            MessageId::new("Test").unwrap(),
            ChannelId::NONE,
        )
    }

    fn message(mode: Mode, serial: u32, id: MessageId, channel: ChannelId) -> Message {
        let mut out = Vec::new();

        let header = RequestHeader {
            version: VERSION,
            serial,
            id: Some(id),
            channel,
            app: 0,
        };

        format::encode_request_header(mode, &mut out, &header).unwrap();

        match mode {
            Mode::Binary => Message::Binary(Bytes::from(out)),
            Mode::Text => Message::Text(Bytes::from(out)),
        }
    }

    /// A server with `count` requests waiting to be read.
    fn flooded_server(count: u32) -> Server<TestServerImpl, TestHandler, Channels> {
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        let mode = server.mode;

        socket(&mut server)
            .incoming
            .extend((1..=count).map(|serial| request(mode, serial)));

        server
    }

    /// Run the server until it has nothing left to do short of a deadline.
    async fn run_until_idle<H>(server: &mut Server<TestServerImpl, H, Channels>)
    where
        H: Handler,
    {
        let result = tokio::time::timeout(Duration::from_millis(100), server.run()).await;
        assert!(result.is_err(), "The connection should still be up");
    }

    /// Requests which are never answered must stop the server from reading
    /// more of them, or a peer can make it spawn handlers without bound.
    #[tokio::test]
    async fn in_flight_handlers_stop_reading() {
        let mut server = flooded_server(10);
        server.handler.block = true;
        server.max_in_flight = 3;

        run_until_idle(&mut server).await;

        assert_eq!(server.set.len(), 3);
        assert_eq!(socket(&mut server).incoming.len(), 7);
    }

    /// A peer which sends requests but never reads the responses must stop
    /// being read from once enough output is queued for it, or it grows the
    /// server's memory without bound.
    #[tokio::test]
    async fn queued_output_stops_reading() {
        let mut server = flooded_server(10);
        // NB: One request at a time, so that it is the queued output and not
        // the number of handlers which holds the rest back.
        server.max_in_flight = 1;
        server.max_outbound = 1;
        socket(&mut server).write_blocked = true;

        run_until_idle(&mut server).await;

        assert!(server.set.is_empty());
        assert_eq!(server.outbound.len(), 1);
        assert!(server.outbound_bytes > 0);
        assert_eq!(socket(&mut server).incoming.len(), 9);
        assert!(socket(&mut server).sent.is_empty());
    }

    /// Reading resumes once the queued output has been written, so a peer
    /// which keeps up is never stalled by the limits.
    #[tokio::test(start_paused = true)]
    async fn reading_resumes_once_drained() {
        let mut server = flooded_server(10);
        server.max_in_flight = 1;
        server.max_outbound = 1;

        run_until_idle(&mut server).await;

        assert!(server.set.is_empty());
        assert!(server.outbound.is_empty());
        assert_eq!(server.outbound_bytes, 0);
        assert!(socket(&mut server).incoming.is_empty());

        let sent = &socket(&mut server).sent;
        assert_eq!(sent.len(), 10);

        assert!(
            sent.iter()
                .all(|m| matches!(m, TestMessage::Binary(..) | TestMessage::Text(..)))
        );
    }

    /// A peer which sends pings but never reads the pongs must stop being read
    /// from, or the pongs grow the server's memory without bound.
    #[tokio::test(start_paused = true)]
    async fn ping_flood_is_bounded() {
        const PINGS: usize = 100_000;

        fn flood(server: &mut Server<TestServerImpl, TestHandler, Channels>) {
            let socket = socket(server);
            socket.write_blocked = true;
            socket.incoming.extend((0..PINGS).map(|_| Message::Ping));
        }

        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        flood(&mut server);
        run_until_idle(&mut server).await;
        assert!(server.out.is_empty());
        assert_eq!(socket(&mut server).incoming.len(), PINGS - 1);

        // Before the format is negotiated.
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);
        flood(&mut server);
        let result = tokio::time::timeout(Duration::from_millis(100), server.negotiate()).await;
        assert!(result.is_err(), "The connection should still be up");
        assert!(server.out.is_empty());
        assert_eq!(socket(&mut server).incoming.len(), PINGS - 1);
    }

    /// A peer which reads its pongs is not held back by the pings it sends.
    #[tokio::test]
    async fn pings_do_not_stop_reading() {
        let mut server = server_with(Instant::now() + CLOSE_TIMEOUT);

        socket(&mut server)
            .incoming
            .extend((0..10).map(|_| Message::Ping));

        run_until_idle(&mut server).await;
        assert!(socket(&mut server).incoming.is_empty());
        assert!(!server.pong_pending);
    }

    /// Pings do not pile up while the peer is not reading them.
    #[tokio::test(start_paused = true)]
    async fn unsent_pings_do_not_pile_up() {
        let mut server = connect_timed(Duration::from_secs(1), Duration::from_secs(60)).await;
        socket(&mut server).write_blocked = true;
        // NB: The sink reported that it is ready once already.
        server.socket_send = false;

        let result = tokio::time::timeout(Duration::from_secs(10), server.run()).await;
        assert!(result.is_err(), "The connection should still be up");
        assert_eq!(server.out.len(), 1);
    }

    /// Take the pings which have been sent to the peer.
    fn take_pings(server: &mut Server<TestServerImpl, TestHandler, Channels>) -> Vec<Bytes> {
        mem::take(&mut socket(server).sent)
            .into_iter()
            .filter_map(|m| match m {
                TestMessage::Ping(data) => Some(data),
                _ => None,
            })
            .collect()
    }

    /// A peer which answers every ping is kept, even if the round trip is
    /// longer than the interval between them.
    #[tokio::test(start_paused = true)]
    async fn slow_pongs_keep_the_connection() {
        let mut server = connect_timed(Duration::from_secs(1), Duration::from_secs(5)).await;
        let mut late = VecDeque::new();

        for _ in 0..80 {
            let result = tokio::time::timeout(Duration::from_millis(250), server.run()).await;
            assert!(result.is_err(), "Closed: {result:?}");
            let now = Instant::now();

            for data in take_pings(&mut server) {
                late.push_back((now, data));
            }

            while late
                .front()
                .is_some_and(|(at, _)| now - *at >= Duration::from_millis(1500))
            {
                let (_, data) = late.pop_front().unwrap();
                socket(&mut server).incoming.push_back(Message::Pong(data));
            }
        }
    }

    /// Only a pong for a ping which was sent and is yet to be answered keeps
    /// the connection open.
    #[tokio::test(start_paused = true)]
    async fn unrelated_pongs_do_not_keep_the_connection() {
        let window = Duration::from_secs(5);
        let mut server = connect_timed(Duration::from_secs(1), window).await;
        let start = Instant::now();

        let result = tokio::time::timeout(Duration::from_millis(1500), server.run()).await;
        assert!(result.is_err(), "Closed: {result:?}");

        let [ping] = &take_pings(&mut server)[..] else {
            panic!("Expected one ping");
        };

        let next = server.last_ping.wrapping_add(1).to_ne_bytes();

        socket(&mut server).incoming.extend([
            Message::Pong(ping.clone()),
            Message::Pong(ping.clone()),
            Message::Pong(Bytes::copy_from_slice(&next)),
            Message::Pong(Bytes::new()),
            Message::Pong(Bytes::from_static(&[0; 125])),
        ]);

        // The one answer counts from when it is read, and nothing after it.
        let answered = Instant::now();
        let result = tokio::time::timeout(Duration::from_millis(1500), server.run()).await;
        assert!(result.is_err(), "Closed: {result:?}");

        socket(&mut server)
            .incoming
            .push_back(Message::Pong(ping.clone()));

        server.run().await.unwrap();
        assert_eq!(answered.elapsed(), window);
        assert!(start.elapsed() > window);
    }

    /// The server does not see any pongs while its handlers keep it from
    /// reading, which must not count against the peer.
    #[tokio::test(start_paused = true)]
    async fn busy_handlers_hold_the_close_deadline() {
        let window = Duration::from_secs(5);
        let mut server = connect_timed(Duration::from_secs(1), window).await;
        server.handler.block = true;
        server.max_in_flight = 1;

        let mode = server.mode;
        socket(&mut server).incoming.push_back(request(mode, 2));

        let result = tokio::time::timeout(window * 10, server.run()).await;
        assert!(result.is_err(), "Closed: {result:?}");
        assert_eq!(server.set.len(), 1);

        // The whole timeout applies again once the server is reading.
        server.set.abort_all();
        while server.set.join_next().await.is_some() {}

        let start = Instant::now();
        server.run().await.unwrap();
        assert_eq!(start.elapsed(), window);
    }

    /// A peer which does not take anything written to it is not kept, or
    /// everything queued for it would be too.
    #[tokio::test(start_paused = true)]
    async fn unread_output_does_not_hold_the_close_deadline() {
        let window = Duration::from_secs(5);
        let mut server = connect_timed(Duration::from_secs(60), window).await;
        server.max_outbound = 1;
        server.push_outbound(response(&server));
        server.push_outbound(response(&server));
        socket(&mut server).write_blocked = true;
        server.socket_send = false;

        let start = Instant::now();
        server.run().await.unwrap();
        // NB: Held once, closed, and then given up on.
        assert_eq!(start.elapsed(), window * 3);
        assert_eq!(close_reasons().len(), 1);
    }

    /// The ids handed out by every clone of one pool are distinct while held,
    /// and a pool of its own is independent of the global one.
    #[test]
    fn channels_are_distinct_within_a_pool() {
        let pool = Channels::new();
        let other = pool.clone();

        let ids = (0..64)
            .map(|n| if n % 2 == 0 { &pool } else { &other })
            .map(|pool| pool.next().unwrap())
            .collect::<BTreeSet<_>>();

        assert_eq!(ids.len(), 64);
        assert!(!ids.contains(&ChannelId::NONE));

        // NB: The global pool is shared with every test in the binary, so all
        // this can rely on is that its clones agree with one another.
        let a = Channels::global().next().unwrap();
        let b = Channels::global().next().unwrap();
        assert_ne!(a, b);
        Channels::global().free(a);
        Channels::global().free(b);
    }

    fn open<C>(channels: &mut OwnedChannels<C>) -> Result<ChannelId, OpenChannelError>
    where
        C: ChannelAllocator,
    {
        let id = channels.allocate()?;
        channels.opened(id);
        Ok(id)
    }

    fn close<C>(channels: &mut OwnedChannels<C>, id: ChannelId) -> bool
    where
        C: ChannelAllocator,
    {
        if !channels.closing(id) {
            return false;
        }

        channels.free(id);
        true
    }

    /// Only a channel the client was told about can be closed, and only once,
    /// and its id is held until it has been freed.
    #[test]
    fn owned_channels_follow_their_hooks() {
        let pool = Channels::new();
        let mut channels = OwnedChannels::new(pool.clone(), 1);

        let id = channels.allocate().unwrap();
        assert!(!channels.closing(id));

        channels.opened(id);
        assert!(channels.closing(id));
        assert!(!channels.closing(id));
        assert!(pool.lock().free.is_empty());
        assert_eq!(channels.allocate(), Err(OpenChannelError::Limit(1)));

        channels.free(id);
        channels.free(id);
        assert_eq!(pool.lock().free.len(), 1);
        assert_eq!(channels.allocate(), Ok(id));
    }

    /// A connection only frees the ids it holds, so one client cannot put the
    /// live channel of another back into the pool.
    #[test]
    fn owned_channels_only_close_their_own() {
        let pool = Channels::new();
        let mut first = OwnedChannels::new(pool.clone(), DEFAULT_MAX_CHANNELS);
        let mut second = OwnedChannels::new(pool.clone(), DEFAULT_MAX_CHANNELS);

        let a = open(&mut first).unwrap();

        assert!(!close(&mut second, a));
        assert!(!close(&mut second, ChannelId::NONE));
        assert!(!close(&mut second, ChannelId::from_u16(0x1234)));
        assert!(pool.lock().free.is_empty());

        let b = open(&mut second).unwrap();
        assert_ne!(a, b);

        // Closing twice frees once.
        assert!(close(&mut first, a));
        assert!(!close(&mut first, a));
        assert_eq!(pool.lock().free.len(), 1);
    }

    /// Dropping a connection returns every id it still holds, and nothing
    /// else.
    #[test]
    fn owned_channels_free_on_drop() {
        let pool = Channels::new();
        let mut first = OwnedChannels::new(pool.clone(), DEFAULT_MAX_CHANNELS);
        let mut second = OwnedChannels::new(pool.clone(), DEFAULT_MAX_CHANNELS);

        let held = [open(&mut first).unwrap(), open(&mut first).unwrap()];
        let other = open(&mut second).unwrap();

        drop(first);

        let freed = pool
            .lock()
            .free
            .iter()
            .map(|id| ChannelId::from_u16(id.get()))
            .collect::<BTreeSet<_>>();

        assert_eq!(freed, BTreeSet::from(held));

        // The ids are reused, but never the one the other connection holds.
        let reused = [open(&mut second).unwrap(), open(&mut second).unwrap()];
        assert_eq!(BTreeSet::from(reused), BTreeSet::from(held));
        assert!(!reused.contains(&other));
    }

    /// A client which holds as many channels as it may is refused another
    /// until it closes one, which keeps one client from draining a pool
    /// shared with others.
    #[test]
    fn owned_channels_limit() {
        let mut channels = OwnedChannels::new(Channels::new(), 2);

        let a = open(&mut channels).unwrap();
        open(&mut channels).unwrap();
        assert_eq!(open(&mut channels), Err(OpenChannelError::Limit(2)));

        assert!(close(&mut channels, a));
        open(&mut channels).unwrap();

        let mut none = OwnedChannels::new(Channels::new(), 0);
        assert_eq!(open(&mut none), Err(OpenChannelError::Limit(0)));
    }

    /// An allocator which hands out no channel, or one already held, is
    /// refused, and neither id is freed on its behalf.
    #[test]
    fn owned_channels_refuse_a_broken_allocator() {
        #[derive(Default)]
        struct Broken {
            next: std::sync::Mutex<Vec<ChannelId>>,
            freed: std::sync::Mutex<Vec<ChannelId>>,
        }

        impl ChannelAllocator for &Broken {
            fn next(&self) -> Option<ChannelId> {
                self.next.lock().unwrap().pop()
            }

            fn free(&self, channel: ChannelId) {
                self.freed.lock().unwrap().push(channel);
            }
        }

        let one = ChannelId::from_u16(1);
        let broken = Broken::default();
        broken
            .next
            .lock()
            .unwrap()
            .extend([one, ChannelId::NONE, one]);

        let mut channels = OwnedChannels::new(&broken, DEFAULT_MAX_CHANNELS);

        assert_eq!(open(&mut channels), Ok(one));
        assert_eq!(open(&mut channels), Err(OpenChannelError::Exhausted));
        assert_eq!(open(&mut channels), Err(OpenChannelError::Exhausted));
        assert_eq!(open(&mut channels), Err(OpenChannelError::Exhausted));

        drop(channels);
        assert_eq!(*broken.freed.lock().unwrap(), [one]);
    }

    /// A handler which takes its per-connection state from the metadata.
    #[derive(Clone, Default)]
    struct MetaHandler {
        /// The user the connection acts as.
        user: Option<String>,
        /// What to refuse connections with.
        refuse: Option<Refuse>,
        /// The metadata every hook call received.
        connects: Arc<Mutex<Vec<Metadata>>>,
        /// The user every dispatched request saw.
        seen: Arc<Mutex<Vec<Option<String>>>>,
    }

    impl Handler for MetaHandler {
        type Id = TestId;
        type Response = bool;

        async fn connect(&mut self, metadata: &Metadata) -> Result<(), Refuse> {
            self.connects.lock().unwrap().push(metadata.clone());

            if let Some(refuse) = self.refuse.clone() {
                return Err(refuse);
            }

            self.user = metadata.get("user").map(String::from);
            Ok(())
        }

        async fn handle(&self, _: Self::Id, _: &mut Incoming<'_>, _: &mut Outgoing<'_>) -> bool {
            self.seen.lock().unwrap().push(self.user.clone());
            false
        }
    }

    fn user(name: &str) -> Metadata {
        let mut metadata = Metadata::new();
        metadata.insert("user", name);
        metadata
    }

    /// A negotiation as a peer would send it, with optional `$content-type` and
    /// `body` as its raw metadata block.
    fn negotiation(mode: Mode, content_type: Option<&str>, body: &[u8]) -> Message {
        let mut out = Vec::new();

        let header = RequestHeader {
            version: VERSION,
            serial: 1,
            id: Some(protocol::NEGOTIATE),
            channel: ChannelId::NONE,
            app: 0,
        };

        format::encode_request_header(mode, &mut out, &header).unwrap();

        if let Some(content_type) = content_type {
            format::encode_negotiate_metadata(mode, Some(content_type), None, &mut out).unwrap();
        }

        out.extend_from_slice(body);

        match mode {
            Mode::Binary => Message::Binary(Bytes::from(out)),
            Mode::Text => Message::Text(Bytes::from(out)),
        }
    }

    fn encoded(mode: Mode, metadata: &Metadata) -> Vec<u8> {
        let mut out = Vec::new();
        format::encode_metadata(mode, &mut out, metadata).unwrap();
        out
    }

    async fn connect_with<H>(
        handler: H,
        incoming: impl IntoIterator<Item = Message>,
    ) -> Result<Server<TestServerImpl, H, Channels>, Error>
    where
        H: Handler,
    {
        let mut socket = TestSocket::default();
        socket.incoming.extend(incoming);
        let connect = Connect::<TestServerImpl, H>::new(socket, handler);

        tokio::time::timeout(Duration::from_secs(5), connect.connect())
            .await
            .expect("Negotiation should not hang")
    }

    fn sent() -> Vec<TestMessage> {
        SENT.with(|sent| sent.borrow().clone())
    }

    fn close_reasons() -> Vec<(u16, String)> {
        CLOSE_REASONS.with(|reasons| reasons.borrow().clone())
    }

    /// The hook receives the metadata in both modes.
    #[tokio::test]
    async fn connect_hook_receives_metadata() {
        for (mode, format) in [(Mode::Binary, Format::DEFAULT), (Mode::Text, Format::Json)] {
            // NB: Text mode needs a format this may have been built without.
            if !format::is_supported(format) {
                continue;
            }

            let handler = MetaHandler::default();
            let connects = handler.connects.clone();
            let metadata = user("alice");

            let message = negotiation(mode, Some(format.mime_type()), &encoded(mode, &metadata));
            let server = connect_with(handler, [message]).await.unwrap();

            assert_eq!(server.mode(), mode);
            assert_eq!(server.format(), format);
            assert_eq!(*connects.lock().unwrap(), [metadata]);

            // NB: No user metadata states no metadata.
            let handler = MetaHandler::default();
            let connects = handler.connects.clone();
            let message = negotiation(mode, Some(format.mime_type()), &[]);
            connect_with(handler, [message]).await.unwrap();
            assert_eq!(*connects.lock().unwrap(), [Metadata::new()]);
        }
    }

    /// The hook replaces handler state before any request is dispatched, even
    /// one the client sent right behind the negotiation.
    #[tokio::test]
    async fn connect_hook_replaces_state_before_dispatch() {
        let handler = MetaHandler {
            user: Some(String::from("admin")),
            ..MetaHandler::default()
        };

        let seen = handler.seen.clone();
        let mode = Mode::Binary;

        let incoming = [
            negotiation(
                mode,
                Some(Format::DEFAULT.mime_type()),
                &encoded(mode, &user("alice")),
            ),
            request(mode, 2),
        ];

        let mut server = connect_with(handler, incoming).await.unwrap();
        assert_eq!(server.handler().user.as_deref(), Some("alice"));
        assert!(seen.lock().unwrap().is_empty());

        let result = tokio::time::timeout(Duration::from_millis(100), server.run()).await;
        assert!(result.is_err(), "The connection should still be up");
        assert_eq!(*seen.lock().unwrap(), [Some(String::from("alice"))]);
    }

    /// The hook runs before the reply which settles on the default format,
    /// so a refusal is all the client sees after the hello.
    #[tokio::test]
    async fn connect_hook_runs_before_format_fallback() {
        let mode = Mode::Binary;
        let body = encoded(mode, &user("alice"));

        let handler = MetaHandler::default();
        let connects = handler.connects.clone();
        let server = connect_with(
            handler,
            [negotiation(mode, Some("application/x-unknown"), &body)],
        )
        .await
        .unwrap();

        assert_eq!(server.format(), Format::DEFAULT);
        assert_eq!(connects.lock().unwrap().len(), 1);
        drop(server);

        let before = sent().len();

        let handler = MetaHandler {
            refuse: Some(Refuse::new("No")),
            ..MetaHandler::default()
        };

        let connects = handler.connects.clone();
        let error = connect_with(
            handler,
            [negotiation(mode, Some("application/x-unknown"), &body)],
        )
        .await
        .err()
        .expect("A refused connection yields no server");

        assert!(error.is_refused());
        assert_eq!(connects.lock().unwrap().len(), 1);

        // NB: The negotiation is already waiting when the hello is queued, so
        // the two frames may go out in either order here.
        let mut sent = sent()[before..].to_vec();
        sent.sort_by_key(|m| matches!(m, TestMessage::Close(..)));

        let [TestMessage::Binary(..), TestMessage::Close(Refuse::CODE)] = &sent[..] else {
            panic!("Expected only the hello and the close frame, got {sent:?}");
        };
    }

    /// A refusal sends its close frame, fails `connect` and dispatches
    /// nothing.
    #[tokio::test]
    async fn connect_hook_refusal_closes() {
        let handler = MetaHandler {
            refuse: Some(Refuse::with_code(4401, "Impersonation has ended")),
            ..MetaHandler::default()
        };

        let seen = handler.seen.clone();
        let mode = Mode::Binary;

        let incoming = [
            negotiation(
                mode,
                Some(Format::DEFAULT.mime_type()),
                &encoded(mode, &user("alice")),
            ),
            request(mode, 2),
        ];

        let error = connect_with(handler, incoming)
            .await
            .err()
            .expect("A refused connection yields no server");

        assert!(error.is_refused());
        assert!(!error.is_incompatible());
        assert_eq!(
            close_reasons(),
            [(4401, String::from("Impersonation has ended"))]
        );
        assert!(sent().contains(&TestMessage::Close(4401)));
        assert!(seen.lock().unwrap().is_empty());
    }

    /// A message stating the given protocol version.
    fn versioned(mode: Mode, version: u32, id: MessageId) -> Message {
        let mut out = Vec::new();

        let header = RequestHeader {
            version,
            serial: 1,
            id: Some(id),
            channel: ChannelId::NONE,
            app: 0,
        };

        format::encode_request_header(mode, &mut out, &header).unwrap();

        match mode {
            Mode::Binary => Message::Binary(Bytes::from(out)),
            Mode::Text => Message::Text(Bytes::from(out)),
        }
    }

    #[tokio::test]
    async fn other_protocol_version_is_incompatible() {
        for mode in [Mode::Binary, Mode::Text] {
            let message = versioned(mode, 3, protocol::NEGOTIATE);
            let error = connect_with(MetaHandler::default(), [message])
                .await
                .err()
                .expect("Another protocol version yields no server");

            assert!(error.is_incompatible(), "{mode}: {error}");
            assert_eq!(error.unsupported_version(), Some(3), "{mode}: {error}");
        }
    }

    #[tokio::test]
    async fn other_protocol_version_after_negotiation_is_incompatible() {
        let mode = Mode::Binary;

        let incoming = [
            negotiation(mode, Some(Format::DEFAULT.mime_type()), &[]),
            versioned(mode, 3, protocol::NEGOTIATE),
        ];

        let mut server = connect_with(MetaHandler::default(), incoming)
            .await
            .unwrap();

        let error = tokio::time::timeout(Duration::from_secs(5), server.run())
            .await
            .expect("Another protocol version should end the connection")
            .expect_err("Another protocol version is an error");

        assert!(error.is_incompatible(), "{error}");
        assert_eq!(error.unsupported_version(), Some(3), "{error}");
    }

    #[tokio::test]
    async fn unstated_protocol_version_is_not_incompatible() {
        for mode in [Mode::Binary, Mode::Text] {
            let message = versioned(mode, 0, protocol::NEGOTIATE);
            let error = connect_with(MetaHandler::default(), [message])
                .await
                .err()
                .expect("An unstated protocol version yields no server");

            assert!(!error.is_incompatible(), "{mode}: {error}");
            assert_eq!(error.unsupported_version(), None, "{mode}: {error}");
        }
    }

    /// Invalid metadata closes with a protocol error and never reaches the
    /// hook.
    #[tokio::test]
    async fn invalid_metadata_closes() {
        for (mode, body) in [
            (Mode::Binary, &b"\x03BAD\x01\x00v"[..]),
            (Mode::Text, &b"BAD: v\n"[..]),
        ] {
            CLOSE_REASONS.with(|reasons| reasons.borrow_mut().clear());

            let handler = MetaHandler::default();
            let connects = handler.connects.clone();

            let error = connect_with(
                handler,
                [negotiation(mode, Some(Format::Json.mime_type()), body)],
            )
            .await
            .err()
            .expect("Invalid metadata yields no server");

            assert!(!error.is_refused());
            assert!(
                error.to_string().contains("invalid connection metadata"),
                "{error}"
            );
            assert_eq!(
                close_reasons(),
                [(CLOSE_PROTOCOL_ERROR, String::from("Invalid metadata"))]
            );
            assert!(connects.lock().unwrap().is_empty());
        }
    }

    /// `Or` calls both hooks in order and the first refusal wins.
    #[tokio::test]
    async fn or_forwards_connect() {
        let metadata = user("alice");

        let mut or = Or::new(MetaHandler::default(), MetaHandler::default());
        assert_eq!(or.connect(&metadata).await, Ok(()));
        assert_eq!(or.first().user.as_deref(), Some("alice"));
        assert_eq!(or.second().user.as_deref(), Some("alice"));

        let first = MetaHandler {
            refuse: Some(Refuse::with_code(4001, "first")),
            ..MetaHandler::default()
        };

        let second = MetaHandler {
            refuse: Some(Refuse::with_code(4002, "second")),
            ..MetaHandler::default()
        };

        let mut or = Or::new(first.clone(), second.clone());
        assert_eq!(
            or.connect(&metadata).await,
            Err(Refuse::with_code(4001, "first"))
        );
        assert_eq!(first.connects.lock().unwrap().len(), 1);
        assert!(second.connects.lock().unwrap().is_empty());

        let mut or = Or::new(MetaHandler::default(), second.clone());
        assert_eq!(
            or.connect(&metadata).await,
            Err(Refuse::with_code(4002, "second"))
        );
        assert_eq!(or.first().user.as_deref(), Some("alice"));
        assert_eq!(second.connects.lock().unwrap().len(), 1);
    }

    #[test]
    fn refuse_codes() {
        assert_eq!(Refuse::new("x").code(), 4000);
        assert_eq!(Refuse::with_code(4000, "x").code(), 4000);
        assert_eq!(Refuse::with_code(4999, "x").code(), 4999);
    }

    #[test]
    #[should_panic = "outside of 4000..=4999"]
    fn refuse_code_below_range() {
        Refuse::with_code(3999, "x");
    }

    #[test]
    #[should_panic = "outside of 4000..=4999"]
    fn refuse_code_above_range() {
        Refuse::with_code(5000, "x");
    }

    #[test]
    fn refuse_reason_is_truncated() {
        let reason = "a".repeat(200);
        assert_eq!(Refuse::new(&reason).reason(), &reason[..123]);

        // NB: Two byte characters, so 123 bytes falls inside one.
        let reason = "é".repeat(100);
        assert_eq!(Refuse::new(&reason).reason(), "é".repeat(61));

        assert_eq!(Refuse::new("short").reason(), "short");
    }

    /// A handler which panics fails its own request, and neither the
    /// connection nor the other requests on it.
    #[tokio::test(start_paused = true)]
    async fn a_panicking_handler_fails_its_request() {
        let mut server = connect_timed(PING_TIMEOUT, CLOSE_TIMEOUT).await;

        server.handler.block = true;
        push(&mut server, request(Mode::Binary, 2));
        run_for(&mut server, Duration::from_millis(100)).await;

        server.handler.block = false;
        server.handler.panics = true;
        push(&mut server, request(Mode::Binary, 3));
        run_for(&mut server, Duration::from_millis(100)).await;

        let [response] = &take_responses(&mut server)[..] else {
            panic!("Expected an answer");
        };

        assert_eq!(response.serial, 3);
        assert_eq!(response.error, ResponseHeader::ERROR_MESSAGE);
        assert!(close_reasons().is_empty());
        assert_eq!(server.set.len(), 1);
        assert_eq!(server.requests.len(), 1);
    }

    /// A handler whose channel hooks take a while.
    #[derive(Clone, Default)]
    struct HookHandler {
        delay: Duration,
        panics: bool,
        log: Arc<Mutex<Vec<(&'static str, ChannelId)>>>,
    }

    impl HookHandler {
        async fn hook(&self, before: &'static str, after: &'static str, channel: ChannelId) {
            self.log.lock().unwrap().push((before, channel));
            tokio::time::sleep(self.delay).await;
            assert!(!self.panics, "The hook panics");
            self.log.lock().unwrap().push((after, channel));
        }
    }

    impl Handler for HookHandler {
        type Id = TestId;
        type Response = bool;

        async fn open_channel(&self, channel: ChannelId) {
            self.hook("opening", "opened", channel).await;
        }

        async fn close_channel(&self, channel: ChannelId) {
            self.hook("closing", "closed", channel).await;
        }

        async fn handle(&self, _: Self::Id, _: &mut Incoming<'_>, _: &mut Outgoing<'_>) -> bool {
            false
        }
    }

    type HookServer = Server<TestServerImpl, HookHandler, Channels>;

    /// A server with a pool of its own, whose channel hooks take `delay`.
    async fn hook_server(delay: Duration) -> (HookServer, Channels) {
        let handler = HookHandler {
            delay,
            ..HookHandler::default()
        };

        let negotiation = negotiation(Mode::Binary, Some(Format::DEFAULT.mime_type()), &[]);
        let mut server = connect_with(handler, [negotiation]).await.unwrap();
        let pool = Channels::new();
        server.channels = OwnedChannels::new(pool.clone(), DEFAULT_MAX_CHANNELS);
        socket(&mut server).sent.clear();
        (server, pool)
    }

    fn push<H>(server: &mut Server<TestServerImpl, H, Channels>, message: Message)
    where
        H: Handler,
    {
        socket(server).incoming.push_back(message);
    }

    fn connect_message(serial: u32) -> Message {
        message(Mode::Binary, serial, protocol::CONNECT, ChannelId::NONE)
    }

    fn disconnect_message(channel: ChannelId) -> Message {
        message(Mode::Binary, 100, protocol::DISCONNECT, channel)
    }

    /// Take the headers of the responses which have been sent to the peer.
    fn take_responses<H>(server: &mut Server<TestServerImpl, H, Channels>) -> Vec<ResponseHeader>
    where
        H: Handler,
    {
        mem::take(&mut socket(server).sent)
            .into_iter()
            .filter_map(|m| match m {
                TestMessage::Binary(data) => {
                    Some(format::decode_response_header(Mode::Binary, &data, &mut 0).unwrap())
                }
                _ => None,
            })
            .collect()
    }

    /// Run the server for `duration` and cancel it.
    async fn run_for<H>(server: &mut Server<TestServerImpl, H, Channels>, duration: Duration)
    where
        H: Handler,
    {
        let result = tokio::time::timeout(duration, server.run()).await;
        assert!(result.is_err(), "Closed: {result:?}");
    }

    /// Open a channel and return its id.
    async fn open_channel(server: &mut HookServer) -> ChannelId {
        push(server, connect_message(1));
        run_for(server, Duration::from_millis(100)).await;

        let [response] = &take_responses(server)[..] else {
            panic!("Expected one response");
        };

        assert_eq!((response.serial, response.error), (1, 0));
        server.handler.log.lock().unwrap().clear();
        response.channel
    }

    /// The server is run in a `select!`, so it is cancelled all the time. That
    /// must not lose the answer to a client which opens a channel, or the rest
    /// of the hook.
    #[tokio::test(start_paused = true)]
    async fn cancelling_keeps_a_channel_which_is_opening() {
        let (mut server, _) = hook_server(Duration::from_millis(50)).await;

        push(&mut server, connect_message(2));
        run_for(&mut server, Duration::from_millis(10)).await;
        assert!(take_responses(&mut server).is_empty());

        // NB: The rest of the connection is driven while the hook waits.
        push(&mut server, request(Mode::Binary, 3));
        run_for(&mut server, Duration::from_millis(10)).await;
        assert_eq!(take_responses(&mut server)[0].serial, 3);

        run_for(&mut server, Duration::from_millis(300)).await;

        let [response] = &take_responses(&mut server)[..] else {
            panic!("Expected an answer");
        };

        assert_eq!((response.serial, response.error), (2, 0));
        assert_eq!(
            *server.handler.log.lock().unwrap(),
            [("opening", response.channel), ("opened", response.channel)]
        );
    }

    /// The id of a channel which is closing cannot be handed out again before
    /// its hook is done, which cancelling must not cut short.
    #[tokio::test(start_paused = true)]
    async fn cancelling_keeps_a_channel_which_is_closing() {
        let (mut server, pool) = hook_server(Duration::from_millis(50)).await;
        let channel = open_channel(&mut server).await;

        push(&mut server, disconnect_message(channel));
        run_for(&mut server, Duration::from_millis(10)).await;
        assert_eq!(*server.handler.log.lock().unwrap(), [("closing", channel)]);
        assert!(pool.lock().free.is_empty());

        run_for(&mut server, Duration::from_millis(300)).await;
        assert_eq!(
            *server.handler.log.lock().unwrap(),
            [("closing", channel), ("closed", channel)]
        );
        assert_eq!(pool.lock().free.len(), 1);
    }

    /// Hooks run one at a time and in order, so a client which is at its limit
    /// can close one channel and open another right behind it.
    #[tokio::test(start_paused = true)]
    async fn channel_hooks_run_in_order() {
        let (mut server, _) = hook_server(Duration::from_millis(50)).await;
        server.channels.max = 1;
        let channel = open_channel(&mut server).await;

        push(&mut server, disconnect_message(channel));
        push(&mut server, connect_message(2));
        push(&mut server, connect_message(3));
        run_for(&mut server, Duration::from_millis(500)).await;

        let responses = take_responses(&mut server);
        let [opened, refused] = &responses[..] else {
            panic!("Expected two responses, got {}", responses.len());
        };

        assert_eq!((opened.serial, opened.error), (2, 0));
        assert_eq!(refused.serial, 3);
        assert_eq!(refused.error, ResponseHeader::ERROR_MESSAGE);
        assert_eq!(
            *server.handler.log.lock().unwrap(),
            [
                ("closing", channel),
                ("closed", channel),
                ("opening", opened.channel),
                ("opened", opened.channel)
            ]
        );
    }

    /// A client which closes its channel and leaves must not cut the hook
    /// short, but one which never completes cannot keep the connection.
    #[tokio::test(start_paused = true)]
    async fn channel_hooks_complete_before_run_returns() {
        for (delay, completes) in [(Duration::from_secs(5), true), (Duration::MAX, false)] {
            let (mut server, _) = hook_server(Duration::ZERO).await;
            let channel = open_channel(&mut server).await;
            server.handler.delay = delay;

            push(&mut server, disconnect_message(channel));
            socket(&mut server).ended = true;

            let start = Instant::now();
            server.run().await.unwrap();

            let elapsed = if completes { delay } else { CLOSE_TIMEOUT };
            assert_eq!(start.elapsed(), elapsed);

            let mut expected = Vec::from([("closing", channel)]);
            expected.extend(completes.then_some(("closed", channel)));
            assert_eq!(*server.handler.log.lock().unwrap(), expected);
        }
    }

    /// A hook which panics fails what it was called for and nothing else.
    #[tokio::test(start_paused = true)]
    async fn channel_hooks_which_panic() {
        let (mut server, pool) = hook_server(Duration::ZERO).await;
        let channel = open_channel(&mut server).await;
        server.handler.panics = true;

        push(&mut server, connect_message(2));
        run_for(&mut server, Duration::from_millis(100)).await;

        let [response] = &take_responses(&mut server)[..] else {
            panic!("Expected an answer");
        };

        assert_eq!(response.serial, 2);
        assert_eq!(response.error, ResponseHeader::ERROR_MESSAGE);
        assert_eq!(pool.lock().free.len(), 1);

        push(&mut server, disconnect_message(channel));
        run_for(&mut server, Duration::from_millis(100)).await;
        assert!(take_responses(&mut server).is_empty());
        assert_eq!(pool.lock().free.len(), 2);
        assert!(server.channels.held.is_empty());
    }
}
