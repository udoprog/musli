use crate::mode::{Binary, Text};
use crate::{Allocator, Context, Decode, Decoder, Encode, Encoder};

/// Platform tag used by certain platform-specific implementations.
#[repr(u8)]
pub(super) enum PlatformTag {
    Unix = 0,
    Windows = 1,
}

impl Encode<Binary> for PlatformTag {
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = Binary>,
    {
        encoder.encode_u8(match self {
            PlatformTag::Unix => 0,
            PlatformTag::Windows => 1,
        })
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl Encode<Text> for PlatformTag {
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = Text>,
    {
        encoder.encode(match self {
            PlatformTag::Unix => "unix",
            PlatformTag::Windows => "windows",
        })
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, A> Decode<'de, Binary, A> for PlatformTag
where
    A: Allocator,
{
    /// The tag cannot inhabit all possible bit patterns of a `u8`.
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = Binary, Allocator = A>,
    {
        let cx = decoder.cx();

        match decoder.decode_u8()? {
            0 => Ok(PlatformTag::Unix),
            1 => Ok(PlatformTag::Windows),
            _ => Err(cx.message("Unsupported platform tag")),
        }
    }
}

impl<'de, A> Decode<'de, Text, A> for PlatformTag
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = Text, Allocator = A>,
    {
        let cx = decoder.cx();

        decoder.decode_unsized(|value: &str| match value {
            "unix" => Ok(PlatformTag::Unix),
            "windows" => Ok(PlatformTag::Windows),
            _ => Err(cx.message(format_args!("Unsupported platform tag `{value}`"))),
        })
    }
}
