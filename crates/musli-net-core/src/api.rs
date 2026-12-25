//! Shared traits for defining API types.
//!
//! # Wire format
//!
//! Every websocket message consists of a fixed *envelope* followed by an
//! optional *body*:
//!
//! ```text
//! +--------------------------+--------------------------------+
//! | envelope (api::Mode)     | body (negotiated api::Format)  |
//! +--------------------------+--------------------------------+
//! ```
//!
//! The envelope is a block of *headers*: a [`RequestHeader`] for messages sent
//! by the client and a [`ResponseHeader`] for messages sent by the server. How
//! it is spelled is decided by the [`Mode`] the socket runs in and never
//! changes with the negotiated format. This is what makes the format negotiable
//! at all, since both peers can always read the envelope regardless of what
//! they have agreed on for bodies.
//!
//! The body is encoded with the [`Format`] identified by the `format` header of
//! the envelope, so every message is self-describing in this respect. A `format`
//! of zero means the message carries no body.
//!
//! # The protocol version
//!
//! Every envelope states the version of the wire protocol it was written
//! against in its `version` header, and a peer refuses an envelope which states
//! anything other than [`VERSION`]. The very first message each side sees
//! carries it — [`MessageId::SERVER_HELLO`] for the client and
//! [`MessageId::NEGOTIATE`] for the server — so a session between peers which
//! do not speak the same protocol is rejected before either of them has acted
//! on anything the other said.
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
//! format: 5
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
//! requires a [`Format`] for which [`Format::is_human_readable`] holds. This is
//! what [`Mode::accepts`] tests.
//!
//! # Negotiating the mode
//!
//! Unlike the format, the mode is never carried in a field. The frame type
//! *is* the mode, so a peer can always tell which envelope it is looking at,
//! and a message can be read before anything has been agreed on.
//!
//! A client sends its [`MessageId::NEGOTIATE`] request in the mode it wants,
//! and the server replies in the mode it settled on. A server which is asked
//! for [`Mode::Text`] together with a format it cannot carry that way settles
//! on [`Mode::DEFAULT`], exactly like it does for a format it does not support.
//! The client adopts whichever mode the reply arrived in, and the mode is then
//! fixed for the lifetime of the connection.
//!
//! The one message which precedes all of this is
//! [`MessageId::SERVER_HELLO`], which is always sent in [`Mode::DEFAULT`] since
//! the server has not heard from the client yet.
//!
//! # Negotiating the format
//!
//! A client picks the [`Format`] it wants to use, defaulting to
//! [`Format::DEFAULT`]. The exchange is:
//!
//! 1. The server sends [`MessageId::SERVER_HELLO`] as soon as the connection is
//!    established. This carries no body.
//! 2. The client responds with a [`MessageId::NEGOTIATE`] request whose
//!    envelope carries the desired [`Format`]. Its body is the client's
//!    [connection metadata], which may be empty.
//! 3. The server checks the protocol and [application versions], and passes
//!    the metadata to [`ws::Handler::connect`], which may refuse the
//!    connection. If it is accepted and the server supports the format it
//!    records it for the connection and replies with an empty response whose
//!    envelope carries the format that was accepted. If it does not support
//!    it, it replies with an error listing the formats it does support, and
//!    the connection settles on [`Format::DEFAULT`].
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
//! Together this guarantees that server-initiated messages such as broadcasts
//! are encoded with a format the client understands. The format is fixed for
//! the lifetime of a connection, so a second negotiation is refused — a client
//! which wants a different one reconnects.
//!
//! Requests additionally carry their own format in the envelope, so the server
//! decodes each request body with the format that request declares and replies
//! in the same format. Negotiation therefore only matters for messages the
//! server sends on its own initiative.
//!
//! Since formats are gated behind [features], a server may genuinely be unable
//! to speak a format a client asks for, which is why step 3 can fail.
//!
//! # Application versions
//!
//! [`VERSION`] only covers the envelope. The requests and broadcasts an
//! application defines with [`define!`] are its own protocol, and a page which
//! was loaded before the server was upgraded keeps speaking the old one for as
//! long as it stays open. An upgrade safe [`Format`] tolerates added and
//! missing fields, but not every change is like that.
//!
//! To find out, both peers can state an *application version* in the
//! handshake: a number the application bumps whenever its API changes in a
//! way an older peer cannot cope with, kept in a crate both sides depend on.
//! The server states it with [`ws::Connect::app_version`] and a client with
//! `ServiceBuilder::app_version`, in [`web`] or in [`client`].
//!
//! 1. The server states its version in the `app` header of
//!    [`MessageId::SERVER_HELLO`].
//! 2. The client compares it with its own. It always sends its
//!    [`MessageId::NEGOTIATE`] request, stating its own version in the same
//!    header, so that the server can tell why it goes away.
//! 3. If the two differ the client closes the connection and reports it as
//!    incompatible, with both versions, instead of opening it. It does not
//!    reconnect, since that reaches the same server. A page usually responds
//!    by reloading, which fetches the page the server is built with.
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
//!
//! # Connection metadata
//!
//! The body of a [`MessageId::NEGOTIATE`] request is a block of named string
//! values, the [`Metadata`] the client states for this connection, such as a
//! credential. A request without a body states none. The block is not encoded
//! with the negotiated [`Format`] but spelled by the [`Mode`] like the
//! envelope, so the server can read it before any format has been agreed.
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
//! format: 5
//! channel: 0
//! app: 0
//!
//! session: abc
//! ```
//!
//! A name is 1 to 255 bytes of `a-z`, `0-9`, `.`, `_` and `-`, and a value is
//! UTF-8 without control characters of at most 65535 bytes. Names are unique,
//! and a block holds at most 64 entries and 16 KiB, counting three bytes per
//! entry on top of its name and value. A server which reads a block breaking
//! any of this closes the connection with a protocol error.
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
//! negotiated (rather than the one the request declared, since the request
//! might have failed precisely because its format is not supported):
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

