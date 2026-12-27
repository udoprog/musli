use crate::int::continuation as c;
use crate::int::zigzag as zig;
use crate::int::{Signed, Unsigned, UnsignedOps};
use crate::{Context, Options, Reader, Writer};

use super::tag::{DATA_MASK, Kind, Tag};

/// The tag of a `usize` or `isize` which is written with the fixed width of `T`.
#[inline]
const fn fixed_tag<T>() -> Tag
where
    T: Unsigned,
{
    const { Tag::new(Kind::Prefix, T::BYTES) }
}

/// Decode the tag of a `usize` or `isize` with the fixed width of `T`.
///
/// Older versions wrote a tag with twice the size of the value which followed.
/// It is accepted so that what they stored can still be read, which is
/// unambiguous since the width is known from the options. Skipping over a value
/// only has the tag to go by, so it cannot support the old one.
#[inline]
fn decode_fixed_tag<'de, C, R, T>(cx: C, mut reader: R) -> Result<(), C::Error>
where
    C: Context,
    R: Reader<'de>,
    T: Unsigned,
{
    let expected = fixed_tag::<T>();
    let old = const { Tag::new(Kind::Prefix, T::BYTES * 2) };

    let tag = Tag::from_byte(reader.read_byte(cx)?);

    if tag != expected && tag != old {
        return Err(cx.message(format_args!(
            "Expected fixed {} bytes prefix tag, but got {tag:?}",
            T::BYTES
        )));
    }

    Ok(())
}

/// Governs how usize lengths are encoded into a [`Writer`].
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn encode_length<C, W, const OPT: Options>(
    cx: C,
    mut writer: W,
    value: usize,
) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
{
    match crate::options::length::<OPT>() {
        crate::options::Width::Variable => {
            if value.is_smaller_than(DATA_MASK) {
                writer.write_byte(cx, Tag::new(Kind::Continuation, value.as_byte()).byte())
            } else {
                writer.write_byte(cx, Tag::empty(Kind::Continuation).byte())?;
                c::encode(cx, writer, value)
            }
        }
        width => {
            let bo = crate::options::byteorder::<OPT>();

            macro_rules! fixed {
                ($ty:ty) => {{
                    let Ok(value) = <$ty>::try_from(value) else {
                        return Err(cx.message("Numerical value out of bounds for usize"));
                    };

                    writer.write_byte(cx, fixed_tag::<$ty>().byte())?;
                    value.write_bytes(cx, writer, bo)
                }};
            }

            crate::options::width_arm!(width, fixed)
        }
    }
}

/// Governs how isize values are encoded into a [`Writer`].
///
/// Note that this is separate from [`encode_length`], since a negative value
/// has to be narrowed as a signed value rather than reinterpreted as a `usize`
/// at the width of the host. The framing is identical, so skipping over the
/// value does not have to care which of the two wrote it.
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn encode_isize<C, W, const OPT: Options>(
    cx: C,
    mut writer: W,
    value: isize,
) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
{
    match crate::options::length::<OPT>() {
        crate::options::Width::Variable => {
            let value = zig::encode(value);

            if value.is_smaller_than(DATA_MASK) {
                writer.write_byte(cx, Tag::new(Kind::Continuation, value.as_byte()).byte())
            } else {
                writer.write_byte(cx, Tag::empty(Kind::Continuation).byte())?;
                c::encode(cx, writer, value)
            }
        }
        width => {
            let bo = crate::options::byteorder::<OPT>();

            macro_rules! fixed {
                ($signed:ty, $unsigned:ty) => {{
                    let Ok(value) = <$signed>::try_from(value) else {
                        return Err(cx.message("Numerical value out of bounds for isize"));
                    };

                    writer.write_byte(cx, fixed_tag::<$unsigned>().byte())?;
                    <$unsigned as UnsignedOps>::write_bytes(value as $unsigned, cx, writer, bo)
                }};
            }

            crate::options::signed_width_arm!(width, fixed)
        }
    }
}

/// Governs how isize values are decoded from a [`Reader`].
#[inline]
pub(crate) fn decode_isize<'de, C, R, const OPT: Options>(
    cx: C,
    mut reader: R,
) -> Result<isize, C::Error>
where
    C: Context,
    R: Reader<'de>,
{
    match crate::options::length::<OPT>() {
        crate::options::Width::Variable => {
            let tag = Tag::from_byte(reader.read_byte(cx)?);

            if tag.kind() != Kind::Continuation {
                return Err(cx.message("Expected continuation"));
            }

            let value = if let Some(data) = tag.data() {
                usize::from_byte(data)
            } else {
                c::decode(cx, reader)?
            };

            Ok(zig::decode(value))
        }
        width => {
            let bo = crate::options::byteorder::<OPT>();

            macro_rules! fixed {
                ($signed:ty, $unsigned:ty) => {{
                    decode_fixed_tag::<_, _, $unsigned>(cx, reader.borrow_mut())?;
                    let value = <$unsigned as UnsignedOps>::read_bytes(cx, reader, bo)?;

                    // NB: sign extended through the signed type of the width.
                    #[allow(irrefutable_let_patterns)]
                    let Ok(value) = isize::try_from(value as $signed) else {
                        return Err(cx.message("Value type out of bounds for isize"));
                    };

                    Ok(value)
                }};
            }

            crate::options::signed_width_arm!(width, fixed)
        }
    }
}

