use core::fmt;

use crate::Context;
use crate::alloc::Allocator;
use crate::de::{Decode, DecodeFields, Decoder, EntryDecoder, FieldsBuilder, MapDecoder};

use super::m;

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
                            return Err(m::invalid_field_tag(cx, type_name, Option::<()>::None));
                        }
                    }
                }
            } else if T::MATCHES_USIZE {
                let key: usize = Decode::<'de, D::Mode, D::Allocator>::decode(entry.decode_key()?)?;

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
                            return Err(m::invalid_field_tag(cx, type_name, Option::<()>::None));
                        }
                    }
                }
            }
        }

        cx.leave_struct();
        builder.finish(cx)
    })
}