use core::borrow::Borrow;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::num::NonZeroU8;
use core::str::FromStr;
use core::sync::atomic::{AtomicU16, Ordering};

use musli_core::alloc::Global;
use musli_core::de::{Decoder, UnsizedVisitor};
use musli_core::en::Encoder;
use musli_core::mode::{Binary, Text};
use musli_core::{Allocator, Context, Decode, Encode};

#[doc(inline)]
pub use crate::define;

/// The version of the wire protocol this build speaks.
///
/// It is stated by every envelope and checked by every peer, see [the protocol
/// version]. A peer which states anything else is refused, since there is no
/// way to know which parts of what it said still mean what they used to.
///
/// [the protocol version]: crate::api#the-protocol-version
///
/// # History
///
/// * `4` - named [`MessageId`] headers carried as length-prefixed UTF-8 in
///   binary envelopes and verbatim in text envelopes, and numeric response
///   error codes.
/// * `3` - a [`MessageId::NEGOTIATE`] request may carry [connection metadata].
/// * `2` - a request may fail with a typed error, see [error responses], and
///   the handshake carries an [application version].
/// * `1` - the first versioned protocol.
///
/// [error responses]: crate::api#error-responses
/// [application version]: crate::api#application-versions
/// [connection metadata]: crate::api#connection-metadata
///
/// # Examples
///
/// ```
/// use musli_net_core::api::VERSION;
///
/// assert_eq!(VERSION, 4);
/// ```
pub const VERSION: u32 = 4;

/// The serialization format used for message bodies.
///
/// The format is negotiated per connection, see the [negotiation protocol] for the
/// details of how. Message *headers* are never affected by this and always use
/// a fixed envelope, which is what makes negotiation possible in the first
/// place.
///
/// The variants are ordered from least to most capable. Each capability that is
/// dropped makes the encoding more compact:
///
/// | | `reorder` | `missing` | `unknown` | `self` |
/// |-|-|-|-|-|
/// | [`Packed`] | ✗ | ✗ | ✗ | ✗ |
/// | [`Storage`] | ✔ | ✔ | ✗ | ✗ |
/// | [`Wire`] | ✔ | ✔ | ✔ | ✗ |
/// | [`Descriptive`] | ✔ | ✔ | ✔ | ✔ |
/// | [`Json`] | ✔ | ✔ | ✔ | ✔ |
///
/// * `reorder` determines whether fields may be reordered in the model.
/// * `missing` determines whether decoding tolerates missing fields, which is
///   what allows new optional fields to be added.
/// * `unknown` determines whether decoding can skip fields it does not know
///   about. A format which can do this is *fully upgrade safe*, since an old
///   peer can talk to a new one.
/// * `self` determines whether the format is self-descriptive, so that the data
///   can be decoded without the model.
///
/// [negotiation protocol]: crate::api#negotiating-the-format
/// [`Packed`]: Format::Packed
/// [`Storage`]: Format::Storage
/// [`Wire`]: Format::Wire
/// [`Descriptive`]: Format::Descriptive
/// [`Json`]: Format::Json
///
/// # Examples
///
/// ```
/// use musli_net_core::api::Format;
///
/// assert_eq!(Format::default(), Format::Wire);
/// assert!(Format::Wire.is_upgrade_safe());
/// assert!(!Format::Storage.is_upgrade_safe());
/// assert!(Format::Json.is_human_readable());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Format {
    /// The `musli::packed` format.
    ///
    /// The most compact format, but it requires that both peers use exactly the
    /// same model. Suitable when client and server are deployed together.
    Packed,
    /// The `musli::storage` format.
    ///
    /// Tolerates missing fields, but cannot skip fields it does not know about.
    Storage,
    /// The `musli::wire` format.
    ///
    /// Fully upgrade safe, so peers built against different versions of the
    /// model can talk to each other. This is the default.
    Wire,
    /// The `musli::descriptive` format.
    ///
    /// Fully upgrade safe and self-descriptive, at the cost of a larger
    /// payload.
    Descriptive,
    /// The `musli::json` format.
    ///
    /// Human readable, which is useful when the traffic has to be inspected by
    /// hand. Encoded using the [`Text`] mode so that fields are keyed by name.
    ///
    /// [`Text`]: musli_core::mode::Text
    Json,
}

