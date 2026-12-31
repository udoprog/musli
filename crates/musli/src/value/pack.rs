//! Decoders for a pack inside of a [`Value`].
//!
//! A pack is stored as bytes in the storage format, but in a value which comes
//! from a textual format it is a sequence of values. Which one it is is only
//! known once it is decoded, so each decoder is one of the two.
//!
//! [`Value`]: super::Value

use core::fmt;

use crate::alloc::Allocator;
use crate::context::nested;
use crate::de::{
    DecodeSliceBuilder, DecodeUnsized, DecodeUnsizedBytes, Decoder, EntriesDecoder, EntryDecoder,
    MapDecoder, SequenceDecoder, SizeHint, Skip, TryFastDecode, UnsizedVisitor, VariantDecoder,
    Visitor,
};
use crate::storage::de::{LimitedStorageDecoder, StorageDecoder};
use crate::{Context, Decode, Options, Reader};

use super::AsValueDecoder;
use super::de::{
    IterValueDecoder, IterValuePairDecoder, IterValuePairsDecoder, IterValueVariantDecoder,
    ValueDecoder,
};

macro_rules! decoders {
    ($($(#[$meta:meta])* $name:ident($storage:ident, $value:ident);)*) => {
        $(
            $(#[$meta])*
            pub enum $name<'de, const OPT: Options, R, C, A, M>
            where
                C: Context,
                A: Allocator,
                M: 'static,
            {
                Storage($storage<OPT, true, R, C, M>),
                Value($value<'de, OPT, C, A, M>),
            }
        )*
    };
}

decoders! {
    /// Decoder for the elements of a pack.
    PackDecoder(StorageDecoder, IterValueDecoder);
    /// Decoder for a single value inside of a pack.
    PackValueDecoder(StorageDecoder, ValueDecoder);
    /// Decoder for a sequence inside of a pack.
    PackSequenceDecoder(LimitedStorageDecoder, IterValueDecoder);
    /// Decoder for a map inside of a pack.
    PackMapDecoder(LimitedStorageDecoder, IterValuePairsDecoder);
    /// Decoder for a map entry inside of a pack.
    PackEntryDecoder(StorageDecoder, IterValuePairDecoder);
    /// Decoder for a variant inside of a pack.
    PackVariantDecoder(StorageDecoder, IterValueVariantDecoder);
}

/// Call the same method on whichever decoder is in use.
macro_rules! either {
    ($this:expr, $de:ident => $expr:expr) => {
        match $this {
            Self::Storage($de) => $expr,
            Self::Value($de) => $expr,
        }
    };
}

/// Like [`either!`], but wraps the decoder which is returned in `$name`.
macro_rules! either_as {
    ($this:expr, $name:ident, $de:ident => $expr:expr) => {
        match $this {
            Self::Storage($de) => $name::Storage($expr),
            Self::Value($de) => $name::Value($expr),
        }
    };
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> Decoder<'de> for PackValueDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type WithMode<N>
        = PackValueDecoder<'de, OPT, R, C, A, N>
    where
        N: 'static;
    type TryClone = PackValueDecoder<'de, OPT, R::TryClone, C, A, M>;
    type DecodeBuffer = AsValueDecoder<'de, OPT, C, A, M>;
    type DecodeSome = PackValueDecoder<'de, OPT, R, C, A, M>;
    type DecodePack = PackDecoder<'de, OPT, R, C, A, M>;
    type DecodeSequence = PackSequenceDecoder<'de, OPT, R, C, A, M>;
    type DecodeMap = PackMapDecoder<'de, OPT, R, C, A, M>;
    type DecodeMapEntries = PackMapDecoder<'de, OPT, R, C, A, M>;
    type DecodeVariant = PackVariantDecoder<'de, OPT, R, C, A, M>;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        either_as!(self, PackValueDecoder, de => de.with_mode())
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => Decoder::cx(de))
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        either!(self, de => de.expecting(f))
    }

    #[inline]
    fn try_clone(&self) -> Option<Self::TryClone> {
        Some(either_as!(self, PackValueDecoder, de => de.try_clone()?))
    }

    #[inline]
    fn try_fast_decode<T>(self) -> Result<TryFastDecode<T, Self>, Self::Error>
    where
        T: Decode<'de, Self::Mode, Self::Allocator>,
    {
        let cx = Decoder::cx(&self);

        // A nested packed type has its bytes copied when it is encoded into the
        // storage format, so it has to be read in the same way.
        let de = match self {
            Self::Storage(de) => de,
            this => return Ok(TryFastDecode::Unsupported(this)),
        };

        Ok(match de.try_fast_decode()? {
            TryFastDecode::Ok(value) => TryFastDecode::Ok(value),
            TryFastDecode::Unsupported(de) => TryFastDecode::Unsupported(Self::Storage(de)),
            _ => return Err(cx.message("Fast decoding failed")),
        })
    }

    #[inline]
    fn is_bitwise(&self) -> bool {
        match self {
            Self::Storage(de) => de.is_bitwise(),
            Self::Value(..) => false,
        }
    }

    #[inline]
    fn decode<T>(self) -> Result<T, Self::Error>
    where
        T: Decode<'de, Self::Mode, Self::Allocator>,
    {
        either!(self, de => de.decode())
    }

    #[inline]
    fn decode_unsized<T, F, O>(self, f: F) -> Result<O, Self::Error>
    where
        T: ?Sized + DecodeUnsized<'de, Self::Mode>,
        F: FnOnce(&T) -> Result<O, Self::Error>,
    {
        either!(self, de => de.decode_unsized(f))
    }

    #[inline]
    fn decode_unsized_bytes<T, F, O>(self, f: F) -> Result<O, Self::Error>
    where
        T: ?Sized + DecodeUnsizedBytes<'de, Self::Mode>,
        F: FnOnce(&T) -> Result<O, Self::Error>,
    {
        either!(self, de => de.decode_unsized_bytes(f))
    }

    #[inline]
    fn skip(self) -> Result<(), Self::Error> {
        either!(self, de => de.skip())
    }

    #[inline]
    fn try_skip(self) -> Result<Skip, Self::Error> {
        either!(self, de => de.try_skip())
    }

    #[inline]
    fn decode_buffer(self) -> Result<Self::DecodeBuffer, Self::Error> {
        let cx = self.cx();

        match self {
            Self::Storage(..) => {
                Err(cx.message("Decode buffering is not supported in a pack of bytes"))
            }
            Self::Value(de) => de.decode_buffer(),
        }
    }

    #[inline]
    fn decode_empty(self) -> Result<(), Self::Error> {
        either!(self, de => de.decode_empty())
    }

    #[inline]
    fn decode_bool(self) -> Result<bool, Self::Error> {
        either!(self, de => de.decode_bool())
    }

    #[inline]
    fn decode_char(self) -> Result<char, Self::Error> {
        either!(self, de => de.decode_char())
    }

    #[inline]
    fn decode_u8(self) -> Result<u8, Self::Error> {
        either!(self, de => de.decode_u8())
    }

    #[inline]
    fn decode_u16(self) -> Result<u16, Self::Error> {
        either!(self, de => de.decode_u16())
    }

    #[inline]
    fn decode_u32(self) -> Result<u32, Self::Error> {
        either!(self, de => de.decode_u32())
    }

    #[inline]
    fn decode_u64(self) -> Result<u64, Self::Error> {
        either!(self, de => de.decode_u64())
    }

    #[inline]
    fn decode_u128(self) -> Result<u128, Self::Error> {
        either!(self, de => de.decode_u128())
    }

    #[inline]
    fn decode_i8(self) -> Result<i8, Self::Error> {
        either!(self, de => de.decode_i8())
    }

    #[inline]
    fn decode_i16(self) -> Result<i16, Self::Error> {
        either!(self, de => de.decode_i16())
    }

    #[inline]
    fn decode_i32(self) -> Result<i32, Self::Error> {
        either!(self, de => de.decode_i32())
    }

    #[inline]
    fn decode_i64(self) -> Result<i64, Self::Error> {
        either!(self, de => de.decode_i64())
    }

    #[inline]
    fn decode_i128(self) -> Result<i128, Self::Error> {
        either!(self, de => de.decode_i128())
    }

    #[inline]
    fn decode_usize(self) -> Result<usize, Self::Error> {
        either!(self, de => de.decode_usize())
    }

    #[inline]
    fn decode_isize(self) -> Result<isize, Self::Error> {
        either!(self, de => de.decode_isize())
    }

    #[inline]
    fn decode_f32(self) -> Result<f32, Self::Error> {
        either!(self, de => de.decode_f32())
    }

    #[inline]
    fn decode_f64(self) -> Result<f64, Self::Error> {
        either!(self, de => de.decode_f64())
    }

    #[inline]
    fn decode_array<const N: usize>(self) -> Result<[u8; N], Self::Error> {
        either!(self, de => de.decode_array())
    }

    #[inline]
    fn decode_bytes<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, [u8], Error = Self::Error, Allocator = Self::Allocator>,
    {
        either!(self, de => de.decode_bytes(visitor))
    }

    #[inline]
    fn decode_string<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, str, Error = Self::Error, Allocator = Self::Allocator>,
    {
        either!(self, de => de.decode_string(visitor))
    }

    #[inline]
    fn decode_option(self) -> Result<Option<Self::DecodeSome>, Self::Error> {
        Ok(match self {
            Self::Storage(de) => de.decode_option()?.map(Self::Storage),
            Self::Value(de) => de.decode_option()?.map(Self::Value),
        })
    }

    #[inline]
    fn decode_pack<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodePack) -> Result<O, Self::Error>,
    {
        let cx = self.cx();

        let mut decoder = match self {
            Self::Storage(de) => PackDecoder::Storage(de.into_pack()),
            // The type of the reader is that of the enclosing pack, so this only
            // supports a pack which is also a sequence.
            Self::Value(de) => PackDecoder::Value(de.sequence_decoder()?),
        };

        nested(cx, || f(&mut decoder))
    }

    #[inline]
    fn decode_slice<V, T>(self) -> Result<V, Self::Error>
    where
        V: DecodeSliceBuilder<T, Self::Allocator>,
        T: Decode<'de, Self::Mode, Self::Allocator>,
    {
        either!(self, de => de.decode_slice())
    }

    #[inline]
    fn decode_sequence<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeSequence) -> Result<O, Self::Error>,
    {
        let cx = self.cx();

        let mut decoder = match self {
            Self::Storage(de) => PackSequenceDecoder::Storage(de.into_limited()?),
            Self::Value(de) => PackSequenceDecoder::Value(de.sequence_decoder()?),
        };

        let output = nested(cx, || f(&mut decoder))?;

        if let PackSequenceDecoder::Storage(de) = decoder {
            de.finish()?;
        }

        Ok(output)
    }

    #[inline]
    fn decode_map<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        let cx = self.cx();

        let mut decoder = match self {
            Self::Storage(de) => PackMapDecoder::Storage(de.into_limited()?),
            Self::Value(de) => PackMapDecoder::Value(de.map_decoder()?),
        };

        let output = nested(cx, || f(&mut decoder))?;

        if let PackMapDecoder::Storage(de) = decoder {
            de.finish()?;
        }

        Ok(output)
    }

    #[inline]
    fn decode_map_begin(self) -> Result<Self::DecodeMap, Self::Error> {
        Ok(match self {
            Self::Storage(de) => PackMapDecoder::Storage(de.into_limited()?),
            Self::Value(de) => PackMapDecoder::Value(de.map_decoder()?),
        })
    }

    #[inline]
    fn decode_map_entries<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMapEntries) -> Result<O, Self::Error>,
    {
        self.decode_map(f)
    }

    #[inline]
    fn decode_map_entries_begin(self) -> Result<Self::DecodeMapEntries, Self::Error> {
        self.decode_map_begin()
    }

    #[inline]
    fn decode_variant<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeVariant) -> Result<O, Self::Error>,
    {
        let cx = self.cx();

        let mut decoder = match self {
            Self::Storage(de) => PackVariantDecoder::Storage(de),
            Self::Value(de) => PackVariantDecoder::Value(de.variant_decoder()?),
        };

        nested(cx, || f(&mut decoder))
    }

    #[inline]
    fn decode_number<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        either!(self, de => de.decode_number(visitor))
    }

    #[inline]
    fn decode_any<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        either!(self, de => de.decode_any(visitor))
    }
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> SequenceDecoder<'de> for PackDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeNext<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => SequenceDecoder::cx(de))
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        either!(self, de => SequenceDecoder::size_hint(de))
    }

    #[inline]
    fn decode_next(&mut self) -> Result<Self::DecodeNext<'_>, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => de.decode_next()?))
    }

    #[inline]
    fn try_decode_next(&mut self) -> Result<Option<Self::DecodeNext<'_>>, Self::Error> {
        Ok(match self {
            Self::Storage(de) => de.try_decode_next()?.map(PackValueDecoder::Storage),
            Self::Value(de) => de.try_decode_next()?.map(PackValueDecoder::Value),
        })
    }
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> SequenceDecoder<'de>
    for PackSequenceDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeNext<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => SequenceDecoder::cx(de))
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        either!(self, de => SequenceDecoder::size_hint(de))
    }

    #[inline]
    fn decode_next(&mut self) -> Result<Self::DecodeNext<'_>, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => de.decode_next()?))
    }

    #[inline]
    fn try_decode_next(&mut self) -> Result<Option<Self::DecodeNext<'_>>, Self::Error> {
        Ok(match self {
            Self::Storage(de) => de.try_decode_next()?.map(PackValueDecoder::Storage),
            Self::Value(de) => de.try_decode_next()?.map(PackValueDecoder::Value),
        })
    }
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> MapDecoder<'de> for PackMapDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeEntry<'this>
        = PackEntryDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;
    type DecodeRemainingEntries<'this>
        = PackMapDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => MapDecoder::cx(de))
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        either!(self, de => MapDecoder::size_hint(de))
    }

    #[inline]
    fn decode_entry(&mut self) -> Result<Option<Self::DecodeEntry<'_>>, Self::Error> {
        Ok(match self {
            Self::Storage(de) => de.decode_entry()?.map(PackEntryDecoder::Storage),
            Self::Value(de) => de.decode_entry()?.map(PackEntryDecoder::Value),
        })
    }

    #[inline]
    fn decode_remaining_entries(
        &mut self,
    ) -> Result<Self::DecodeRemainingEntries<'_>, Self::Error> {
        Ok(either_as!(self, PackMapDecoder, de => de.decode_remaining_entries()?))
    }

    #[inline]
    fn finish_map(self) -> Result<(), Self::Error> {
        if let Self::Storage(de) = self {
            de.finish()?;
        }

        Ok(())
    }
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> EntriesDecoder<'de>
    for PackMapDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeEntryKey<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;
    type DecodeEntryValue<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => EntriesDecoder::cx(de))
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        either!(self, de => EntriesDecoder::size_hint(de))
    }

    #[inline]
    fn decode_entry_key(&mut self) -> Result<Option<Self::DecodeEntryKey<'_>>, Self::Error> {
        Ok(match self {
            Self::Storage(de) => de.decode_entry_key()?.map(PackValueDecoder::Storage),
            Self::Value(de) => de.decode_entry_key()?.map(PackValueDecoder::Value),
        })
    }

    #[inline]
    fn decode_entry_value(&mut self) -> Result<Self::DecodeEntryValue<'_>, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => de.decode_entry_value()?))
    }

    #[inline]
    fn end_entries(self) -> Result<(), Self::Error> {
        either!(self, de => de.end_entries())
    }
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> EntryDecoder<'de>
    for PackEntryDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeKey<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;
    type DecodeValue = PackValueDecoder<'de, OPT, R, C, A, M>;
    type Checkpoint = Option<R::Checkpoint>;

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => EntryDecoder::cx(de))
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        either!(self, de => EntryDecoder::size_hint(de))
    }

    #[inline]
    fn checkpoint(&self) -> Option<Self::Checkpoint> {
        match self {
            Self::Storage(de) => Some(Some(EntryDecoder::checkpoint(de)?)),
            Self::Value(_) => Some(None),
        }
    }

    #[inline]
    fn restore(&mut self, checkpoint: Self::Checkpoint) {
        if let (Self::Storage(de), Some(checkpoint)) = (self, checkpoint) {
            EntryDecoder::restore(de, checkpoint);
        }
    }

    #[inline]
    fn decode_key(&mut self) -> Result<Self::DecodeKey<'_>, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => de.decode_key()?))
    }

    #[inline]
    fn decode_value(self) -> Result<Self::DecodeValue, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => EntryDecoder::decode_value(de)?))
    }
}

#[crate::trait_defaults(crate)]
impl<'de, const OPT: Options, R, C, A, M> VariantDecoder<'de>
    for PackVariantDecoder<'de, OPT, R, C, A, M>
where
    R: Reader<'de>,
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeTag<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;
    type DecodeValue<'this>
        = PackValueDecoder<'de, OPT, R::Mut<'this>, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        either!(self, de => VariantDecoder::cx(de))
    }

    #[inline]
    fn decode_tag(&mut self) -> Result<Self::DecodeTag<'_>, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => de.decode_tag()?))
    }

    #[inline]
    fn decode_value(&mut self) -> Result<Self::DecodeValue<'_>, Self::Error> {
        Ok(either_as!(self, PackValueDecoder, de => VariantDecoder::decode_value(de)?))
    }
}
