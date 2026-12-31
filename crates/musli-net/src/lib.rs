//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/musli-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/musli)
//! [<img alt="crates.io" src="https://img.shields.io/crates/v/musli-net.svg?style=for-the-badge&color=fc8d62&logo=rust" height="20">](https://crates.io/crates/musli-net)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-musli--net-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/musli-net)
//!
//! This crate provides a set of utilities for working with various web-based
//! APIs and [Müsli].
//!
//! Shared API crates can depend on [musli-net-core] alone. This crate re-exports
//! its API types through [`mod@api`], so the same definitions work with browser
//! clients, native clients and servers. Framework integrations and protocol
//! codecs can evolve independently of the shared definitions.
//!
//! The wire protocol spoken by clients and servers is documented in [`protocol`].
//!
//! [musli-net-core]: https://docs.rs/musli-net-core
//!
//! It includes support for:
//! - [`axum`] [`Json`] integration, allowing you to use Müsli for serialization
//!   and deserialization in your Axum applications.
//! - [`axum`] [`ws::Server`] integration, allowing you to build the server side
//!   of the websocket protocol this crate implements.
//! - [`yew`] integration, allowing you to use Müsli for communicating with
//!   websocket clients using a well-defined API.
//! - [`leptos`] integration, doing the same for Leptos applications.
//! - [`tokio-tungstenite`] integration through [`tungstenite029`] and
//!   [`tungstenite030`], allowing non-browser clients to talk to the same
//!   websocket API.
//!
//! Note that the organization of the modules include the version of the corresponding
//! crate. Unstable versions are prefixed with `0`, such as [`yew023`].
//!
//! See the following modules for how to use:
//! * [`axum08`] for [`axum`] `0.8.x` integration.
//! * [`tungstenite029`] for [`tokio-tungstenite`] `0.29.x` integration.
//! * [`tungstenite030`] for [`tokio-tungstenite`] `0.30.x` integration.
//! * [`yew022`] for [`yew`] `0.22.x` integration.
//! * [`yew023`] for [`yew`] `0.23.x` integration.
//! * [`leptos08`] for [`leptos`] `0.8.x` integration.
//! * [`web03`] for [`web-sys`] `0.3.x` integration.
//!
//! <br>
//!
//! ## Features
//!
//! * A wasm-compatible and convenient websocket protocol with support for
//!   request-reply and broadcasts.
//! * [Channel support] allowing the server to identify the source of a message
//!   and clients to correlate messages.
//! * [Typed request errors]. A handler can fail a request with an error the
//!   client decodes back into its type, rather than a message it has to parse.
//! * A [negotiable body format], identified by MIME type (such as
//!   `application/vnd.musli.wire` or `application/json`), so a client can pick
//!   how much schema evolution it needs and the server adapts to it. Message
//!   envelopes never depend on the outcome, so negotiation itself is always
//!   readable.
//! * A [selectable socket mode], so a connection can be switched from binary
//!   frames to text ones whose envelope is a block of `<key>: <value>` lines.
//!   Together with [`Format::Json`] this makes the whole conversation readable
//!   in a proxy or a browser inspector, which is what it is for.
//! * An [explicitly versioned] protocol. Every message states the [`VERSION`]
//!   it was written against and a header which is not recognized is refused
//!   rather than skipped, so peers which do not speak the same protocol part
//!   ways before either has acted on what the other said.
//! * An optional [application version] in the handshake, so a page which was
//!   loaded before the server was upgraded learns that it has to reload instead
//!   of talking to an API which has moved on. It learns the same if the protocol
//!   has changed, unless it was built on protocol version 3 or earlier.
//!
//! The available formats, from most compact to most capable, are
//! [`Format::Packed`], [`Format::Storage`], [`Format::Wire`] (the default, and
//! the least capable one which is fully upgrade safe), [`Format::Descriptive`]
//! and [`Format::Json`]. Each is gated behind a `format-*` feature.
//!
//! <br>
//!
//! ## Choosing a format
//!
//! The body of every message is encoded with one format per connection. The
//! envelope around it never depends on the choice, so the two sides can always
//! talk long enough to settle it.
//!
//! * The client asks. Call `format` on the service builder (`ServiceBuilder`
//!   in the browser and `client::ServiceBuilder` for native clients) with a
//!   `Format`. A client which says nothing speaks `Format::Wire`, which tolerates
//!   fields being added, removed and unknown, so client and server can be
//!   deployed separately. `Format` implements `FromStr` and `Display`, so a
//!   choice can come from a configuration value or a query string, as in
//!   `"json".parse::<Format>()`. Use [`format::is_supported`] (or
//!   [`format::supported`]) to check which formats were compiled into this
//!   build.
//! * The server accepts. By default it accepts every format it was built with.
//!   Call `with_formats` on the server to narrow that to a list, such as
//!   `.with_formats(&[Format::Wire, Format::Json])`. This can never add a format
//!   which was not built in.
//! * A request for a format the server does not accept is reported to the client
//!   through its `on_error` callback and the connection continues with
//!   `Format::Wire`. The format in use can be read back with `format()` on the
//!   client's handle. Typed request errors are encoded in the connection's
//!   format too.
//! * A client that requests `Format::Json` can also ask for text frames with
//!   `mode(Mode::Text)`, which makes the whole conversation readable in a
//!   browser inspector. Text frames require a human readable format.
//! * The application version of the handshake is independent of the format. It
//!   is what tells an old page that the server has moved on.
//!
//! A format is only available if its `format-*` feature is enabled, in the
//! crate that performs the encoding. `format-wire` is on wherever `api` is, so
//! `Format::Wire` is always available.
//!
//! | Role | Features to enable | Notes |
//! |-|-|-|
//! | Shared API crate | `musli-net-core` | The default features provide the API definitions without codec or framework dependencies. |
//! | Server | `axum08` | Enables `format-storage` and `format-wire`. Add `format-descriptive`, `format-json` or `format-packed` for each further format it should accept. |
//! | Browser client | `yew022`, `yew023`, `leptos08` or `web03` | Enables `format-storage` and `format-wire`. Add the `format-*` feature of any other format it selects. |
//! | Native client | `tungstenite029` or `tungstenite030` | Enables `format-storage` and `format-wire`. Add the `format-*` feature of any other format it selects. |
//!
//! Only enable what is used. A browser client which never calls `format` speaks
//! `Format::Wire` and needs no `format-*` feature of its own, and a server which
//! only serves such clients does not need `format-descriptive` or `format-json`.
//! Cargo unifies features across a build, so in a workspace a `format-*` feature
//! enabled by one crate is on for every crate that uses `musli-net`. Check what
//! each crate really selects.
//!
//! The `json` feature is unrelated: it provides the `Json` extractor for `axum`
//! and does not enable `format-json`. The `formats` feature enables every
//! `format-*` feature at once.
//!
//! [Channel support]: crate::web::Handle::channel
//! [`Format::Descriptive`]: crate::Format::Descriptive
//! [`Format::Json`]: crate::Format::Json
//! [`Format::Packed`]: crate::Format::Packed
//! [`Format::Storage`]: crate::Format::Storage
//! [`Format::Wire`]: crate::Format::Wire
//! [negotiable body format]: crate::protocol#wire-format
//! [selectable socket mode]: crate::protocol#the-text-envelope
//! [explicitly versioned]: crate::protocol#the-protocol-version
//! [application version]: crate::protocol#application-versions
//! [Typed request errors]: crate::ws#errors
//! [`VERSION`]: crate::protocol::VERSION
//!
//! <br>
//!
//! ## Examples
//!
//! * [`api`] is the example crate which defines API types shared between server
//!   and client.
//! * [`server`] is the axum-based server implementation.
//! * [`client`] is the yew client communicating with the server.
//!
//! You can run the client like this:
//!
//! ```sh
//! cd examples/client && trug serve
//! ```
//!
//! You can run the server like this:
//!
//! ```sh
//! cd examples/server && cargo run
//! ```
//!
//! [`api`]: <https://github.com/udoprog/musli/tree/main/crates/musli-net/examples/api/>
//! [`axum`]: <https://docs.rs/axum>
//! [`client`]: <https://github.com/udoprog/musli/tree/main/crates/musli-net/examples/client/>
//! [`leptos`]: <https://docs.rs/leptos>
//! [`server`]: <https://github.com/udoprog/musli/tree/main/crates/musli-net/examples/server/>
//! [`tokio-tungstenite`]: <https://docs.rs/tokio-tungstenite>
//! [`web-sys`]: <https://docs.rs/web-sys>
//! [`yew`]: <https://yew.rs>
//! [Müsli]: <https://github.com/udoprog/musli>

