use core::any::type_name;
use core::fmt;

use crate::int::continuation as c;
use crate::int::zigzag as zig;
use crate::int::{Signed, Unsigned};
use crate::{Context, Reader, Writer};

use super::tag::{F32, F64, Kind, NumberKind, Tag};

#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn encode_typed_unsigned<C, W, T>(
    cx: C,
    writer: W,
    bits: u8,
    value: T,
) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
    T: Unsigned,
{
    encode_typed(cx, writer, bits, value)
}

#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn encode_typed_signed<C, W, T>(
    cx: C,
    writer: W,
    bits: u8,
    value: T,
) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
    T: Signed,
{
    encode_typed(cx, writer, bits, zig::encode(value))
}

#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
fn encode_typed<C, W, T>(cx: C, mut writer: W, bits: u8, value: T) -> Result<(), C::Error>
where
    C: Context,
    W: Writer,
    T: Unsigned,
{
    writer.write_byte(cx, Tag::new(Kind::Number, bits).byte())?;
    c::encode_inline(cx, writer, value)
}

/// Decode any kind of number as an unsigned integer.
#[inline]
pub(crate) fn decode_typed_unsigned<'de, C, R, T>(cx: C, mut reader: R) -> Result<T, C::Error>
where
    C: Context,
    R: Reader<'de>,
    T: Unsigned + TryFrom<u128> + TryFrom<i128>,
{
    let tag = decode_number_tag(cx, reader.borrow_mut())?;

    match tag.number_kind() {
        NumberKind::Unsigned => c::decode(cx, reader),
        _ => Number::decode(cx, reader, tag)?.into_integer(cx),
    }
}

/// Decode any kind of number as a signed integer.
#[inline]
pub(crate) fn decode_typed_signed<'de, C, R, T>(cx: C, mut reader: R) -> Result<T, C::Error>
where
    C: Context,
    R: Reader<'de>,
    T: Signed + TryFrom<u128> + TryFrom<i128>,
{
    let tag = decode_number_tag(cx, reader.borrow_mut())?;

    match tag.number_kind() {
        NumberKind::Signed => Ok(zig::decode(c::decode::<_, _, T::Unsigned>(cx, reader)?)),
        _ => Number::decode(cx, reader, tag)?.into_integer(cx),
    }
}

/// Decode any kind of number as a 32-bit float.
#[inline]
pub(crate) fn decode_typed_f32<'de, C, R>(cx: C, mut reader: R) -> Result<f32, C::Error>
where
    C: Context,
    R: Reader<'de>,
{
    let tag = decode_number_tag(cx, reader.borrow_mut())?;

    match tag.data() {
        Some(F32) => Ok(f32::from_bits(c::decode(cx, reader)?)),
        _ => Number::decode(cx, reader, tag)?.into_f32(cx),
    }
}

/// Decode any kind of number as a 64-bit float.
#[inline]
pub(crate) fn decode_typed_f64<'de, C, R>(cx: C, mut reader: R) -> Result<f64, C::Error>
where
    C: Context,
    R: Reader<'de>,
{
    let tag = decode_number_tag(cx, reader.borrow_mut())?;

    match tag.data() {
        Some(F64) => Ok(f64::from_bits(c::decode(cx, reader)?)),
        _ => Number::decode(cx, reader, tag)?.into_f64(cx),
    }
}

#[inline]
fn decode_number_tag<'de, C, R>(cx: C, mut reader: R) -> Result<Tag, C::Error>
where
    C: Context,
    R: Reader<'de>,
{
    let tag = Tag::from_byte(reader.read_byte(cx)?);

    if tag.kind() != Kind::Number {
        return Err(cx.message(format_args!("Expected {:?}, got {tag:?}", Kind::Number)));
    }

    Ok(tag)
}

/// A number of any kind, which is wide enough to hold its exact value.
///
/// It can only be converted into types which can represent that value.
#[derive(Clone, Copy)]
enum Number {
    Unsigned(u128),
    Signed(i128),
    Float(f64),
}

