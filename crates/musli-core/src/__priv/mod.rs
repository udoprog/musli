//! Internal implementation details of musli.
//!
//! Using these directly is not supported.

mod de;
mod en;
pub mod m;

pub use crate::alloc::Allocator;
#[cfg(feature = "alloc")]
pub use crate::alloc::Global;
use crate::alloc::String;
pub use crate::context::Context;
pub use crate::de::__traits::ReplayFieldsBuilder;
pub use crate::de::flatten::{Claimed, FlatDecoder};
pub use crate::de::{
    AsDecoder, Decode, DecodeBytes, DecodeFields, DecodePacked, DecodeTrace, Decoder, EntryDecoder,
    FieldsBuilder, MapDecoder, SequenceDecoder, SizeHint, TryFastDecode, VariantDecoder,
};
pub use crate::display::{decode as display_decode, encode as display_encode};
pub use crate::en::{
    Encode, EncodeBytes, EncodePacked, EncodeTrace, Encoder, EntryEncoder, MapEncoder,
    SequenceEncoder, TryFastEncode, VariantEncoder,
};
pub use crate::hint::MapHint;
pub use crate::never::Never;

pub use ::core::fmt;
pub use ::core::marker::PhantomData;
pub use ::core::mem::{needs_drop, offset_of, size_of};
pub use ::core::option::Option;
pub use ::core::result::Result;
pub use ::core::str::FromStr;

pub use self::de::{
    begin_decode_named_field, begin_decode_unnamed_field, decode_flattened_single_pass,
    decode_map_fields_empty, decode_map_fields_key, decode_map_fields_str, decode_map_fields_usize,
    match_key_str, match_key_usize, require_field, skip, skip_field,
};
pub(crate) use self::en::EncodeMapHint;
pub use self::en::{begin_named_field, begin_unnamed_field, end_field, map_hint};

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

/// Collect and allocate a string from a [`Display`] implementation.
///
/// [`Display`]: fmt::Display
#[inline]
pub fn collect_string<C>(cx: C, value: impl fmt::Display) -> Result<String<C::Allocator>, C::Error>
where
    C: Context,
{
    match crate::alloc::collect_string(cx.alloc(), value) {
        Ok(string) => Ok(string),
        Err(error) => Err(cx.message(error)),
    }
}