impl Format {
    /// The default format, which is [`Format::Wire`].
    ///
    /// This is used by a client which has not picked a format, and by a server
    /// for a connection which has not negotiated one.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert_eq!(Format::DEFAULT, Format::Wire);
    /// ```
    pub const DEFAULT: Self = Self::Wire;

    /// Every format in order of increasing capability.
    ///
    /// Note that a runtime build may only support a subset of these formats.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert!(Format::ALL.contains(&Format::Json));
    /// ```
    pub const ALL: &'static [Format] = &[
        Format::Packed,
        Format::Storage,
        Format::Wire,
        Format::Descriptive,
        Format::Json,
    ];

    /// Get the stable identifier used for this format on the wire.
    ///
    /// Zero is never used, so it is available to indicate an absent format.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert_eq!(Format::Wire.to_u8(), 3);
    /// assert_eq!(Format::from_u8(3), Some(Format::Wire));
    /// ```
    #[inline]
    pub const fn to_u8(self) -> u8 {
        match self {
            Format::Packed => 1,
            Format::Storage => 2,
            Format::Wire => 3,
            Format::Descriptive => 4,
            Format::Json => 5,
        }
    }

    /// Construct a format from the stable identifier used on the wire.
    ///
    /// Returns `None` if the identifier is not known, which is how a peer
    /// built against an older version of this crate reports a format it has
    /// never heard of.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert_eq!(Format::from_u8(1), Some(Format::Packed));
    /// assert_eq!(Format::from_u8(0), None);
    /// assert_eq!(Format::from_u8(200), None);
    /// ```
    #[inline]
    pub const fn from_u8(id: u8) -> Option<Self> {
        match id {
            1 => Some(Format::Packed),
            2 => Some(Format::Storage),
            3 => Some(Format::Wire),
            4 => Some(Format::Descriptive),
            5 => Some(Format::Json),
            _ => None,
        }
    }

    /// The name of the format.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert_eq!(Format::Wire.name(), "wire");
    /// ```
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Format::Packed => "packed",
            Format::Storage => "storage",
            Format::Wire => "wire",
            Format::Descriptive => "descriptive",
            Format::Json => "json",
        }
    }

    /// Test if the format can skip over unknown fields, making it fully upgrade
    /// safe.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert!(Format::Wire.is_upgrade_safe());
    /// assert!(!Format::Packed.is_upgrade_safe());
    /// ```
    #[inline]
    pub const fn is_upgrade_safe(self) -> bool {
        matches!(self, Format::Wire | Format::Descriptive | Format::Json)
    }

    /// Test if the format is self-descriptive, so that data can be decoded
    /// without access to the model.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert!(Format::Descriptive.is_self_descriptive());
    /// assert!(!Format::Wire.is_self_descriptive());
    /// ```
    #[inline]
    pub const fn is_self_descriptive(self) -> bool {
        matches!(self, Format::Descriptive | Format::Json)
    }

    /// Test if the format produces output which is meant to be read by humans.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert!(Format::Json.is_human_readable());
    /// assert!(!Format::Wire.is_human_readable());
    /// ```
    #[inline]
    pub const fn is_human_readable(self) -> bool {
        matches!(self, Format::Json)
    }
}

impl Default for Format {
    /// Construct the default format, which is [`Format::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert_eq!(Format::default(), Format::Wire);
    /// ```
    #[inline]
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Format {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error returned when parsing a [`Format`] from a string which is not the
/// [`name`] of any format.
///
/// [`name`]: Format::name
///
/// # Examples
///
/// ```
/// use musli_net_core::api::Format;
///
/// let error = "yaml".parse::<Format>().unwrap_err();
/// assert_eq!(error.to_string(), "unknown format, expected one of: packed, storage, wire, descriptive, json");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseFormatError {
    _private: (),
}

impl fmt::Display for ParseFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown format, expected one of: packed, storage, wire, descriptive, json")
    }
}

impl core::error::Error for ParseFormatError {}

impl FromStr for Format {
    type Err = ParseFormatError;

    /// Parse a format from exactly what its [`Display`] implementation and
    /// [`Format::name`] produce.
    ///
    /// Matching is case sensitive and does not trim whitespace.
    ///
    /// [`Display`]: fmt::Display
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Format;
    ///
    /// assert_eq!("wire".parse::<Format>(), Ok(Format::Wire));
    /// assert!("Wire".parse::<Format>().is_err());
    ///
    /// for format in Format::ALL {
    ///     assert_eq!(format.to_string().parse::<Format>(), Ok(*format));
    /// }
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for &format in Self::ALL {
            if format.name() == s {
                return Ok(format);
            }
        }

