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

/// Internal implementation details of musli.
///
/// Using these directly is not supported.
#[doc(hidden)]
pub mod __priv {
    pub use crate::alloc::Allocator;
    #[cfg(feature = "alloc")]
    pub use crate::alloc::Global;
    use crate::alloc::String;
    pub use crate::context::Context;
    pub use crate::de::__traits::ReplayFieldsBuilder;
    pub use crate::de::flatten::{Claimed, FlatDecoder};
    pub use crate::de::{
        AsDecoder, Decode, DecodeBytes, DecodeFields, DecodePacked, DecodeTrace, Decoder,
        EntryDecoder, FieldsBuilder, MapDecoder, SequenceDecoder, SizeHint, TryFastDecode,
        VariantDecoder,
    };
    pub use crate::en::{
        Encode, EncodeBytes, EncodePacked, EncodeTrace, Encoder, EntryEncoder, MapEncoder,
        SequenceEncoder, TryFastEncode, VariantEncoder,
    };
    pub use crate::hint::MapHint;
    pub use crate::never::Never;

    pub use crate::display::{decode as display_decode, encode as display_encode};

    pub use ::core::fmt;
    pub use ::core::marker::PhantomData;
    pub use ::core::mem::{needs_drop, offset_of, size_of};
    pub use ::core::option::Option;
    pub use ::core::result::Result;
    pub use ::core::str::FromStr;

    #[inline]
    pub fn default<T>() -> T
    where
        T: ::core::default::Default,
    {
        ::core::default::Default::default()
    }

    /// Test if a value is equal to its [`Default`] value, used by
    /// `#[musli(skip_default)]`.
    #[inline]
    pub fn is_default<T>(value: &T) -> bool
    where
        T: ::core::default::Default + ::core::cmp::PartialEq,
    {
        *value == T::default()
    }

    /// Test if a value is equal to the value constructed by `default`, used
    /// by `#[musli(skip_default, default = <path>)]`.
    #[inline]
    pub fn is_default_with<T>(value: &T, default: impl FnOnce() -> T) -> bool
    where
        T: ::core::cmp::PartialEq,
    {
        *value == default()
    }

    /// Note that this returns `true` if skipping was unsupported.
    #[inline]
    pub fn skip<'de, D>(decoder: D) -> Result<bool, D::Error>
    where
        D: Decoder<'de>,
    {
        Ok(decoder.try_skip()?.is_unsupported())
    }

    /// Note that this returns `true` if skipping was unsupported.
    #[inline]
    pub fn skip_field<'de, D>(decoder: D) -> Result<bool, D::Error>
    where
        D: EntryDecoder<'de>,
    {
        skip(decoder.decode_value()?)
    }

    /// Collect and allocate a string from a [`Display`] implementation.
    ///
    /// [`Display`]: fmt::Display
    #[inline]
    pub fn collect_string<C>(
        cx: C,
        value: impl fmt::Display,
    ) -> Result<String<C::Allocator>, C::Error>
    where
        C: Context,
    {
        match crate::alloc::collect_string(cx.alloc(), value) {
            Ok(string) => Ok(string),
            Err(error) => Err(cx.message(error)),
        }
    }

