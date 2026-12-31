//! The wire protocol spoken by clients and servers.
//!
//! This is specific to the version of this crate which is used by either peer.
//! The definitions in [`api`][crate::api] do not depend on it, so the protocol
//! can change without having to change crates which define an API.
//!
//! # Wire format
//!
//! Every websocket message consists of a fixed *envelope* followed by an
//! optional *body*:
//!
//! ```text
//! +--------------------------+--------------------------------+
//! | envelope (Mode)          | body (negotiated MIME type)    |
//! +--------------------------+--------------------------------+
//! ```
//!
//! The envelope is a block of *headers*: a [`RequestHeader`] for messages sent
//! by the client and a [`ResponseHeader`] for messages sent by the server. How
//! it is spelled is decided by the [`Mode`] the socket runs in and never
//! changes with the negotiated body format. This is what makes the body format
//! negotiable at all, since both peers can always read the envelope regardless
//! of what they have agreed on for bodies.
//!
//! After negotiation, every message body on the connection is encoded with the
//! MIME type negotiated during [`NEGOTIATE`]. Messages with no body
//! simply end immediately after the envelope.
//!
//! # The protocol version
//!
//! Every envelope states the version of the wire protocol it was written
//! against in its `version` header, and a peer refuses an envelope which states
//! anything other than [`VERSION`]. The very first message each side sees
//! carries it — [`SERVER_HELLO`] for the client and
//! [`NEGOTIATE`] for the server — so a session between peers which
//! do not speak the same protocol is rejected before either of them has acted
//! on anything the other said.
//!
//! A client which finds that the server speaks another version closes the
//! connection and reports it as an unsupported version, with both versions. It
//! does not reconnect, since that reaches the same server. A page usually
//! responds by reloading. A page built on protocol version 3 or earlier does
//! not learn this, and keeps reconnecting until it is reloaded by hand.
//!
//! A server refuses a client which speaks another version with a close frame,
//! and fails with an error for which [`ws::Error::is_incompatible`] holds and
//! [`ws::Error::unsupported_version`] is the version the client stated. Neither
//! is the case for a message which states no version at all, which is
//! malformed.
//!
//! This is what a header being unknown is measured against. A version bump is
//! the deliberate way to change what the envelope may contain, so an unknown
//! header arriving under a version we do accept means something has gone wrong
//! that neither peer planned for, which is why it is refused outright rather
//! than skipped.
//!
//! # Headers
//!
//! Every header carries either an unsigned integer or a [`MessageId`] and is
//! addressed by a name. An absent integer header reads as zero and an absent
//! [`MessageId`] header reads as `None`, and headers may arrive in any order,
//! so a message which has no use for a header simply does not write one.
//!
//! Both spellings are *self-delimiting*: a reader can find the end of a header
//! it has never seen without understanding what it means. That is deliberate,
//! and it is what makes the next rule possible.
//!
//! **A header which this build does not know about is refused.** It is read,
//! stepped over so that the position of everything after it is still known, and
//! then reported as an error which tears the connection down. A peer writing a
//! header we have never seen is a peer speaking a protocol we do not have, and
//! acting on the part of the message we happen to recognize would mean acting
//! on a message we have not actually understood.
//!
//! A version which does not match is reported ahead of an unknown header, since
//! the version is what explains the header.
//!
//! # The binary envelope
//!
//! In [`Mode::Binary`] each header is a tag byte followed by its value, and a
//! tag byte of zero ends the block:
//!
//! ```text
//! +-----+---------------------+     +-----+
//! | tag | value (1/2/4/bytes) | ... |  0  |
//! +-----+---------------------+     +-----+
//! ```
//!
//! The low six bits of the tag are the header's id, which is never zero. The
//! top two bits say how the value is encoded:
//!
//! * `0` - one byte unsigned integer
//! * `1` - two byte little endian unsigned integer
//! * `2` - four byte little endian unsigned integer
//! * `3` - one byte length followed by that many UTF-8 bytes
//!
//! This is what lets an unknown header be stepped over. An integer value is
//! written in the narrowest of classes `0..=2` which holds it, so a small value
//! costs no more than it has to.
//!
//! # The text envelope
//!
//! In [`Mode::Text`] the envelope is instead a block of `<key>: <value>` lines
//! terminated by an empty line, carried in a text frame:
//!
//! ```text
//! version: 4
//! serial: 1
//! id: Hello
//! channel: 0
//! app: 0
//!
//! {"message":"Hello!"}
//! ```
//!
//! Every header is written, in the order it is declared, with integer values in
//! decimal and [`MessageId`] values verbatim (empty when absent). Being
//! explicit is worth more than being terse in a spelling meant to be read by
//! people, so a header which is zero or absent is written out too.
//!
//! Nothing about the message is otherwise different, which means the mode only
//! decides how the frame is *spelled*. Since a text frame has to be valid UTF-8
//! in its entirety the body has to be human readable too, so [`Mode::Text`]
//! requires a human-readable body format such as `application/json`.
//!
//! # Negotiating the mode
//!
//! Unlike the format, the mode is never carried in a field. The frame type
//! *is* the mode, so a peer can always tell which envelope it is looking at,
//! and a message can be read before anything has been agreed on.
//!
//! A client sends its [`NEGOTIATE`] request in the mode it wants,
//! and the server replies in the mode it settled on. A server which is asked
//! for [`Mode::Text`] together with a format it cannot carry that way settles
//! on [`Mode::DEFAULT`], exactly like it does for a format it does not support.
//! The client adopts whichever mode the reply arrived in, and the mode is then
//! fixed for the lifetime of the connection.
//!
//! The one message which precedes all of this is
//! [`SERVER_HELLO`], which is always sent in [`Mode::DEFAULT`] since
//! the server has not heard from the client yet.
//!
//! # Negotiating the format
//!
//! Body formats are identified by MIME type (for example `application/json` or
//! `application/vnd.musli.wire`) and negotiated once per connection via the
//! reserved [`Metadata::CONTENT_TYPE`] (`$content-type`) entry in the
//! [`NEGOTIATE`] metadata block. The exchange is:
//!
//! 1. The server sends [`SERVER_HELLO`] as soon as the connection is
//!    established. This carries no body.
//! 2. The client responds with a [`NEGOTIATE`] request whose body is
//!    a [connection metadata] block carrying `$content-type` (when requesting a
//!    specific MIME type) alongside any application [`Metadata`].
//! 3. The server checks the protocol and [application versions], strips
//!    protocol entries, and passes the application metadata to
//!    [`ws::Handler::connect`], which may refuse the connection. If accepted
//!    and the server supports the requested MIME type in the requested
//!    [`Mode`], it records it for the connection and replies with a response
//!    echoing `$content-type` (or an empty body when confirming the requested
//!    type). If it does not support it, it replies with an error encoded in its
//!    default format listing what it does support, and the connection settles
//!    on the default format (`application/vnd.musli.wire`).
//!
//! Both peers are forced through this before anything else can happen:
//!
//! * A client only reports itself as connected once step 3 has resolved.
//! * A server has no way to write a message until then either, since
//!   [`ws::Connect::connect`] is what produces the [`ws::Server`] which can, and
//!   it does not resolve until step 3 has been flushed. Any other message
//!   arriving in place of step 2 is a protocol violation which closes the
//!   connection.
//!
//! Together this guarantees that every request, response, error and broadcast
//! on the connection is encoded with a MIME type both peers understand. The
//! format is fixed for the lifetime of a connection, so a second negotiation is
//! refused — a client which wants a different one reconnects.
//!
//! Since built-in formats are gated behind [features], a server may genuinely
//! be unable to speak a format a client asks for, which is why step 3 can fail.
//!
//! # Application versions
//!
//! [`VERSION`] only covers the envelope. The requests and broadcasts an
//! application defines with [`define!`] are its own protocol, and a page which
//! was loaded before the server was upgraded keeps speaking the old one for as
//! long as it stays open. An upgrade safe format such as
//! `application/vnd.musli.wire` tolerates added and missing fields, but not
//! every change is like that.
//!
//! To find out, both peers can state an *application version* in the
//! handshake: a number the application bumps whenever its API changes in a
//! way an older peer cannot cope with, kept in a crate both sides depend on.
//! The server states it with [`ws::Connect::app_version`] and a client with
//! `ServiceBuilder::app_version`, in [`web`] or in [`client`].
//!
//! 1. The server states its version in the `app` header of
//!    [`SERVER_HELLO`].
//! 2. The client compares it with its own. It always sends its
//!    [`NEGOTIATE`] request, stating its own version in the same
//!    header, so that the server can tell why it goes away.
//! 3. If the two differ the client closes the connection and reports it as
//!    incompatible, with both versions, instead of opening it. It does not
//!    reconnect, since that reaches the same server. A page usually responds
//!    by reloading, which fetches the page the server is built with. If the
//!    protocol differs as well, that is what it reports instead, see [the
//!    protocol version](#the-protocol-version).
//! 4. A server which is negotiated with by a client stating another version
//!    refuses it with a close frame, and [`ws::Connect::connect`] fails with an
//!    error for which [`ws::Error::is_incompatible`] holds.
//!
//! Zero means that no version is stated, and is what both sides default to.
//! Versions are only compared when both peers state one, so a peer which does
//! not opt in behaves exactly as it would without this, whatever the other
//! one does. Every other message leaves the header at zero, which a binary
//! envelope does not write at all.
//!
//! [`web`]: <https://docs.rs/musli-net/latest/musli_net/web/>
//! [`client`]: <https://docs.rs/musli-net/latest/musli_net/client/>
//! [`ws::Connect::app_version`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.Connect.html#method.app_version>
//! [`ws::Error::is_incompatible`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.Error.html#method.is_incompatible>
//! [`ws::Error::unsupported_version`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.Error.html#method.unsupported_version>
//!
//! # Connection metadata
//!
//! The body of a [`NEGOTIATE`] request is a block of named string
//! values carrying optional `$`-prefixed protocol entries (such as
//! [`Metadata::CONTENT_TYPE`]) and the application [`Metadata`] the client
//! states for this connection, such as a credential. A request without a body
//! states none. The block is not encoded with the negotiated body format but
//! spelled by the [`Mode`] like the envelope, so the server can read it before
//! any format has been agreed.
//!
//! In [`Mode::Binary`] the block is entries until the end of the frame, each a
//! one byte name length, the name, a two byte little endian value length and
//! the value:
//!
//! ```text
//! +----------+------+-----------------+-------+
//! | name_len | name | value_len (u16) | value | ...
//! +----------+------+-----------------+-------+
//! ```
//!
//! In [`Mode::Text`] it is one `<name>: <value>` line per entry after the
//! envelope's empty line, each ended by `\n`. The value is everything after
//! the first `": "`:
//!
//! ```text
//! version: 4
//! serial: 1
//! id: $negotiate
//! channel: 0
//! app: 0
//!
//! $content-type: application/json
//! session: abc
//! ```
//!
//! An application name is 1 to 255 bytes of `a-z`, `0-9`, `.`, `_` and `-`,
//! and a value is UTF-8 without control characters of at most 65535 bytes.
//! Names starting with `$` are reserved for protocol negotiation entries and
//! are stripped before application metadata is handed to
//! [`ws::Handler::connect`]. Unknown `$`-prefixed names are refused as a
//! protocol error. Application names are unique, and the application metadata
//! holds at most 64 entries and 16 KiB, counting three bytes per entry on top
//! of its name and value. A server which reads a block breaking any of this
//! closes the connection with a protocol error.
//!
//! The server passes the metadata to [`ws::Handler::connect`] before it replies
//! to the negotiation. The handler can set up its per-connection state from
//! it, or refuse the connection, which closes it with a code in `4000..=4999`
//! and a reason, see [`ws::Refuse`].
//!
//! A client states its metadata with `ServiceBuilder::metadata`, in [`web`] or
//! in [`client`], as a closure which is called for every negotiation, so a
//! reconnect states what holds then. A refusal is reported as
//! `State::Refused` with the code and reason, and the client does not
//! reconnect, since stating the same metadata again would be refused again.
//!
//! [`ws::Handler::connect`]: <https://docs.rs/musli-net/latest/musli_net/ws/trait.Handler.html#method.connect>
//! [`ws::Refuse`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.Refuse.html>
//!
//! # Error responses
//!
//! A request which fails is answered with a response whose `error` header is
//! non-zero, and whose body is encoded with the format the connection
//! negotiated (or the default format when negotiation itself fails):
//!
//! * [`ResponseHeader::ERROR_MESSAGE`] - the body is an [`ErrorMessage`], which
//!   carries a human readable message and nothing else. This is what the server
//!   sends when it fails a request on its own, such as one it does not support,
//!   and for a handler error which is plain text.
//! * [`ResponseHeader::TYPED_ERROR_MESSAGE`] - the body is an [`ErrorMessage`]
//!   followed by a second value, the *payload*, which is the error the handler
//!   returned encoded the same way a response body would be. The message is
//!   still there so that a client which does not know the type of the payload
//!   can show something.
//!
//! Any other non-zero value is an error the client has no message for, which
//! it reports as an unsupported request (or broadcast).
//!
//! On the server a handler opts into the typed form by failing with a
//! [`ws::TypedError`]. A client reads the payload back with
//! `web::Error::server_error` or `client::Error::server_error`.
//!
//! [features]: <https://docs.rs/musli-net/latest/musli_net/#features>
//! [connection metadata]: #connection-metadata
//! [application versions]: #application-versions
//! [`ws::Connect::connect`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.Connect.html#method.connect>
//! [`ws::TypedError`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.TypedError.html>
//! [`ws::Server`]: <https://docs.rs/musli-net/latest/musli_net/ws/struct.Server.html>
//! [`define!`]: crate::api::define