        Err(ParseFormatError { _private: () })
    }
}

/// How a socket frames the messages it carries.
///
/// This picks between the two shapes a message can have on the wire. It is
/// orthogonal to the [`Format`] which bodies are encoded with, except that
/// [`Mode::Text`] requires a human readable one, see the [text envelope].
///
/// [text envelope]: crate::api#the-text-envelope
///
/// # Examples
///
/// ```
/// use musli_net_core::api::Mode;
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
    /// [binary envelope]: crate::api#the-binary-envelope
    Binary,
    /// Messages are text frames whose envelope is a block of
    /// `<key>: <value>` lines.
    ///
    /// The whole frame is human readable, which is what makes it possible to
    /// read the traffic in a browser inspector or a proxy. Since the body is
    /// part of that frame it has to be human readable too, so this requires a
    /// [`Format`] for which [`Format::is_human_readable`] holds.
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
    /// use musli_net_core::api::Mode;
    ///
    /// assert_eq!(Mode::DEFAULT, Mode::Binary);
    /// ```
    pub const DEFAULT: Self = Self::Binary;

    /// Every mode a socket can run in.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Mode;
    ///
    /// assert!(Mode::ALL.contains(&Mode::Text));
    /// ```
    pub const ALL: &'static [Mode] = &[Mode::Binary, Mode::Text];

    /// The name of the mode.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::Mode;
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
    /// use musli_net_core::api::Mode;
    ///
    /// assert!(Mode::Text.is_text());
    /// assert!(!Mode::Binary.is_text());
    /// ```
    #[inline]
    pub const fn is_text(self) -> bool {
        matches!(self, Mode::Text)
    }

    /// Test if `format` can be used for message bodies in this mode.
    ///
    /// A text frame has to be valid UTF-8 in its entirety, so a mode which
    /// uses them can only carry bodies which are human readable.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::api::{Format, Mode};
    ///
    /// assert!(Mode::Binary.accepts(Format::Wire));
    /// assert!(Mode::Text.accepts(Format::Json));
    /// assert!(!Mode::Text.accepts(Format::Wire));
    /// ```
    #[inline]
    pub const fn accepts(self, format: Format) -> bool {
        match self {
            Mode::Binary => true,
            Mode::Text => format.is_human_readable(),
        }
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
    /// use musli_net_core::api::Mode;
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
/// use musli_net_core::api::Mode;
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
    /// use musli_net_core::api::Mode;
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

/// Types which can be encoded in every mode that this crate supports.
///
/// This is a blanket trait covering [`Encode`] in both the [`Binary`] and
/// [`Text`] modes, which is what allows a message body to be encoded with any
/// [`Format`] including [`Format::Json`].
///
/// Deriving [`Encode`] implements every mode, so this is implemented
/// automatically unless the type has been restricted to a specific mode.
pub trait EncodeBody
where
    Self: Encode<Binary> + Encode<Text>,
{
}

impl<T> EncodeBody for T where T: ?Sized + Encode<Binary> + Encode<Text> {}

/// Types which can be decoded in every mode that this crate supports.
///
/// This is a blanket trait covering [`Decode`] in both the [`Binary`] and
/// [`Text`] modes, which is what allows a message body to be decoded with any
/// [`Format`] including [`Format::Json`].
///
/// Deriving [`Decode`] implements every mode, so this is implemented
/// automatically unless the type has been restricted to a specific mode.
pub trait DecodeBody<'de>
where
    Self: Decode<'de, Binary, Global> + Decode<'de, Text, Global>,
{
}

impl<'de, T> DecodeBody<'de> for T where T: Decode<'de, Binary, Global> + Decode<'de, Text, Global> {}

/// A trait for constructing identifiers.
///
/// This is implemented by the `Request` and `Event` enums generated by
/// [`define!`], and can also be implemented by composed handler id types such
/// as [`ws::Either`].
///
/// [`ws::Either`]: <https://docs.rs/musli-net/latest/musli_net/ws/enum.Either.html>
pub trait Id
where
    Self: 'static + Send + Sized + fmt::Debug,
{
    /// The message ids this type knows.
    ///
    /// For a `Request` enum generated by [`define!`] these are the ids of its
    /// endpoints, and for an `Event` enum those of its broadcasts, in both
    /// cases along with those of every list it [includes]. An id outside of
    /// this set is what [`Id::from_id`] constructs an unknown identifier for.
    ///
    /// [includes]: define#including-other-lists
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_core::{Decode, Encode};
    /// use musli_net_core::api::{self, Id};
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct HelloRequest;
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct TickEvent;
    ///
    /// api::define! {
    ///     pub type Hello;
    ///
    ///     impl Endpoint for Hello {
    ///         impl Request for HelloRequest;
    ///         type Response<'de> = ();
    ///     }
    ///
    ///     pub type Tick;
    ///
    ///     impl Broadcast for Tick {
    ///         impl Event for TickEvent;
    ///     }
    /// }
    ///
    /// assert!(Request::IDS.contains(Hello::ID));
    /// assert!(!Request::IDS.contains(Tick::ID));
    /// assert!(Event::IDS.contains(Tick::ID));
    /// ```
    const IDS: IdSet;

    /// Get the raw message identifier for this type.
    fn id(&self) -> MessageId;

    /// Construct an identifier from a raw message identifier.
    ///
    /// An id which is not in [`Id::IDS`] constructs an unknown identifier,
    /// such as the `Unknown` variant of a `Request` enum generated by
    /// [`define!`].
    fn from_id(id: MessageId) -> Self;

    /// Construct an identifier from a raw message identifier, or `None` if
    /// the id is not in [`Id::IDS`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_core::{Decode, Encode};
    /// use musli_net_core::api::{self, Id, MessageId};
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct HelloRequest;
    ///
    /// api::define! {
    ///     pub type Hello;
    ///
    ///     impl Endpoint for Hello {
    ///         impl Request for HelloRequest;
    ///         type Response<'de> = ();
    ///     }
    /// }
    ///
    /// assert_eq!(Request::try_from_id(Hello::ID), Some(Request::Hello));
    ///
    /// let unknown = MessageId::new("UnknownRequest").unwrap();
    /// assert_eq!(Request::try_from_id(unknown), None);
    /// assert_eq!(Request::from_id(unknown), Request::Unknown(unknown));
    /// ```
    fn try_from_id(id: MessageId) -> Option<Self>;
}

/// A set of message ids, such as the ids an [`Id`] type knows, see
/// [`Id::IDS`].
///
/// A set is built at compile time out of the ids of one [`define!`] list and
/// the sets of the lists it includes, so it is cheap to construct but looking
/// an id up in it is a linear scan. It is used to check, at compile time, that
/// two lists which share a connection never use the same id.
///
/// # Examples
///
/// Checking in a test (or a `const` item) that two lists which are never
/// included into one another, but are carried on the same connection, do not
/// share an id:
///
/// ```
/// use musli_core::{Decode, Encode};
/// use musli_net_core::api::Id;
///
/// mod app {
///     # use musli_core::{Decode, Encode};
///     # use musli_net_core::api;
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
/// mod lib {
///     # use musli_core::{Decode, Encode};
///     # use musli_net_core::api;
///     #[derive(Encode, Decode)]
///     pub struct LoginRequest;
///
///     api::define! {
///         #![musli(namespace = "auth")]
///
///         pub type Login;
///
///         impl Endpoint for Login {
///             impl Request for LoginRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// const _: () = assert!(app::Request::IDS.is_disjoint(&lib::Request::IDS));
/// assert_eq!(app::Request::IDS.first_shared(&lib::Request::IDS), None);
/// ```
#[derive(Clone, Copy)]
pub struct IdSet {
    ids: &'static [MessageId],
    includes: &'static [&'static IdSet],
}