#![no_std]
#![cfg_attr(doc_cfg, feature(doc_cfg))]
#![allow(clippy::type_complexity)]

#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "axum08")]
mod buf;
#[cfg(feature = "axum08")]
use self::buf::Buf;

#[cfg(feature = "json")]
mod json;
#[cfg(feature = "json")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "json")))]
pub use self::json::Json;

#[doc(inline)]
#[cfg(feature = "api")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "api")))]
pub use self::api::MessageId;
#[cfg(feature = "api")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "api")))]
pub use self::format::{Format, ParseFormatError};
#[doc(inline)]
#[cfg(feature = "api")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "api")))]
pub use self::protocol::{AtomicChannelId, ChannelId, Metadata, Mode, VERSION};
#[cfg(feature = "api")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "api")))]
pub use musli_net_core as api;

#[macro_use]
mod macros;

#[cfg(feature = "api")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "api")))]
pub mod format;

#[cfg(feature = "api")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "api")))]
pub mod protocol;

#[cfg(feature = "axum08")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "axum08")))]
pub mod axum08;

#[cfg(feature = "client")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "client")))]
pub mod client;

#[cfg(feature = "tungstenite029")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "tungstenite029")))]
pub mod tungstenite029;

#[cfg(feature = "tungstenite030")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "tungstenite030")))]
pub mod tungstenite030;

#[cfg(feature = "web03")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "web03")))]
pub mod web;

#[cfg(feature = "web03")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "web03")))]
pub mod web03;

#[cfg(feature = "yew022")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "yew022")))]
pub mod yew022;

#[cfg(feature = "yew023")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "yew023")))]
pub mod yew023;

#[cfg(feature = "leptos08")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "leptos08")))]
pub mod leptos08;

#[cfg(any(feature = "yew022", feature = "yew023"))]
mod implicit_clone06;

#[cfg(feature = "ws")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "ws")))]
pub mod ws;

#[doc(hidden)]
pub mod __macros {
    pub use core::fmt;
}