use core::fmt;
use core::str::FromStr;
use core::sync::atomic::{AtomicU16, Ordering};

use musli::{Decode, Encode};

use crate::api::MessageId;

/// Construct a control id, which fails to compile if it is invalid.
const fn control(id: &str) -> MessageId {
    match MessageId::new(id) {
        Some(id) => id,
        None => panic!("invalid message id"),
    }
}

/// A connect of a channel.
pub const CONNECT: MessageId = control("$connect");

/// A clean disconnect of a channel.
pub const DISCONNECT: MessageId = control("$disconnect");

/// The first message the server sends to indicate that a connection is open.
pub const SERVER_HELLO: MessageId = control("$hello");

/// A request from the client to negotiate the connection's body format and
/// state connection metadata.
///
/// See the [negotiation protocol] for how this is used.
///
/// [negotiation protocol]: crate::protocol#negotiating-the-format
pub const NEGOTIATE: MessageId = control("$negotiate");

/// The message id reserved for empty packets.
pub const EMPTY: MessageId = control("$empty");

/// The version of the wire protocol this build speaks.
///
/// It is stated by every envelope and checked by every peer, see [the protocol
/// version]. A peer which states anything else is refused, since there is no
/// way to know which parts of what it said still mean what they used to.
///
/// [the protocol version]: crate::protocol#the-protocol-version
///
/// # History
///
/// * `4` - named [`MessageId`] headers carried as length-prefixed UTF-8 in
///   binary envelopes and verbatim in text envelopes, numeric response error
///   codes, and MIME-type format negotiation via [`Metadata::CONTENT_TYPE`].
/// * `3` - a [`NEGOTIATE`] request may carry [connection metadata].
/// * `2` - a request may fail with a typed error, see [error responses], and
///   the handshake carries an [application version].
/// * `1` - the first versioned protocol.
///
/// [error responses]: crate::protocol#error-responses
/// [application version]: crate::protocol#application-versions
/// [connection metadata]: crate::protocol#connection-metadata
///
/// # Examples
///
/// ```
/// use musli_net::protocol::VERSION;
///
/// assert_eq!(VERSION, 4);
/// ```
pub const VERSION: u32 = 4;