impl IdSet {
    /// The empty set.
    pub const EMPTY: Self = Self::new(&[], &[]);

    /// Construct a set of message ids from direct `ids` and `includes` sets.
    #[inline]
    pub const fn new(ids: &'static [MessageId], includes: &'static [&'static IdSet]) -> Self {
        Self { ids, includes }
    }

    /// Test if the set contains `id`.
    pub const fn contains(&self, id: MessageId) -> bool {
        let mut ids = self.ids;

        while let Some((candidate, rest)) = ids.split_first() {
            if candidate.eq_const(&id) {
                return true;
            }
            ids = rest;
        }

        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            if include.contains(id) {
                return true;
            }
            includes = rest;
        }

        false
    }

    /// Test if the set has no id in common with `other`.
    #[inline]
    pub const fn is_disjoint(&self, other: &IdSet) -> bool {
        self.first_shared(other).is_none()
    }

    /// Find the first id in this set which is also in `other`, if any.
    pub const fn first_shared(&self, other: &IdSet) -> Option<MessageId> {
        let mut ids = self.ids;

        while let Some((&id, rest)) = ids.split_first() {
            if other.contains(id) {
                return Some(id);
            }
            ids = rest;
        }

        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            if let Some(id) = include.first_shared(other) {
                return Some(id);
            }
            includes = rest;
        }

        None
    }

    /// Test if the set is empty.
    pub const fn is_empty(&self) -> bool {
        if !self.ids.is_empty() {
            return false;
        }

        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            if !include.is_empty() {
                return false;
            }
            includes = rest;
        }

        true
    }
}

impl Default for IdSet {
    #[inline]
    fn default() -> Self {
        Self::EMPTY
    }
}

