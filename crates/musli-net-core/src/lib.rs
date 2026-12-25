//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/musli-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/musli)
//! [<img alt="crates.io" src="https://img.shields.io/crates/v/musli-net-core.svg?style=for-the-badge&color=fc8d62&logo=rust" height="20">](https://crates.io/crates/musli-net-core)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-musli--net--core-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/musli-net-core)
//!
//! Shared API definitions and WebSocket protocol codecs for Müsli networking.
//!
//! Depend on this crate in API libraries shared by clients and servers. Runtime
//! integrations live in [musli-net](https://docs.rs/musli-net), which re-exports
//! these same types.
//!
//! * Typed endpoints, requests, responses and broadcasts through [`define!`].
//! * Binary and text envelopes with negotiable body formats.
//! * Framework-independent codecs with borrowed decoding and opaque errors.
//!
//! Enable `alloc` for use without the standard library. The default `std`
//! feature includes `alloc`. Wire bodies are always available with `alloc`;
//! other body formats use the corresponding `format-*` features.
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
//! use musli_net_core::api;
//!
//! #[derive(Encode)]
//! pub struct Hello;
//!
//! #[derive(Decode)]
//! pub struct Greeting<'a> {
//!     pub text: &'a str,
//! }
//!
//! api::define! {
//!     pub type HelloEndpoint;
//!
//!     impl Endpoint for HelloEndpoint {
//!         impl Request for Hello;
//!         type Response<'de> = Greeting<'de>;
//!     }
//! }
//! ```

#![deny(missing_docs)]
#![no_std]
#![cfg_attr(doc_cfg, feature(doc_cfg))]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
pub mod api;
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
pub mod format;

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
pub use self::api::{AtomicChannelId, ChannelId, Format, MessageId, Metadata, Mode, VERSION};

mod macros;

#[doc(hidden)]
pub mod __macros {
    pub use core::fmt;
    pub use musli_net_macros::define;
}
