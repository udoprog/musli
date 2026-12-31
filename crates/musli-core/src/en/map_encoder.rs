use core::fmt;
use core::marker::PhantomData;

use crate::Context;
use crate::hint::MapHint;

use super::{Encode, Encoder, EntryEncoder};

/// Encoder for a map.
pub trait MapEncoder {
    /// Context associated with the encoder.
    type Cx: Context<Error = Self::Error>;
    /// Error associated with encoding.
    type Error;
    /// The mode of the encoder.
    type Mode: 'static;
    /// Encode the next pair.
    type EncodeEntry<'this>: EntryEncoder<Cx = Self::Cx, Error = Self::Error, Mode = Self::Mode>
    where
        Self: 'this;

    /// This is a type argument used to hint to any future implementor that they
    /// should be using the `#[musli::trait_defaults]` attribute macro when
    /// implementing [`MapEncoder`].
    #[doc(hidden)]
    type __UseMusliMapEncoderAttributeMacro;

    /// Access the context associated with the encoder.
    fn cx(&self) -> Self::Cx;

    /// Encode the next map entry.
    #[must_use = "Encoders must be consumed"]
    fn encode_entry(&mut self) -> Result<Self::EncodeEntry<'_>, Self::Error>;

    /// Simplified encoder for a map entry, which ensures that encoding is
    /// always finished.
    #[inline]
    fn encode_entry_fn<F>(&mut self, f: F) -> Result<(), Self::Error>
    where
        F: FnOnce(&mut Self::EncodeEntry<'_>) -> Result<(), Self::Error>,
    {
        let mut encoder = self.encode_entry()?;
        f(&mut encoder)?;
        encoder.finish_entry()
    }

    /// Insert a map entry.
    #[inline]
    fn insert_entry<F, S>(&mut self, key: F, value: S) -> Result<(), Self::Error>
    where
        F: Encode<Self::Mode>,
        S: Encode<Self::Mode>,
    {
        self.encode_entry()?.insert_entry(key, value)?;
        Ok(())
    }

    /// Encode a map entry.
    #[doc(hidden)]
    #[inline]
    fn as_encoder(&mut self) -> AsEncoder<'_, Self>
    where
        Self: Sized,
    {
        AsEncoder { encoder: self }
    }

    /// Finish encoding a map.
    fn finish_map(self) -> Result<(), Self::Error>;
}

/// Encoder for a map.
pub struct AsEncoder<'a, E>
where
    E: ?Sized,
{
    encoder: &'a mut E,
}

#[crate::trait_defaults(crate)]
impl<'a, E> Encoder for AsEncoder<'a, E>
where
    E: MapEncoder,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Mode = E::Mode;
    type WithMode<N>
        = AsEncoderWithMode<'a, E, N>
    where
        N: 'static;
    type EncodeSome = Self;
    type EncodeMap = AsEncoderEncodeMap<'a, E>;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        AsEncoderWithMode {
            encoder: self.encoder,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a map")
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.encoder.cx()
    }

    #[inline]
    fn encode_some(self) -> Result<Self::EncodeSome, Self::Error> {
        Ok(self)
    }

    #[inline]
    fn encode_none(self) -> Result<(), Self::Error> {
        Ok(())
    }

    #[inline]
    fn encode_map(self, _: impl MapHint) -> Result<Self::EncodeMap, Self::Error> {
        Ok(AsEncoderEncodeMap {
            encoder: self.encoder,
        })
    }
}

pub struct AsEncoderEncodeMap<'a, E>
where
    E: ?Sized,
{
    encoder: &'a mut E,
}

#[crate::trait_defaults(crate)]
impl<E> MapEncoder for AsEncoderEncodeMap<'_, E>
where
    E: ?Sized + MapEncoder,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Mode = E::Mode;
    type EncodeEntry<'this>
        = E::EncodeEntry<'this>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.encoder.cx()
    }

    #[inline]
    fn encode_entry(&mut self) -> Result<Self::EncodeEntry<'_>, Self::Error> {
        self.encoder.encode_entry()
    }

    #[inline]
    fn finish_map(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Encoder for a map where the keys and values are encoded in the mode `M`.
pub struct AsEncoderWithMode<'a, E, M>
where
    E: ?Sized,
{
    encoder: &'a mut E,
    _marker: PhantomData<M>,
}

#[crate::trait_defaults(crate)]
impl<'a, E, M> Encoder for AsEncoderWithMode<'a, E, M>
where
    E: MapEncoder,
    M: 'static,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Mode = M;
    type WithMode<N>
        = AsEncoderWithMode<'a, E, N>
    where
        N: 'static;
    type EncodeSome = Self;
    type EncodeMap = Self;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        AsEncoderWithMode {
            encoder: self.encoder,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a map")
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.encoder.cx()
    }

    #[inline]
    fn encode_some(self) -> Result<Self::EncodeSome, Self::Error> {
        Ok(self)
    }

    #[inline]
    fn encode_none(self) -> Result<(), Self::Error> {
        Ok(())
    }

    #[inline]
    fn encode_map(self, _: impl MapHint) -> Result<Self::EncodeMap, Self::Error> {
        Ok(self)
    }
}

#[crate::trait_defaults(crate)]
impl<E, M> MapEncoder for AsEncoderWithMode<'_, E, M>
where
    E: MapEncoder,
    M: 'static,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Mode = M;
    type EncodeEntry<'this>
        = EntryWithMode<E::EncodeEntry<'this>, M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.encoder.cx()
    }

    #[inline]
    fn encode_entry(&mut self) -> Result<Self::EncodeEntry<'_>, Self::Error> {
        Ok(EntryWithMode {
            encoder: self.encoder.encode_entry()?,
            _marker: PhantomData,
        })
    }

    #[inline]
    fn finish_map(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Encoder for a map entry where the key and value are encoded in the mode `M`.
pub struct EntryWithMode<E, M> {
    encoder: E,
    _marker: PhantomData<M>,
}

#[crate::trait_defaults(crate)]
impl<E, M> EntryEncoder for EntryWithMode<E, M>
where
    E: EntryEncoder,
    M: 'static,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Mode = M;
    type EncodeKey<'this>
        = <E::EncodeKey<'this> as Encoder>::WithMode<M>
    where
        Self: 'this;
    type EncodeValue<'this>
        = <E::EncodeValue<'this> as Encoder>::WithMode<M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.encoder.cx()
    }

    #[inline]
    fn encode_key(&mut self) -> Result<Self::EncodeKey<'_>, Self::Error> {
        Ok(self.encoder.encode_key()?.with_mode())
    }

    #[inline]
    fn encode_value(&mut self) -> Result<Self::EncodeValue<'_>, Self::Error> {
        Ok(self.encoder.encode_value()?.with_mode())
    }

    #[inline]
    fn finish_entry(self) -> Result<(), Self::Error> {
        self.encoder.finish_entry()
    }
}