impl fmt::Debug for IdSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn entries(set: &IdSet, list: &mut fmt::DebugSet<'_, '_>) {
            list.entries(set.ids.iter().map(MessageId::as_str));

            for include in set.includes {
                entries(include, list);
            }
        }

        let mut list = f.debug_set();
        entries(self, &mut list);
        list.finish()
    }
}

/// A unique and opaque identifier for a channel over the websocket.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Encode, Decode)]
#[musli(crate = musli_core, transparent)]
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
    /// use musli_net_core::api::ChannelId;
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
/// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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
    /// use musli_net_core::api::{AtomicChannelId, ChannelId};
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

/// A named identifier for a message.
///
/// Message identifiers are inline, zero-allocation ASCII names of 1 to
/// [`MessageId::MAX_LEN`] (31) bytes. User message identifiers consist of
/// `a-z`, `A-Z`, `0-9`, `.`, `_`, `-`, `/` and `:`. Identifiers starting with
/// `$` are reserved for protocol control messages such as
/// [`MessageId::NEGOTIATE`] and [`MessageId::SERVER_HELLO`].
///
/// # Examples
///
/// ```
/// use musli_net_core::api::MessageId;
///
/// let id = MessageId::new("Hello").unwrap();
/// assert_eq!(id.as_str(), "Hello");
/// assert!(id.is_user());
/// assert!(!id.is_control());
///
/// assert!(MessageId::SERVER_HELLO.is_control());
/// assert!(MessageId::new("").is_none());
/// assert!(MessageId::new("has space").is_none());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MessageId {
    // NB: Unused trailing bytes are always zero, so derived `PartialEq`/`Eq`
    // supports `match` patterns and derived `PartialOrd`/`Ord` matches
    // lexicographical `&str` ordering.
    bytes: [u8; Self::MAX_LEN],
    len: NonZeroU8,
}

impl fmt::Debug for MessageId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("MessageId").field(&self.as_str()).finish()
    }
}

impl fmt::Display for MessageId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Hash for MessageId {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl Borrow<str> for MessageId {
    #[inline]
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for MessageId {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// The error returned when parsing a [`MessageId`] from an invalid string.
///
/// # Examples
///
/// ```
/// use musli_net_core::api::MessageId;
///
/// assert!("Hello".parse::<MessageId>().is_ok());
/// assert!("has space".parse::<MessageId>().is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseMessageIdError {
    _private: (),
}

impl fmt::Display for ParseMessageIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid message id")
    }
}

impl core::error::Error for ParseMessageIdError {}

impl FromStr for MessageId {
    type Err = ParseMessageIdError;

    #[inline]
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s).ok_or(ParseMessageIdError { _private: () })
    }
}

impl<M> Encode<M> for MessageId {
    const IS_BITWISE_ENCODE: bool = false;
    type Encode = Self;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        encoder.encode_string(self.as_str())
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for MessageId
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        struct Visitor;

        #[musli_core::trait_defaults]
        impl<C> UnsizedVisitor<'_, C, str> for Visitor
        where
            C: Context,
        {
            type Ok = MessageId;

            #[inline]
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a message id")
            }

            #[inline]
            fn visit_ref(self, cx: C, string: &str) -> Result<Self::Ok, Self::Error> {
                match MessageId::new(string) {
                    Some(id) => Ok(id),
                    None => Err(cx.message("invalid message id")),
                }
            }
        }

        decoder.decode_string(Visitor)
    }
}

impl MessageId {
    /// The maximum length of a message identifier in bytes.
    pub const MAX_LEN: usize = 31;

    /// A connect of a channel.
    pub const CONNECT: Self = Self::__from_macro("$connect");

    /// A clean disconnect of a channel.
    pub const DISCONNECT: Self = Self::__from_macro("$disconnect");

    /// The first message the server sends to indicate that a connection is open.
    pub const SERVER_HELLO: Self = Self::__from_macro("$hello");

    /// A request from the client to use a particular [`Format`] for the
    /// remainder of the connection.
    ///
    /// See the [negotiation protocol] for how this is used.
    ///
    /// [negotiation protocol]: crate::api#negotiating-the-format
    pub const NEGOTIATE: Self = Self::__from_macro("$negotiate");

    /// The message id reserved for empty packets.
    pub const EMPTY: Self = Self::__from_macro("$empty");

    /// Construct a message id from a string, returning `None` if it is empty,
    /// longer than [`MessageId::MAX_LEN`] bytes, or contains invalid
    /// characters.
    #[inline]
    pub const fn new(id: &str) -> Option<Self> {
        let src = id.as_bytes();

        if src.is_empty() || src.len() > Self::MAX_LEN {
            return None;
        }

        if !is_valid_message_id(src) {
            return None;
        }

        let mut bytes = [0u8; Self::MAX_LEN];
        let mut i = 0;

        while i < src.len() {
            bytes[i] = src[i];
            i += 1;
        }

        let Some(len) = NonZeroU8::new(src.len() as u8) else {
            return None;
        };

        Some(Self { bytes, len })
    }