/// How a socket frames the messages it carries.
///
/// This picks between the two shapes a message can have on the wire. It is
/// orthogonal to the body format negotiated for the connection, except that
/// [`Mode::Text`] requires a human-readable body format, see the [text
/// envelope].
///
/// [text envelope]: crate::protocol#the-text-envelope
///
/// # Examples
///
/// ```
/// use musli_net::protocol::Mode;
///
/// assert_eq!(Mode::default(), Mode::Binary);
/// assert!(Mode::Text.is_text());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Mode {
    /// Messages are binary frames whose envelope is a block of tagged
    /// headers, see the [binary envelope].
    ///
    /// This is the compact representation and the default.
    ///
    /// [binary envelope]: crate::protocol#the-binary-envelope
    Binary,
    /// Messages are text frames whose envelope is a block of
    /// `<key>: <value>` lines.
    ///
    /// The whole frame is human readable, which is what makes it possible to
    /// read the traffic in a browser inspector or a proxy. Since the body is
    /// part of that frame it has to be valid UTF-8 too, so this requires a
    /// human-readable body format such as `application/json`.
    Text,
}

impl Mode {
    /// The default mode, which is [`Mode::Binary`].
    ///
    /// This is used by a client which has not picked a mode, and by a server
    /// for a connection which has not negotiated one.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::Mode;
    ///
    /// assert_eq!(Mode::DEFAULT, Mode::Binary);
    /// ```
    pub const DEFAULT: Self = Self::Binary;