/// Governs how usize lengths are decoded from a [`Reader`].
#[inline]
pub(crate) fn decode_length<'de, C, R, const OPT: Options>(
    cx: C,
    mut reader: R,
) -> Result<usize, C::Error>
where
    C: Context,
    R: Reader<'de>,
{
    match crate::options::length::<OPT>() {
        crate::options::Width::Variable => {
            let tag = Tag::from_byte(reader.read_byte(cx)?);

            if tag.kind() != Kind::Continuation {
                return Err(cx.message("Expected continuation"));
            }

            if let Some(data) = tag.data() {
                Ok(usize::from_byte(data))
            } else {
                c::decode(cx, reader)
            }
        }
        width => {
            let bo = crate::options::byteorder::<OPT>();

            macro_rules! fixed {
                ($ty:ty) => {{
                    decode_fixed_tag::<_, _, $ty>(cx, reader.borrow_mut())?;

                    #[allow(irrefutable_let_patterns)]
                    let Ok(value) = usize::try_from(<$ty>::read_bytes(cx, reader, bo)?) else {
                        return Err(cx.message("Value type out of bounds for usize"));
                    };

                    Ok(value)
                }};
            }

            crate::options::width_arm!(width, fixed)
        }
    }
}

/// Governs how unsigned integers are encoded into a [`Writer`].
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn encode_unsigned<C, W, T, const OPT: Options>(
    cx: C,
    mut writer: W,
    value: T,
) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
    T: UnsignedOps,
{
    match crate::options::integer::<OPT>() {
        crate::options::Integer::Variable => {
            if value.is_smaller_than(DATA_MASK) {
                writer.write_byte(cx, Tag::new(Kind::Continuation, value.as_byte()).byte())
            } else {
                writer.write_byte(cx, Tag::empty(Kind::Continuation).byte())?;
                c::encode(cx, writer, value)
            }
        }
        crate::options::Integer::Fixed => {
            let bo = crate::options::byteorder::<OPT>();
            writer.write_byte(cx, Tag::new(Kind::Prefix, T::BYTES).byte())?;
            value.write_bytes(cx, writer, bo)
        }
    }
}

/// Governs how unsigned integers are decoded from a [`Reader`].
#[inline]
pub(crate) fn decode_unsigned<'de, C, R, T, const OPT: Options>(
    cx: C,
    mut reader: R,
) -> Result<T, C::Error>
where
    C: Context,
    R: Reader<'de>,
    T: UnsignedOps,
{
    match crate::options::integer::<OPT>() {
        crate::options::Integer::Variable => {
            let tag = Tag::from_byte(reader.read_byte(cx)?);

            if tag.kind() != Kind::Continuation {
                return Err(cx.message("Expected continuation"));
            }

            if let Some(data) = tag.data() {
                Ok(T::from_byte(data))
            } else {
                c::decode(cx, reader)
            }
        }
        crate::options::Integer::Fixed => {
            let bo = crate::options::byteorder::<OPT>();

            if Tag::from_byte(reader.read_byte(cx)?) != Tag::new(Kind::Prefix, T::BYTES) {
                return Err(cx.message("Expected fixed integer"));
            }

            T::read_bytes(cx, reader, bo)
        }
    }
}

/// Governs how signed integers are encoded into a [`Writer`].
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn encode_signed<C, W, T, const OPT: Options>(
    cx: C,
    writer: W,
    value: T,
) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
    T: Signed,
    T::Unsigned: UnsignedOps,
{
    let value = zig::encode(value);
    encode_unsigned::<C, W, T::Unsigned, OPT>(cx, writer, value)
}

/// Governs how signed integers are decoded from a [`Reader`].
#[inline]
pub(crate) fn decode_signed<'de, C, R, T, const OPT: Options>(
    cx: C,
    reader: R,
) -> Result<T, C::Error>
where
    C: Context,
    R: Reader<'de>,
    T: Signed,
    T::Unsigned: UnsignedOps,
{
    let value = decode_unsigned::<C, R, T::Unsigned, OPT>(cx, reader)?;
    Ok(zig::decode(value))
}