    /// Begin encoding a named struct field into a map encoder without a per-field closure.
    #[cfg_attr(debug_assertions, inline)]
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn begin_named_field<'a, E, K>(
        map: &'a mut E,
        field: &'static str,
        key: &K,
    ) -> Result<E::EncodeEntry<'a>, E::Error>
    where
        E: MapEncoder,
        K: ?Sized + Encode<E::Mode> + fmt::Display,
    {
        map.cx().enter_named_field(field, key);
        let mut entry = map.encode_entry()?;
        key.encode(entry.encode_key()?)?;
        Ok(entry)
    }

    /// Begin encoding an unnamed struct field into a map encoder without a per-field closure.
    #[cfg_attr(debug_assertions, inline)]
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn begin_unnamed_field<'a, E, K>(
        map: &'a mut E,
        index: u32,
        key: &K,
    ) -> Result<E::EncodeEntry<'a>, E::Error>
    where
        E: MapEncoder,
        K: ?Sized + Encode<E::Mode> + fmt::Display,
    {
        map.cx().enter_unnamed_field(index, key);
        let mut entry = map.encode_entry()?;
        key.encode(entry.encode_key()?)?;
        Ok(entry)
    }

    /// Finish encoding a struct field entry and leave its tracing scope.
    #[cfg_attr(debug_assertions, inline)]
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn end_field<E>(entry: E) -> Result<(), E::Error>
    where
        E: EntryEncoder,
    {
        let cx = entry.cx();
        entry.finish_entry()?;
        cx.leave_field();
        Ok(())
    }

    /// Begin decoding a named struct field value with tracing.
    #[inline]
    pub fn begin_decode_named_field<'de, M, E, K>(
        entry: E,
        field: &'static str,
        key: &K,
    ) -> Result<<E::DecodeValue as Decoder<'de>>::WithMode<M>, E::Error>
    where
        M: 'static,
        E: EntryDecoder<'de>,
        K: ?Sized + fmt::Display,
    {
        entry.cx().enter_named_field(field, key);
        Ok(entry.decode_value()?.with_mode::<M>())
    }

    /// Begin decoding an unnamed struct field value with tracing.
    #[inline]
    pub fn begin_decode_unnamed_field<'de, M, E, K>(
        entry: E,
        index: u32,
        key: &K,
    ) -> Result<<E::DecodeValue as Decoder<'de>>::WithMode<M>, E::Error>
    where
        M: 'static,
        E: EntryDecoder<'de>,
        K: ?Sized + fmt::Display,
    {
        entry.cx().enter_unnamed_field(index, key);
        Ok(entry.decode_value()?.with_mode::<M>())
    }

    /// Extract a required decoded field or report a missing-tag error.
    #[inline]
    pub fn require_field<C, T, K>(
        slot: Option<T>,
        cx: C,
        type_name: &'static str,
        tag: &K,
    ) -> Result<T, C::Error>
    where
        C: Context,
        K: ?Sized + fmt::Debug,
    {
        match slot {
            Some(value) => Ok(value),
            None => Err(m::expected_tag(cx, type_name, tag)),
        }
    }

    /// Match a string entry key through a [`FieldsBuilder`].
    #[inline]
    pub fn match_key_str<'de, M, A, B, E>(
        builder: &mut B,
        entry: &mut E,
    ) -> Result<Option<B::Field>, E::Error>
    where
        M: 'static,
        A: Allocator,
        B: FieldsBuilder<'de, M, A>,
        E: EntryDecoder<'de, Allocator = A>,
    {
        let cx = entry.cx();
        let key = entry.decode_key()?.with_mode::<M>();
        key.decode_unsized(|k: &str| builder.match_str(cx, k))
    }

    /// Match a `usize` entry key through a [`FieldsBuilder`].
    #[inline]
    pub fn match_key_usize<'de, M, A, B, E>(
        builder: &mut B,
        entry: &mut E,
    ) -> Result<Option<B::Field>, E::Error>
    where
        M: 'static,
        A: Allocator,
        B: FieldsBuilder<'de, M, A>,
        E: EntryDecoder<'de, Allocator = A>,
    {
        let cx = entry.cx();
        let key = entry.decode_key()?.with_mode::<M>();
        let k: usize = Decode::<'de, M, A>::decode(key)?;
        builder.match_usize(cx, k)
    }

    /// Decode an empty tagged struct via its [`DecodeFields`] builder.
    #[inline]
    pub fn decode_map_fields_empty<'de, T, D>(
        decoder: D,
        type_name: &'static str,
    ) -> Result<T, D::Error>
    where
        D: Decoder<'de>,
        T: DecodeFields<'de, D::Mode, D::Allocator>,
    {
        let cx = decoder.cx();
        cx.enter_struct(type_name);

        decoder.decode_map_hint(0usize, move |map| {
            let builder = T::build_fields(cx, map.size_hint())?;

            while let Some(mut entry) = map.decode_entry()? {
                let key = entry.decode_key()?;

                if skip(key)? || skip_field(entry)? {
                    return Err(m::invalid_field_tag(cx, type_name, Option::<()>::None));
                }
            }

            cx.leave_struct();
            builder.finish(cx)
        })
    }

    /// Decode a tagged struct with string keys via its [`DecodeFields`] builder.
    #[inline]
    pub fn decode_map_fields_str<'de, T, D>(
        decoder: D,
        type_name: &'static str,
        hint: usize,
    ) -> Result<T, D::Error>
    where
        D: Decoder<'de>,
        T: DecodeFields<'de, D::Mode, D::Allocator>,
    {
        let cx = decoder.cx();
        cx.enter_struct(type_name);

        decoder.decode_map_hint(hint, move |map| {
            let mut builder = T::build_fields(cx, map.size_hint())?;

            while let Some(mut entry) = map.decode_entry()? {
                let field = {
                    let key = entry.decode_key()?;
                    key.decode_unsized(|k: &str| builder.match_str(cx, k))?
                };

                match field {
                    Some(field) => builder.decode_field(field, entry)?,
                    None => {
                        if skip_field(entry)? {
                            return Err(m::invalid_field_tag(cx, type_name, Option::<()>::None));
                        }
                    }
                }
            }

            cx.leave_struct();
            builder.finish(cx)
        })
    }

    /// Decode a tagged struct with `usize` keys via its [`DecodeFields`] builder.
    #[inline]
    pub fn decode_map_fields_usize<'de, T, D>(
        decoder: D,
        type_name: &'static str,
        hint: usize,
    ) -> Result<T, D::Error>
    where
        D: Decoder<'de>,
        T: DecodeFields<'de, D::Mode, D::Allocator>,
    {
        let cx = decoder.cx();
        cx.enter_struct(type_name);

        decoder.decode_map_hint(hint, move |map| {
            let mut builder = T::build_fields(cx, map.size_hint())?;

            while let Some(mut entry) = map.decode_entry()? {
                let key: usize = Decode::<'de, D::Mode, D::Allocator>::decode(entry.decode_key()?)?;

                match builder.match_usize(cx, key)? {
                    Some(field) => builder.decode_field(field, entry)?,
                    None => {
                        if skip_field(entry)? {
                            return Err(m::invalid_field_tag(cx, type_name, key));
                        }
                    }
                }
            }

            cx.leave_struct();
            builder.finish(cx)
        })
    }

    /// Decode a tagged struct with custom unsized keys via its [`DecodeFields`] builder.
    #[inline]
    pub fn decode_map_fields_key<'de, T, D>(
        decoder: D,
        type_name: &'static str,
        hint: usize,
    ) -> Result<T, D::Error>
    where
        D: Decoder<'de>,
        T: DecodeFields<'de, D::Mode, D::Allocator>,
    {
        let cx = decoder.cx();
        cx.enter_struct(type_name);

        decoder.decode_map_hint(hint, move |map| {
            let mut builder = T::build_fields(cx, map.size_hint())?;

            while let Some(mut entry) = map.decode_entry()? {
                match builder.match_key(&mut entry)? {
                    Some(field) => builder.decode_field(field, entry)?,
                    None => {
                        if skip_field(entry)? {
                            return Err(m::invalid_field_tag(cx, type_name, Option::<()>::None));
                        }
                    }
                }
            }

            cx.leave_struct();
            builder.finish(cx)
        })
    }

    /// Decode a tagged struct with flattened fields in a single pass via its [`DecodeFields`] builder.
    #[inline]
    pub fn decode_flattened_single_pass<'de, T, D>(
        decoder: D,
        type_name: &'static str,
    ) -> Result<T, D::Error>
    where
        D: Decoder<'de>,
        T: DecodeFields<'de, D::Mode, D::Allocator>,
    {
        let cx = decoder.cx();
        cx.enter_struct(type_name);

        decoder.decode_map(move |map| {
            let mut builder = T::build_fields(cx, map.size_hint())?;

            while let Some(mut entry) = map.decode_entry()? {
                if T::MATCHES_STR {
                    let field = {
                        let key = entry.decode_key()?;
                        key.decode_unsized(|k: &str| builder.match_str(cx, k))?
                    };

                    match field {
                        Some(field) => builder.decode_field(field, entry)?,
                        None => {
                            if skip_field(entry)? {
                                return Err(m::invalid_field_tag(
                                    cx,
                                    type_name,
                                    Option::<()>::None,
                                ));
                            }
                        }
                    }
                } else if T::MATCHES_USIZE {
                    let key: usize =
                        Decode::<'de, D::Mode, D::Allocator>::decode(entry.decode_key()?)?;

                    match builder.match_usize(cx, key)? {
                        Some(field) => builder.decode_field(field, entry)?,
                        None => {
                            if skip_field(entry)? {
                                return Err(m::invalid_field_tag(cx, type_name, key));
                            }
                        }
                    }
                } else {
                    let key_mark = cx.mark();
                    let cp = entry.checkpoint();

                    match builder.match_key(&mut entry)? {
                        Some(field) => builder.decode_field(field, entry)?,
                        None => {
                            if let Some(cp) = cp {
                                cx.restore(&key_mark);
                                entry.restore(cp);
                                let key = entry.decode_key()?;

                                if skip(key)? || skip_field(entry)? {
                                    return Err(m::invalid_field_tag(
                                        cx,
                                        type_name,
                                        Option::<()>::None,
                                    ));
                                }
                            } else if skip_field(entry)? {
                                return Err(m::invalid_field_tag(
                                    cx,
                                    type_name,
                                    Option::<()>::None,
                                ));
                            }
                        }
                    }
                }
            }

            cx.leave_struct();
            builder.finish(cx)
        })
    }

    /// Construct a map hint from an `Encode` implementation.
    #[inline]
    pub fn map_hint<M>(encode: &(impl Encode<M> + ?Sized)) -> impl MapHint + '_
    where
        M: 'static,
    {
        EncodeMapHint {
            encode,
            _marker: PhantomData,
        }
    }

    pub(crate) struct EncodeMapHint<'a, T, M>
    where
        T: ?Sized,
    {
        encode: &'a T,
        _marker: PhantomData<M>,
    }

    impl<T, M> MapHint for EncodeMapHint<'_, T, M>
    where
        T: ?Sized + Encode<M>,
    {
        #[inline]
        fn get(self) -> Option<usize> {
            self.encode.size_hint()
        }
    }

    /// Helper methods to report errors.
    pub mod m {
        use core::fmt;

        use crate::Context;

        /// Report that an invalid variant tag was encountered.
        #[inline]
        pub fn invalid_variant_tag<C>(
            cx: C,
            type_name: &'static str,
            tag: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} received invalid variant tag {tag:?}"
                ))
            }

            inner(cx, type_name, &tag)
        }

        /// The value for the given tag could not be collected.
        #[inline]
        pub fn expected_tag<C>(cx: C, type_name: &'static str, tag: impl fmt::Debug) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
                cx.message(format_args!("Type {type_name} expected tag {tag:?}"))
            }

            inner(cx, type_name, &tag)
        }

        /// Trying to decode an uninhabitable type.
        #[cold]
        #[inline(never)]
        pub fn uninhabitable<C>(cx: C, type_name: &'static str) -> C::Error
        where
            C: Context,
        {
            cx.message(format_args!(
                "Type {type_name} cannot be decoded since it's uninhabitable"
            ))
        }

        /// Encountered an unsupported field tag.
        #[inline]
        pub fn invalid_field_tag<C>(
            cx: C,
            type_name: &'static str,
            tag: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} received invalid field tag {tag:?}"
                ))
            }

            inner(cx, type_name, &tag)
        }

        /// Expected another field to decode.
        #[inline]
        pub fn expected_field_adjacent<C>(
            cx: C,
            type_name: &'static str,
            tag: impl fmt::Debug,
            content: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(
                cx: C,
                type_name: &'static str,
                tag: &dyn fmt::Debug,
                content: &dyn fmt::Debug,
            ) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} expected adjacent field {tag:?} or {content:?}"
                ))
            }

            inner(cx, type_name, &tag, &content)
        }

        /// Missing adjacent tag when decoding.
        #[inline]
        pub fn missing_adjacent_tag<C>(
            cx: C,
            type_name: &'static str,
            tag: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} is missing adjacent tag {tag:?}"
                ))
            }

            inner(cx, type_name, &tag)
        }

        /// Encountered an unsupported field tag.
        #[inline]
        pub fn invalid_field_string_tag<C>(
            cx: C,
            type_name: &'static str,
            field: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(
                cx: C,
                type_name: &'static str,
                field: &dyn fmt::Debug,
            ) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} received invalid field tag {field:?}"
                ))
            }

            inner(cx, type_name, &field)
        }

        /// Missing variant field required to decode.
        #[cold]
        #[inline(never)]
        pub fn tagged_enum_unsupported<C>(cx: C, type_name: &'static str) -> C::Error
        where
            C: Context,
        {
            cx.message(format_args!(
                "Encoding format does not support decoding type {type_name} as a tagged enum"
            ))
        }

        /// Missing variant field required to decode.
        #[inline]
        pub fn missing_variant_field<C>(
            cx: C,
            type_name: &'static str,
            tag: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} is missing variant field {tag:?}"
                ))
            }

            inner(cx, type_name, &tag)
        }

        /// Encountered an unsupported variant field.
        #[inline]
        pub fn invalid_variant_field_tag<C>(
            cx: C,
            type_name: &'static str,
            variant: impl fmt::Debug,
            tag: impl fmt::Debug,
        ) -> C::Error
        where
            C: Context,
        {
            #[cold]
            #[inline(never)]
            fn inner<C: Context>(
                cx: C,
                type_name: &'static str,
                variant: &dyn fmt::Debug,
                tag: &dyn fmt::Debug,
            ) -> C::Error {
                cx.message(format_args!(
                    "Type {type_name} received invalid variant field tag {tag:?} for variant {variant:?}",
                ))
            }

            inner(cx, type_name, &variant, &tag)
        }

        /// Untagged enum could not be decoded.
        #[cold]
        #[inline(never)]
        pub fn untagged_mismatch<C>(cx: C, type_name: &'static str) -> C::Error
        where
            C: Context,
        {
            cx.message(format_args!("No variant of {type_name} could be decoded"))
        }

        /// Flattened field decoding is not supported by the format.
        #[cold]
        #[inline(never)]
        pub fn flatten_unsupported<C>(cx: C, type_name: &'static str) -> C::Error
        where
            C: Context,
        {
            cx.message(format_args!(
                "Encoding format does not support decoding flattened fields in type {type_name}"
            ))
        }
    }
}