    /// Every mode a socket can run in.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::Mode;
    ///
    /// assert!(Mode::ALL.contains(&Mode::Text));
    /// ```
    pub const ALL: &'static [Mode] = &[Mode::Binary, Mode::Text];

    /// The name of the mode.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::Mode;
    ///
    /// assert_eq!(Mode::Text.name(), "text");
    /// ```
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Mode::Binary => "binary",
            Mode::Text => "text",
        }
    }

    /// Test if the mode uses text frames.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::Mode;
    ///
    /// assert!(Mode::Text.is_text());
    /// assert!(!Mode::Binary.is_text());
    /// ```
    #[inline]
    pub const fn is_text(self) -> bool {
        matches!(self, Mode::Text)
    }

    /// A dense index for the mode, so that it can be kept in an atomic.
    ///
    /// This is not a wire representation, the frame type is what carries the
    /// mode between peers.
    #[inline]
    pub const fn to_index(self) -> u8 {
        match self {
            Mode::Binary => 0,
            Mode::Text => 1,
        }
    }

    /// Recover a mode from [`Mode::to_index`].
    #[inline]
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Mode::Binary),
            1 => Some(Mode::Text),
            _ => None,
        }
    }
}

impl Default for Mode {
    /// Construct the default mode, which is [`Mode::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::Mode;
    ///
    /// assert_eq!(Mode::default(), Mode::Binary);
    /// ```
    #[inline]
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Mode {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error returned when parsing a [`Mode`] from a string which is not the
/// [`name`] of any mode.
///
/// [`name`]: Mode::name
///
/// # Examples
///
/// ```
/// use musli_net::protocol::Mode;
///
/// let error = "both".parse::<Mode>().unwrap_err();
/// assert_eq!(error.to_string(), "unknown mode, expected one of: binary, text");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseModeError {
    _private: (),
}

impl fmt::Display for ParseModeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown mode, expected one of: binary, text")
    }
}

