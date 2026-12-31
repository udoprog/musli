//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/musli-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/musli)
//! [<img alt="crates.io" src="https://img.shields.io/crates/v/musli-core.svg?style=for-the-badge&color=fc8d62&logo=rust" height="20">](https://crates.io/crates/musli-core)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-musli--core-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/musli-core)
//!
//! Core traits for [Müsli].
//!
//! The [`Encode`] and [`Decode`] derives exported by this crate generate code
//! which refers to `musli_core`, so a crate which depends on `musli_core` alone
//! derives them without a `#[musli(crate = ..)]` attribute:
//!
//! ```
//! use musli_core::{Decode, Encode};
//!
//! #[derive(Encode, Decode)]
//! pub struct Person<'a> {
//!     name: &'a str,
//!     age: u32,
//! }
//! ```
//!
//! If `musli_core` is renamed in `Cargo.toml`, such as with `musli_core01 = {
//! package = "musli-core", .. }`, the derives have to be told the new name with
//! `#[musli(crate = musli_core01)]`.
//!
//! [`Decode`]: derive@crate::Decode
//! [`Encode`]: derive@crate::Encode
//! [Müsli]: https://docs.rs/musli

#![deny(missing_docs)]
#![no_std]
#![cfg_attr(doc_cfg, feature(doc_cfg))]

#[cfg(feature = "alloc")]
extern crate alloc as rust_alloc;

#[cfg(feature = "std")]
extern crate std;

mod expecting;
mod impls;
mod internal;
mod never;

pub mod alloc;
#[doc(inline)]
pub use self::alloc::{Allocator, GlobalAllocator};

mod context;
#[doc(inline)]
pub use self::context::Context;

pub mod de;
#[doc(inline)]
pub use self::de::{Decode, DecodeOwned, Decoder};

pub mod display;

pub mod en;
#[doc(inline)]
pub use self::en::{Encode, Encoder};

pub mod hint;
pub mod mode;

#[doc(hidden)]
pub use musli_macros as __macros;

/// This is an attribute macro that must be used when implementing the following traits:
///
/// * [`Decoder`]
/// * [`de::Visitor`][crate::de::Visitor]
/// * [`de::UnsizedVisitor`][crate::de::UnsizedVisitor]
/// * [`Encoder`]
/// * [`de::AsDecoder`][crate::de::AsDecoder]
/// * [`de::SequenceDecoder`][crate::de::SequenceDecoder]
/// * [`de::MapDecoder`][crate::de::MapDecoder]
/// * [`de::EntryDecoder`][crate::de::EntryDecoder]
/// * [`de::EntriesDecoder`][crate::de::EntriesDecoder]
/// * [`de::VariantDecoder`][crate::de::VariantDecoder]
/// * [`en::SequenceEncoder`][crate::en::SequenceEncoder]
/// * [`en::MapEncoder`][crate::en::MapEncoder]
/// * [`en::EntryEncoder`][crate::en::EntryEncoder]
/// * [`en::EntriesEncoder`][crate::en::EntriesEncoder]
/// * [`en::VariantEncoder`][crate::en::VariantEncoder]
///
/// It is required to use because these traits might introduce new associated
/// types in the future, and this is [not yet supported] on a language level in
/// Rust. So this attribute macro polyfills any missing types automatically.
///
/// [not yet supported]: https://rust-lang.github.io/rfcs/2532-associated-type-defaults.html
///
/// Associated types for what an implementation does not support are filled in
/// with a type which can't be constructed, and `Error` and `Allocator` are the
/// ones of the context. Everything else has to be specified, like `Cx` and
/// `Mode` for an encoder or decoder.
///
/// An item with a `#[cfg(..)]` attribute is defaulted in the configurations
/// where it is not active.
///
/// # Examples
///
/// Implementing `Decoder`:
///
/// ```
/// use std::fmt;
/// use std::marker::PhantomData;
///
/// use musli_core::Context;
/// use musli_core::de::Decoder;
///
/// struct MyDecoder<C, M> {
///     cx: C,
///     _marker: PhantomData<M>,
/// }
///
/// #[musli_core::trait_defaults]
/// impl<'de, C, M> Decoder<'de> for MyDecoder<C, M>
/// where
///     C: Context,
///     M: 'static,
/// {
///     type Cx = C;
///     type Mode = M;
///     type WithMode<N>
///         = MyDecoder<C, N>
///     where
///         N: 'static;
///
///     #[inline]
///     fn with_mode<N>(self) -> Self::WithMode<N>
///     where
///         N: 'static,
///     {
///         MyDecoder {
///             cx: self.cx,
///             _marker: PhantomData,
///         }
///     }
///
///     #[inline]
///     fn cx(&self) -> Self::Cx {
///         self.cx
///     }
///
///     #[inline]
///     fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         write!(f, "32-bit unsigned integers")
///     }
///
///     #[inline]
///     fn decode_u32(self) -> Result<u32, Self::Error> {
///         Ok(42)
///     }
/// }
/// ```
///
/// Implementing `UnsizedVisitor`:
///
/// ```
/// use std::fmt;
///
/// use musli_core::Context;
/// use musli_core::de::UnsizedVisitor;
///
/// struct MyVisitor;
///
/// #[musli_core::trait_defaults]
/// impl<'de, C> UnsizedVisitor<'de, C, [u8]> for MyVisitor
/// where
///     C: Context,
/// {
///     type Ok = ();
///
///     #[inline]
///     fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         write!(f, "a reference of bytes")
///     }
/// }
/// ```
///
/// Implementing `Visitor`:
///
/// ```
/// use std::fmt;
///
/// use musli_core::Context;
/// use musli_core::de::Visitor;
///
/// struct MyVisitor;
///
/// #[musli_core::trait_defaults]
/// impl<'de, C> Visitor<'de, C> for MyVisitor
/// where
///     C: Context,
/// {
///     type Ok = ();
///
///     #[inline]
///     fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         write!(f, "a value that can be decoded into dynamic container")
///     }
/// }
/// ```
///
/// Implementing `Encoder`:
///
/// ```
/// use std::fmt;
/// use std::marker::PhantomData;
///
/// use musli_core::Context;
/// use musli_core::en::Encoder;
///
/// struct MyEncoder<'a, C, M> {
///     value: &'a mut Option<u32>,
///     cx: C,
///     _marker: PhantomData<M>,
/// }
///
/// #[musli_core::trait_defaults]
/// impl<'a, C, M> Encoder for MyEncoder<'a, C, M>
/// where
///     C: Context,
///     M: 'static,
/// {
///     type Cx = C;
///     type Mode = M;
///     type WithMode<N>
///         = MyEncoder<'a, C, N>
///     where
///         N: 'static;
///
///     #[inline]
///     fn with_mode<N>(self) -> Self::WithMode<N>
///     where
///         N: 'static,
///     {
///         MyEncoder {
///             value: self.value,
///             cx: self.cx,
///             _marker: PhantomData,
///         }
///     }
///
///     #[inline]
///     fn cx(&self) -> Self::Cx {
///         self.cx
///     }
///
///     #[inline]
///     fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         write!(f, "32-bit unsigned integers")
///     }
///
///     #[inline]
///     fn encode_u32(self, value: u32) -> Result<(), Self::Error> {
///         *self.value = Some(value);
///         Ok(())
///     }
/// }
/// ```
#[doc(inline)]
pub use musli_macros::musli_core_trait_defaults as trait_defaults;

#[doc(hidden)]
pub mod __priv;