impl Number {
    /// Decode the number following the given `tag`.
    fn decode<'de, C, R>(cx: C, reader: R, tag: Tag) -> Result<Self, C::Error>
    where
        C: Context,
        R: Reader<'de>,
    {
        match (tag.number_kind(), tag.data()) {
            (NumberKind::Unsigned, _) => Ok(Self::Unsigned(c::decode(cx, reader)?)),
            (NumberKind::Signed, _) => Ok(Self::Signed(zig::decode(c::decode::<_, _, u128>(
                cx, reader,
            )?))),
            (NumberKind::Float, Some(F32)) => {
                Ok(Self::Float(f32::from_bits(c::decode(cx, reader)?).into()))
            }
            (NumberKind::Float, Some(F64)) => {
                Ok(Self::Float(f64::from_bits(c::decode(cx, reader)?)))
            }
            _ => Err(cx.message(format_args!("Unsupported number, got {tag:?}"))),
        }
    }

    fn into_integer<C, T>(self, cx: C) -> Result<T, C::Error>
    where
        C: Context,
        T: TryFrom<u128> + TryFrom<i128>,
    {
        // The smallest float which is too large, since `u128::MAX` rounds up.
        const END: f64 = u128::MAX as f64;

        let value = match self {
            Self::Unsigned(n) => T::try_from(n).ok(),
            Self::Signed(n) => T::try_from(n).ok(),
            // Casting saturates and drops the fraction, so the result only
            // compares equal if nothing was lost.
            Self::Float(n) if n >= 0.0 => {
                let integer = n as u128;

                if n < END && integer as f64 == n {
                    T::try_from(integer).ok()
                } else {
                    None
                }
            }
            Self::Float(n) => {
                let integer = n as i128;

                if integer as f64 == n {
                    T::try_from(integer).ok()
                } else {
                    None
                }
            }
        };

        value.ok_or_else(|| self.not_representable::<C, T>(cx))
    }

    fn into_f32<C>(self, cx: C) -> Result<f32, C::Error>
    where
        C: Context,
    {
        let value = match self {
            Self::Unsigned(n) => is_exact(n, f32::MANTISSA_DIGITS).then_some(n as f32),
            Self::Signed(n) => is_exact(n.unsigned_abs(), f32::MANTISSA_DIGITS).then_some(n as f32),
            Self::Float(n) => {
                let float = n as f32;
                (n.is_nan() || f64::from(float) == n).then_some(float)
            }
        };

        value.ok_or_else(|| self.not_representable::<C, f32>(cx))
    }

    fn into_f64<C>(self, cx: C) -> Result<f64, C::Error>
    where
        C: Context,
    {
        let value = match self {
            Self::Unsigned(n) => is_exact(n, f64::MANTISSA_DIGITS).then_some(n as f64),
            Self::Signed(n) => is_exact(n.unsigned_abs(), f64::MANTISSA_DIGITS).then_some(n as f64),
            Self::Float(n) => Some(n),
        };

        value.ok_or_else(|| self.not_representable::<C, f64>(cx))
    }

    #[cold]
    fn not_representable<C, T>(self, cx: C) -> C::Error
    where
        C: Context,
    {
        cx.message(format_args!(
            "Number {self} cannot be represented as {}",
            type_name::<T>()
        ))
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsigned(n) => n.fmt(f),
            Self::Signed(n) => n.fmt(f),
            Self::Float(n) => n.fmt(f),
        }
    }
}

/// Test if the significant bits of `n` fit in a float with the given number of
/// mantissa digits, which means that it can be converted without rounding.
fn is_exact(n: u128, digits: u32) -> bool {
    let significant = n.checked_shr(n.trailing_zeros()).unwrap_or(0);
    significant.leading_zeros() >= u128::BITS.saturating_sub(digits)
}