impl core::error::Error for ParseModeError {}

impl FromStr for Mode {
    type Err = ParseModeError;

    /// Parse a mode from exactly what its [`Display`] implementation and
    /// [`Mode::name`] produce.
    ///
    /// Matching is case sensitive and does not trim whitespace.
    ///
    /// [`Display`]: fmt::Display
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::Mode;
    ///
    /// assert_eq!("text".parse::<Mode>(), Ok(Mode::Text));
    /// assert!("Text".parse::<Mode>().is_err());
    ///
    /// for mode in Mode::ALL {
    ///     assert_eq!(mode.to_string().parse::<Mode>(), Ok(*mode));
    /// }
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for &mode in Self::ALL {
            if mode.name() == s {
                return Ok(mode);
            }
        }

        Err(ParseModeError { _private: () })
    }
}

/// A unique and opaque identifier for a channel over the websocket.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Encode, Decode)]
#[musli(transparent)]
pub struct ChannelId {
    repr: u16,
}

impl ChannelId {
    /// The channel id used for an invalid channel.
    pub const NONE: Self = Self::from_u16(0);

    /// Construct a new channel id from a raw `u16` representation.
    ///
    /// Using `0` is equivalent to [`ChannelId::NONE`]. When implementing a
    /// custom [`ChannelAllocator`] the allocator must avoid constructing
    /// identifiers with this value since it is equivalent to no channel.
    ///
    /// [`ChannelAllocator`]: https://docs.rs/musli-net/latest/musli_net/ws/trait.ChannelAllocator.html
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::ChannelId;
    /// let id = ChannelId::from_u16(0);
    /// assert_eq!(id, ChannelId::NONE);
    /// ```
    #[inline]
    pub const fn from_u16(repr: u16) -> Self {
        Self { repr }
    }

    /// Get the raw channel identifier.
    #[inline]
    pub const fn raw(&self) -> u16 {
        self.repr
    }
}

impl Default for ChannelId {
    #[inline]
    fn default() -> Self {
        Self::NONE
    }
}

impl fmt::Debug for ChannelId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.repr == 0 {
            f.write_str("NONE")
        } else {
            write!(f, "{:04x}", self.repr)
        }
    }
}

/// A [`ChannelId`] which can be shared and updated atomically.
///
/// This behaves like an atomic variable holding a [`ChannelId`], where the
/// value can be read, set, replaced, or taken. Each operation takes an
/// [`Ordering`] which is passed through to the underlying atomic.
///
/// [`Ordering`]: core::sync::atomic::Ordering
///
/// # Examples
///
/// ```
/// use core::sync::atomic::Ordering;
///
/// use musli_net::protocol::{AtomicChannelId, ChannelId};
///
/// let channel = AtomicChannelId::NONE;
/// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
///
/// channel.store(ChannelId::from_u16(42), Ordering::Release);
/// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(42));
///
/// assert_eq!(channel.take(Ordering::AcqRel), ChannelId::from_u16(42));
/// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
/// ```
#[repr(transparent)]
pub struct AtomicChannelId {
    repr: AtomicU16,
}

impl AtomicChannelId {
    /// An atomic channel id which contains [`ChannelId::NONE`].
    ///
    /// Since this is a constant every use of it constructs a new value, to
    /// share one it has to be bound to a `static` or a variable.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::NONE;
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
    /// ```
    #[allow(clippy::declare_interior_mutable_const)]
    pub const NONE: Self = Self::new(ChannelId::NONE);

