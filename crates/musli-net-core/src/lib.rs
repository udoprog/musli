//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/musli-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/musli)
//! [<img alt="crates.io" src="https://img.shields.io/crates/v/musli-net-core.svg?style=for-the-badge&color=fc8d62&logo=rust" height="20">](https://crates.io/crates/musli-net-core)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-musli--net--core-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/musli-net-core)
//!
//! Shared API definitions and wire protocol types for Müsli networking.
//!
//! Depend on this crate in API libraries shared by clients and servers. Runtime
//! codecs and framework integrations live in [musli-net](https://docs.rs/musli-net),
//! which re-exports this crate as `api`.
//!
//! * Typed endpoints, requests, responses and broadcasts through [`define!`].
//! * Wire protocol identifiers, headers, metadata and socket mode descriptors.
//! * Zero codec or framework dependencies — only `musli-core` and `musli-net-macros`.
//!
//! Everything except [`Metadata`] and [`MetadataError`] is available in pure
//! `no_std` without `alloc`, including [`define!`], [`Endpoint`], [`Request`],
//! [`Broadcast`], and [`DecodeBody`]. Enable `alloc` (included in the default
//! `std` feature) for [`Metadata`] and [`MetadataError`].
//!
//! Core is versioned independently of the runtime integrations. Public Rust
//! types and methods follow semantic versioning; hidden macro support is tied
//! to the matching macro release. Serialization bounds use `musli-core`'s
//! traits, so compatible users must share the same `musli-core` major version.
//!
//! Peers must speak the same [`VERSION`]. Within a major release, [`VERSION`]
//! is frozen; changing the wire protocol requires a new major version and a
//! coordinated peer upgrade. Application versions are negotiated separately.
//!
//! ```
//! use musli_core::{Decode, Encode};
//!
//! #[derive(Encode)]
//! pub struct Hello;
//!
//! #[derive(Decode)]
//! pub struct Greeting<'a> {
//!     pub text: &'a str,
//! }
//!
//! musli_net_core::define! {
//!     pub type HelloEndpoint;
//!
//!     impl Endpoint for HelloEndpoint {
//!         impl Request for Hello;
//!         type Response<'de> = Greeting<'de>;
//!     }
//! }
//! ```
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
//! MIME type negotiated during [`MessageId::NEGOTIATE`]. Messages with no body
//! simply end immediately after the envelope.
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
//! A client which finds that the server speaks another version closes the
//! connection and reports it as an unsupported version, with both versions. It
//! does not reconnect, since that reaches the same server. A page usually
//! responds by reloading. A page built on protocol version 3 or earlier does
//! not learn this, and keeps reconnecting until it is reloaded by hand.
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
//! Body formats are identified by MIME type (for example `application/json` or
//! `application/vnd.musli.wire`) and negotiated once per connection via the
//! reserved [`Metadata::CONTENT_TYPE`] (`$content-type`) entry in the
//! [`MessageId::NEGOTIATE`] metadata block. The exchange is:
//!
//! 1. The server sends [`MessageId::SERVER_HELLO`] as soon as the connection is
//!    established. This carries no body.
//! 2. The client responds with a [`MessageId::NEGOTIATE`] request whose body is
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
//!    [`MessageId::SERVER_HELLO`].
//! 2. The client compares it with its own. It always sends its
//!    [`MessageId::NEGOTIATE`] request, stating its own version in the same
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
//!
//! # Connection metadata
//!
//! The body of a [`MessageId::NEGOTIATE`] request is a block of named string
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

#![deny(missing_docs)]
#![no_std]
#![cfg_attr(doc_cfg, feature(doc_cfg))]
#![cfg_attr(not(feature = "alloc"), allow(rustdoc::broken_intra_doc_links))]

#[cfg(feature = "alloc")]
extern crate alloc;

mod api;
pub use self::api::{
    AtomicChannelId, Broadcast, BroadcastWithEvent, ChannelId, Decodable, DecodeBody, EncodeBody,
    Endpoint, ErrorMessage, Event, Id, IdSet, MessageId, Mode, ParseMessageIdError, ParseModeError,
    Request, RequestHeader, ResponseHeader, VERSION,
};

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
pub use self::api::{Metadata, MetadataError};

mod macros;

#[doc(hidden)]
pub mod __macros {
    pub use core::fmt;
    pub use musli_net_macros::define;

    #[inline]
    pub const fn macro_new_id(id: &str) -> crate::MessageId {
        crate::MessageId::const_new(id)
    }
}