    /// Construct a message id from a static string literal, panicking at
    /// compile time if invalid.
    #[doc(hidden)]
    #[inline]
    pub const fn __from_macro(id: &str) -> Self {
        match Self::new(id) {
            Some(id) => id,
            None => panic!("invalid message id"),
        }
    }

    /// View the identifier as a byte slice.
    #[inline]
    pub const fn as_bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len.get() as usize).0
    }

    /// View the identifier as a string slice.
    #[inline]
    pub const fn as_str(&self) -> &str {
        match core::str::from_utf8(self.as_bytes()) {
            Ok(s) => s,
            Err(_) => "",
        }
    }

    /// Test if this is a protocol control identifier (starts with `$`).
    #[inline]
    pub const fn is_control(&self) -> bool {
        self.bytes[0] == b'$'
    }

    /// Test if this is a user message identifier (does not start with `$`).
    #[inline]
    pub const fn is_user(&self) -> bool {
        !self.is_control()
    }

    /// Test equality in a `const` context.
    #[inline]
    pub const fn eq_const(&self, other: &Self) -> bool {
        if self.len.get() != other.len.get() {
            return false;
        }

        let len = self.len.get() as usize;
        let mut i = 0;

        while i < len {
            if self.bytes[i] != other.bytes[i] {
                return false;
            }
            i += 1;
        }

        true
    }
}

const fn is_valid_message_id(bytes: &[u8]) -> bool {
    let Some((&first, rest)) = bytes.split_first() else {
        return false;
    };

    if first == b'$' {
        if rest.is_empty() {
            return false;
        }

        let mut rest = rest;
        while let Some((&b, next)) = rest.split_first() {
            if !matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-') {
                return false;
            }
            rest = next;
        }

        return true;
    }

    let mut rest = bytes;
    while let Some((&b, next)) = rest.split_first() {
        if !matches!(
            b,
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'/' | b':'
        ) {
            return false;
        }
        rest = next;
    }

    true
}

/// A trait implemented for types which can be decoded into something.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Decodable {
    /// The decodable type related to this.
    type Type<'de>: DecodeBody<'de>;

    #[doc(hidden)]
    fn __do_not_implement_decodable();
}

/// An endpoint marker trait.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Endpoint
where
    Self: 'static,
    for<'de> Self: Decodable<Type<'de> = Self::Response<'de>>,
{
    /// The message id of the endpoint.
    const ID: MessageId;

    /// The primary response type related to the endpoint.
    type Response<'de>: DecodeBody<'de>;

    #[doc(hidden)]
    fn __do_not_implement_endpoint();
}

/// The marker trait used for broadcasts.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Broadcast
where
    Self: 'static,
{
    /// The message id of the broadcast.
    const ID: MessageId;

    #[doc(hidden)]
    fn __do_not_implement_broadcast();
}

/// Trait implemented for broadcasts which have a primary event.
pub trait BroadcastWithEvent
where
    Self: Broadcast,
    for<'de> Self: Decodable<Type<'de> = Self::Event<'de>>,
{
    /// The event type related to the broadcast.
    type Event<'de>: Event<Broadcast = Self> + DecodeBody<'de>;

    #[doc(hidden)]
    fn __do_not_implement_broadcast_with_event();
}

/// A marker indicating a request type.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Request
where
    Self: EncodeBody,
{
    /// The endpoint related to the request.
    type Endpoint: Endpoint;

    #[doc(hidden)]
    fn __do_not_implement_request();
}

/// The event of a broadcast.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Event
where
    Self: EncodeBody,
{
    /// The broadcast related to this event.
    type Broadcast: Broadcast;

    #[doc(hidden)]
    fn __do_not_implement_event();
}

/// The header of a response.
///
/// This is the envelope of every message the server sends, see the [wire
/// format].
///
/// [wire format]: crate::api#wire-format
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
    /// carries, see [error responses](crate::api#error-responses).
    pub error: u8,
    /// The [`Format`] the body of this response is encoded with, as given by
    /// [`Format::to_u8`]. Zero if the response carries no body.
    pub format: u8,
    /// The channel over which the response will be sent.
    pub channel: ChannelId,
    /// The application version the server states, see [application
    /// versions]. Only [`MessageId::SERVER_HELLO`] carries it, and zero means
    /// that none is stated.
    ///
    /// [application versions]: crate::api#application-versions
    pub app: u32,
}

impl ResponseHeader {
    /// The error code of a response whose body is an [`ErrorMessage`].
    ///
    /// See [error responses](crate::api#error-responses).
    pub const ERROR_MESSAGE: u8 = 1;

    /// The error code of a response whose body is an [`ErrorMessage`] followed
    /// by a typed payload.
    ///
    /// See [error responses](crate::api#error-responses).
    pub const TYPED_ERROR_MESSAGE: u8 = 2;
}