    /// Construct a new atomic channel id containing `id`.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub const fn new(id: ChannelId) -> Self {
        Self {
            repr: AtomicU16::new(id.repr),
        }
    }

    /// Read the current channel id.
    ///
    /// `ordering` describes the memory ordering of this operation. Possible
    /// values are [`SeqCst`], [`Acquire`] and [`Relaxed`].
    ///
    /// [`SeqCst`]: Ordering::SeqCst
    /// [`Acquire`]: Ordering::Acquire
    /// [`Relaxed`]: Ordering::Relaxed
    ///
    /// # Panics
    ///
    /// Panics if `ordering` is [`Release`] or [`AcqRel`].
    ///
    /// [`Release`]: Ordering::Release
    /// [`AcqRel`]: Ordering::AcqRel
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub fn load(&self, ordering: Ordering) -> ChannelId {
        ChannelId::from_u16(self.repr.load(ordering))
    }

    /// Set the current channel id to `id`, discarding the old value.
    ///
    /// `ordering` describes the memory ordering of this operation. Possible
    /// values are [`SeqCst`], [`Release`] and [`Relaxed`].
    ///
    /// [`SeqCst`]: Ordering::SeqCst
    /// [`Release`]: Ordering::Release
    /// [`Relaxed`]: Ordering::Relaxed
    ///
    /// # Panics
    ///
    /// Panics if `ordering` is [`Acquire`] or [`AcqRel`].
    ///
    /// [`Acquire`]: Ordering::Acquire
    /// [`AcqRel`]: Ordering::AcqRel
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::NONE;
    /// channel.store(ChannelId::from_u16(1), Ordering::Release);
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub fn store(&self, id: ChannelId, ordering: Ordering) {
        self.repr.store(id.repr, ordering);
    }

    /// Replace the current channel id with `id`, returning the old value.
    ///
    /// `ordering` describes the memory ordering of this operation. All
    /// orderings are possible. Note that using [`Acquire`] makes the store part
    /// of this operation [`Relaxed`], and using [`Release`] makes the load part
    /// [`Relaxed`].
    ///
    /// [`Acquire`]: Ordering::Acquire
    /// [`Release`]: Ordering::Release
    /// [`Relaxed`]: Ordering::Relaxed
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    ///
    /// let old = channel.replace(ChannelId::from_u16(2), Ordering::AcqRel);
    /// assert_eq!(old, ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(2));
    /// ```
    #[inline]
    pub fn replace(&self, id: ChannelId, ordering: Ordering) -> ChannelId {
        ChannelId::from_u16(self.repr.swap(id.repr, ordering))
    }

    /// Take the current channel id, leaving [`ChannelId::NONE`] in its place.
    ///
    /// `ordering` describes the memory ordering of this operation. All
    /// orderings are possible, see [`replace`] for details.
    ///
    /// [`replace`]: AtomicChannelId::replace
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    ///
    /// assert_eq!(channel.take(Ordering::AcqRel), ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
    /// assert_eq!(channel.take(Ordering::AcqRel), ChannelId::NONE);
    /// ```
    #[inline]
    pub fn take(&self, ordering: Ordering) -> ChannelId {
        self.replace(ChannelId::NONE, ordering)
    }

    /// Consume the atomic channel id, returning the contained value.
    ///
    /// Since this takes ownership no synchronization is needed.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    /// assert_eq!(channel.into_inner(), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub fn into_inner(self) -> ChannelId {
        ChannelId::from_u16(self.repr.into_inner())
    }
}

impl Default for AtomicChannelId {
    /// Construct an atomic channel id containing [`ChannelId::NONE`].
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net::protocol::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::default();
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
    /// ```
    #[inline]
    fn default() -> Self {
        Self::NONE
    }
}

impl From<ChannelId> for AtomicChannelId {
    #[inline]
    fn from(id: ChannelId) -> Self {
        Self::new(id)
    }
}

impl fmt::Debug for AtomicChannelId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.load(Ordering::Relaxed).fmt(f)
    }
}

/// The header of a response.
///
/// This is the envelope of every message the server sends, see the [wire
/// format].
///
/// [wire format]: crate::protocol#wire-format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResponseHeader {
    /// The version of the protocol this envelope was written against, which is
    /// always [`VERSION`].
    pub version: u32,
    /// The serial request this is a response to.
    pub serial: u32,
    /// This is a broadcast over the specified type. If this is `Some`, the
    /// serial is 0.
    pub broadcast: Option<MessageId>,
    /// If non-zero, the response is an error and this says what its body
    /// carries, see [error responses](crate::protocol#error-responses).
    pub error: u8,
    /// The channel over which the response will be sent.
    pub channel: ChannelId,
    /// The application version the server states, see [application
    /// versions]. Only [`SERVER_HELLO`] carries it, and zero means
    /// that none is stated.
    ///
    /// [application versions]: crate::protocol#application-versions
    pub app: u32,
}

impl ResponseHeader {
    /// The error code of a response whose body is an [`ErrorMessage`].
    ///
    /// See [error responses](crate::protocol#error-responses).
    pub const ERROR_MESSAGE: u8 = 1;

    /// The error code of a response whose body is an [`ErrorMessage`] followed
    /// by a typed payload.
    ///
    /// See [error responses](crate::protocol#error-responses).
    pub const TYPED_ERROR_MESSAGE: u8 = 2;
}

/// The body of an error response.
///
/// When the response carries [`ResponseHeader::TYPED_ERROR_MESSAGE`] the typed
/// payload follows it in the same body, see [error
/// responses](crate::protocol#error-responses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Encode, Decode)]
#[musli(packed)]
pub struct ErrorMessage<'de> {
    /// The error message.
    pub message: &'de str,
}

