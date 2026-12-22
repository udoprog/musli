use std::fmt;
use std::marker::PhantomData;

use musli::Context;
use musli::de::Decoder;

pub struct MyDecoder<C, M> {
    cx: C,
    _marker: PhantomData<M>,
}

#[musli::trait_defaults]
impl<'de, C, M> Decoder<'de> for MyDecoder<C, M>
where
    C: Context,
    M: 'static,
{
    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "32-bit unsigned integers")
    }

    #[inline]
    fn decode_u32(self) -> Result<u32, Self::Error> {
        Ok(42)
    }
}

pub struct DocumentedDecoder<C, M> {
    cx: C,
    _marker: PhantomData<M>,
}

/// Attributes on the implementation are kept.
#[musli::trait_defaults]
/// Also when they come after the attribute.
#[cfg(test)]
#[allow(clippy::needless_lifetimes)]
impl<'de, C, M> Decoder<'de> for DocumentedDecoder<C, M>
where
    C: Context,
    M: 'static,
{
    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nothing")
    }
}

// If the attribute is not kept this conflicts with the implementation above.
#[musli::trait_defaults]
#[cfg(not(test))]
impl<'de, C, M> Decoder<'de> for DocumentedDecoder<C, M>
where
    C: Context,
    M: 'static,
{
    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nothing")
    }
}