/// The body of an error response.
///
/// When the response carries [`ResponseHeader::TYPED_ERROR_MESSAGE`] the typed
/// payload follows it in the same body, see [error
/// responses](crate::api#error-responses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Encode, Decode)]
#[musli(crate = musli_core, packed)]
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
/// [connection metadata]: crate::api#connection-metadata
///
/// # Examples
///
/// ```
/// use musli_net_core::api::Metadata;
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
    /// names, and exceeding [`Metadata::MAX_ENTRIES`].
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

        if self.entries.len() == Self::MAX_ENTRIES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooManyEntries,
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

        let bytes = self
            .entries
            .iter()
            .try_fold(0usize, |total, (n, v)| {
                total
                    .checked_add(n.len())?
                    .checked_add(v.len())?
                    .checked_add(Self::ENTRY_OVERHEAD)
            })
            .ok_or(MetadataError {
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
/// [wire format]: crate::api#wire-format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestHeader {
    /// The version of the protocol this envelope was written against, which is
    /// always [`VERSION`].
    pub version: u32,
    /// The serial of the request.
    pub serial: u32,
    /// The kind of the request.
    pub id: Option<MessageId>,
    /// The [`Format`] the body of this request is encoded with, as given by
    /// [`Format::to_u8`]. Zero if the request carries no body.
    pub format: u8,
    /// The channel over which the request was received.
    pub channel: ChannelId,
    /// The application version the client states, see [application
    /// versions]. Only [`MessageId::NEGOTIATE`] carries it, and zero means
    /// that none is stated.
    ///
    /// [application versions]: crate::api#application-versions
    pub app: u32,
}

#[cfg(test)]
mod from_str_tests {
    use alloc::string::ToString;

    use super::{Format, Mode};

    #[test]
    fn format_round_trips() {
        for &format in Format::ALL {
            assert_eq!(format.name().parse::<Format>(), Ok(format));
            assert_eq!(format.to_string().parse::<Format>(), Ok(format));
        }
    }

    #[test]
    fn mode_round_trips() {
        for &mode in Mode::ALL {
            assert_eq!(mode.name().parse::<Mode>(), Ok(mode));
            assert_eq!(mode.to_string().parse::<Mode>(), Ok(mode));
        }
    }

    #[test]
    fn format_rejects() {
        for s in [
            "", " wire", "wire ", "Wire", "WIRE", "json\n", "binary", "w", "wire\0",
        ] {
            assert!(s.parse::<Format>().is_err(), "{s:?}");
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
    fn message_id_basics() {
        use super::MessageId;

        assert_eq!(core::mem::size_of::<MessageId>(), 32);
        assert_eq!(core::mem::size_of::<Option<MessageId>>(), 32);

        let a = MessageId::new("Hello").unwrap();
        let b = MessageId::new("HelloWorld").unwrap();
        let c = MessageId::new("auth.Login").unwrap();

        assert_eq!(a.as_str(), "Hello");
        assert!(a.is_user());
        assert!(!a.is_control());
        assert!(a < b);
        assert!(b < c);
        assert!(a.eq_const(&MessageId::new("Hello").unwrap()));
        assert!(!a.eq_const(&b));

        assert!(MessageId::SERVER_HELLO.is_control());
        assert!(!MessageId::SERVER_HELLO.is_user());
        assert!(MessageId::new("$custom-1").unwrap().is_control());

        let max = "a".repeat(MessageId::MAX_LEN);
        assert!(MessageId::new(&max).is_some());
        let too_long = "a".repeat(MessageId::MAX_LEN + 1);
        assert!(MessageId::new(&too_long).is_none());

        for bad in ["", "$", "$Upper", "a b", "a\nb", "a\0b", "a$b", "héllo"] {
            assert!(MessageId::new(bad).is_none(), "{bad:?}");
        }

        assert_eq!("Hello".parse::<MessageId>(), Ok(a));
        assert!("bad id".parse::<MessageId>().is_err());

        let mut map = alloc::collections::BTreeMap::new();
        map.insert(a, 1u32);
        assert_eq!(map.get("Hello"), Some(&1));

        // Verify `Hash` matches `str::hash` as required by `Borrow<str>`.
        struct SimpleHasher(u64);
        impl core::hash::Hasher for SimpleHasher {
            fn finish(&self) -> u64 {
                self.0
            }
            fn write(&mut self, bytes: &[u8]) {
                for &b in bytes {
                    self.0 = self.0.wrapping_mul(1099511628211) ^ u64::from(b);
                }
            }
        }

        fn hash_of(v: &(impl core::hash::Hash + ?Sized)) -> u64 {
            let mut h = SimpleHasher(14695981039346656037);
            v.hash(&mut h);
            core::hash::Hasher::finish(&h)
        }
        assert_eq!(hash_of(&a), hash_of("Hello"));
        assert_eq!(hash_of(&c), hash_of("auth.Login"));
    }
}