/// Error returned when a [`Metadata`] entry or block violates protocol limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MetadataError {
    kind: MetadataErrorKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MetadataErrorKind {
    Name,
    Value,
    Duplicate,
    TooManyEntries,
    TooLarge,
}

impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            MetadataErrorKind::Name => write!(
                f,
                "a name is not 1 to {} bytes of `a-z`, `0-9`, `.`, `_` or `-`",
                Metadata::MAX_NAME
            ),
            MetadataErrorKind::Value => write!(
                f,
                "a value is not UTF-8 without control characters of at most {} bytes",
                Metadata::MAX_VALUE
            ),
            MetadataErrorKind::Duplicate => write!(f, "a name appears more than once"),
            MetadataErrorKind::TooManyEntries => {
                write!(f, "more than {} entries", Metadata::MAX_ENTRIES)
            }
            MetadataErrorKind::TooLarge => {
                write!(f, "the block is larger than {} bytes", Metadata::MAX_BYTES)
            }
        }
    }
}

impl core::error::Error for MetadataError {}

/// Connection metadata, the named values a client states when it negotiates,
/// see [connection metadata].
///
/// Entries keep the order they were first inserted in. Names are 1 to 255
/// bytes of `a-z`, `0-9`, `.`, `_` and `-`; values are UTF-8 without control
/// characters. A block holds at most 64 entries and 16 KiB.
///
/// Values may be credentials, so the [`Debug`] implementation only shows
/// names.
///
/// [connection metadata]: crate::protocol#connection-metadata
///
/// # Examples
///
/// ```
/// use musli_net::protocol::Metadata;
///
/// let mut metadata = Metadata::new();
/// metadata.insert("session", "abc");
/// metadata.insert("session", "def");
///
/// assert_eq!(metadata.get("session"), Some("def"));
/// assert_eq!(metadata.len(), 1);
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    entries: alloc::vec::Vec<(alloc::string::String, alloc::string::String)>,
    /// The first invalid insert, which makes the whole block invalid.
    invalid: Option<MetadataError>,
}

impl Metadata {
    /// The reserved protocol metadata key used to negotiate the body MIME type
    /// during [`NEGOTIATE`].
    ///
    /// See [negotiating the format](crate::protocol#negotiating-the-format).
    pub const CONTENT_TYPE: &'static str = "$content-type";

    /// The longest name a [`Metadata`] entry may have, in bytes.
    pub const MAX_NAME: usize = 255;

    /// The longest value a [`Metadata`] entry may have, in bytes.
    pub const MAX_VALUE: usize = u16::MAX as usize;

    /// The most entries a [`Metadata`] block may hold.
    pub const MAX_ENTRIES: usize = 64;

    /// The most bytes an encoded [`Metadata`] block may take.
    pub const MAX_BYTES: usize = 16 * 1024;

    /// The bytes an entry costs on top of its name and value, which is the same
    /// in both modes: `u8` + `u16` lengths in binary, `": "` + `"\n"` in text.
    pub const ENTRY_OVERHEAD: usize = 3;

    /// Test if `value` is a valid metadata value (UTF-8 without control
    /// characters and at most [`Metadata::MAX_VALUE`] bytes).
    #[inline]
    pub fn is_valid_value(value: &str) -> bool {
        is_metadata_value(value)
    }

    /// Construct empty metadata.
    #[inline]
    pub const fn new() -> Self {
        Self {
            entries: alloc::vec::Vec::new(),
            invalid: None,
        }
    }

    /// Insert an entry, replacing any entry with the same name.
    ///
    /// An invalid name or value is not inserted. It instead makes the block
    /// invalid, so that sending it fails rather than silently dropping the
    /// entry.
    pub fn insert(&mut self, name: &str, value: &str) {
        if !is_metadata_name(name.as_bytes()) {
            self.invalid.get_or_insert(MetadataError {
                kind: MetadataErrorKind::Name,
            });
            return;
        }

        if !is_metadata_value(value) {
            self.invalid.get_or_insert(MetadataError {
                kind: MetadataErrorKind::Value,
            });
            return;
        }

        if let Some((_, existing)) = self.entries.iter_mut().find(|(n, _)| n == name) {
            existing.clear();
            existing.push_str(value);
            return;
        }

        self.entries.push((name.into(), value.into()));
    }

