use crate::mode::DefaultMode;
use crate::{Allocator, Context, Decode, Decoder, Encode, Encoder};

/// Platform tag used by certain platform-specific implementations.
#[repr(u8)]
pub(super) enum PlatformTag {
    Unix = 0,
    Windows = 1,
}

impl<M> Encode<M> for PlatformTag
where
    M: DefaultMode,
{
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        if M::IS_TEXT {
            encoder.encode(match self {
                PlatformTag::Unix => "unix",
                PlatformTag::Windows => "windows",
            })
        } else {
            encoder.encode_u8(match self {
                PlatformTag::Unix => 0,
                PlatformTag::Windows => 1,
            })
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for PlatformTag
where
    M: DefaultMode,
    A: Allocator,
{
    /// The tag cannot inhabit all possible bit patterns of a `u8`.
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        let cx = decoder.cx();

        if M::IS_TEXT {
            decoder.decode_unsized(|value: &str| match value {
                "unix" => Ok(PlatformTag::Unix),
                "windows" => Ok(PlatformTag::Windows),
                _ => Err(cx.message(format_args!("Unsupported platform tag `{value}`"))),
            })
        } else {
            match decoder.decode_u8()? {
                0 => Ok(PlatformTag::Unix),
                1 => Ok(PlatformTag::Windows),
                _ => Err(cx.message("Unsupported platform tag")),
            }
        }
    }
}