    /// Insert a unique entry, refusing invalid names or values, duplicate
    /// names, and exceeding [`Metadata::MAX_ENTRIES`] or [`Metadata::MAX_BYTES`].
    ///
    /// Unlike [`Metadata::insert`], this returns an error immediately without
    /// modifying the metadata block.
    pub fn try_insert_unique(&mut self, name: &str, value: &str) -> Result<(), MetadataError> {
        if !is_metadata_name(name.as_bytes()) {
            return Err(MetadataError {
                kind: MetadataErrorKind::Name,
            });
        }

        if !is_metadata_value(value) {
            return Err(MetadataError {
                kind: MetadataErrorKind::Value,
            });
        }

        if self.get(name).is_some() {
            return Err(MetadataError {
                kind: MetadataErrorKind::Duplicate,
            });
        }

        if self.entries.len() >= Self::MAX_ENTRIES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooManyEntries,
            });
        }

        let new_bytes = self
            .encoded_len()
            .and_then(|total| total.checked_add(name.len()))
            .and_then(|total| total.checked_add(value.len()))
            .and_then(|total| total.checked_add(Self::ENTRY_OVERHEAD))
            .ok_or(MetadataError {
                kind: MetadataErrorKind::TooLarge,
            })?;

        if new_bytes > Self::MAX_BYTES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooLarge,
            });
        }

        self.entries.push((name.into(), value.into()));
        Ok(())
    }

    /// Get the value of the entry named `name`.
    #[inline]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Iterate over the entries as `(name, value)` pairs, in insertion order.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.entries.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }

    /// The number of entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Test if there are no entries.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Test if this metadata block is valid and within wire limits.
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Clear all entries and reset any recorded invalid state.
    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
        self.invalid = None;
    }

    fn encoded_len(&self) -> Option<usize> {
        self.entries.iter().try_fold(0usize, |total, (n, v)| {
            total
                .checked_add(n.len())?
                .checked_add(v.len())?
                .checked_add(Self::ENTRY_OVERHEAD)
        })
    }

    /// Check that the block is valid and within wire limits.
    pub fn validate(&self) -> Result<(), MetadataError> {
        if let Some(invalid) = self.invalid {
            return Err(invalid);
        }

        if self.entries.len() > Self::MAX_ENTRIES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooManyEntries,
            });
        }

        let bytes = self.encoded_len().ok_or(MetadataError {
            kind: MetadataErrorKind::TooLarge,
        })?;

        if bytes > Self::MAX_BYTES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooLarge,
            });
        }

        Ok(())
    }
}

impl fmt::Debug for Metadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut list = f.debug_list();

        for (name, _) in &self.entries {
            list.entry(name);
        }

        list.finish()
    }
}

fn is_metadata_name(name: &[u8]) -> bool {
    (1..=Metadata::MAX_NAME).contains(&name.len())
        && name
            .iter()
            .all(|&b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

fn is_metadata_value(value: &str) -> bool {
    value.len() <= Metadata::MAX_VALUE && !value.chars().any(char::is_control)
}

/// A request header.
///
/// This is the envelope of every message the client sends, see the [wire
/// format].
///
/// [wire format]: crate::protocol#wire-format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestHeader {
    /// The version of the protocol this envelope was written against, which is
    /// always [`VERSION`].
    pub version: u32,
    /// The serial of the request.
    pub serial: u32,
    /// The kind of the request.
    pub id: Option<MessageId>,
    /// The channel over which the request was received.
    pub channel: ChannelId,
    /// The application version the client states, see [application
    /// versions]. Only [`NEGOTIATE`] carries it, and zero means
    /// that none is stated.
    ///
    /// [application versions]: crate::protocol#application-versions
    pub app: u32,
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::Mode;

    #[test]
    fn mode_round_trips() {
        for &mode in Mode::ALL {
            assert_eq!(mode.name().parse::<Mode>(), Ok(mode));
            assert_eq!(mode.to_string().parse::<Mode>(), Ok(mode));
        }
    }

    #[test]
    fn mode_rejects() {
        for s in [
            "", " text", "text ", "Text", "BINARY", "wire", "bin", "text\0",
        ] {
            assert!(s.parse::<Mode>().is_err(), "{s:?}");
        }
    }

    #[test]
    fn metadata_try_insert_unique_limits() {
        use alloc::format;
        use alloc::string::String;

        use super::Metadata;

        // Rejects inserting beyond MAX_ENTRIES even if `insert` already exceeded it.
        let mut metadata = Metadata::new();

        for i in 0..=Metadata::MAX_ENTRIES {
            let name = format!("k{i}");
            metadata.insert(&name, "v");
        }

        assert!(metadata.len() > Metadata::MAX_ENTRIES);
        assert!(metadata.try_insert_unique("extra", "v").is_err());

        // Rejects entries that would exceed MAX_BYTES without mutating metadata.
        let mut sized = Metadata::new();
        let big = String::from_utf8(alloc::vec![b'a'; Metadata::MAX_BYTES - 4]).unwrap();
        assert!(sized.try_insert_unique("a", &big).is_ok());
        assert!(sized.try_insert_unique("b", "x").is_err());
        assert_eq!(sized.len(), 1);
        assert!(sized.is_valid());
    }
}
