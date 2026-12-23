use core::fmt;
use core::marker::PhantomData;

use serde::de;

use crate::Context;
#[cfg(feature = "alloc")]
use crate::alloc::{String, Vec};
use crate::de::{
    Decoder, EntriesDecoder, MapDecoder, SequenceDecoder, SizeHint, UnsizedVisitor, VariantDecoder,
    Visitor,
};
use crate::mode::DefaultMode;

use super::error::{SerdeError, err};

pub(super) struct Deserializer<M, D> {
    decoder: D,
    _marker: PhantomData<M>,
}

impl<M, D> Deserializer<M, D> {
    #[inline]
    pub(super) fn new(decoder: D) -> Self {
        Self {
            decoder,
            _marker: PhantomData,
        }
    }
}

impl<'de, M, D> de::Deserializer<'de> for Deserializer<M, D>
where
    M: DefaultMode,
    D: Decoder<'de>,
{
    type Error = SerdeError<D::Error>;

    #[inline]
    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        Ok(self.decoder.decode_any(AnyVisitor::<M, _>::new(visitor))?)
    }

    #[inline]
    fn deserialize_bool<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_bool()?;
        visitor.visit_bool(value)
    }

    #[inline]
    fn deserialize_i8<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_i8()?;
        visitor.visit_i8(value)
    }

    #[inline]
    fn deserialize_i16<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_i16()?;
        visitor.visit_i16(value)
    }

    #[inline]
    fn deserialize_i32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_i32()?;
        visitor.visit_i32(value)
    }

    #[inline]
    fn deserialize_i64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_i64()?;
        visitor.visit_i64(value)
    }

    #[inline]
    fn deserialize_i128<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_i128()?;
        visitor.visit_i128(value)
    }

    #[inline]
    fn deserialize_u8<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_u8()?;
        visitor.visit_u8(value)
    }

    #[inline]
    fn deserialize_u16<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_u16()?;
        visitor.visit_u16(value)
    }

    #[inline]
    fn deserialize_u32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_u32()?;
        visitor.visit_u32(value)
    }

    #[inline]
    fn deserialize_u64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_u64()?;
        visitor.visit_u64(value)
    }

    #[inline]
    fn deserialize_u128<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_u128()?;
        visitor.visit_u128(value)
    }

    #[inline]
    fn deserialize_f32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_f32()?;
        visitor.visit_f32(value)
    }

    #[inline]
    fn deserialize_f64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let value = self.decoder.decode_f64()?;
        visitor.visit_f64(value)
    }

    #[inline]
    fn deserialize_char<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_char(self.decoder.decode_char()?)
    }

    #[inline]
    fn deserialize_str<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        Ok(self.decoder.decode_string(StringVisitor::new(visitor))?)
    }

    #[inline]
    fn deserialize_string<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    #[inline]
    fn deserialize_bytes<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        Ok(self.decoder.decode_bytes(BytesVisitor::new(visitor))?)
    }

    #[inline]
    fn deserialize_byte_buf<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_bytes(visitor)
    }

    #[inline]
    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let cx = self.decoder.cx();

        match self.decoder.decode_option()? {
            Some(decoder) => {
                // A present optional value counts as one level of nesting.
                cx.enter_nesting()?;
                let result = visitor.visit_some(Deserializer::<M, _>::new(decoder));
                cx.leave_nesting();
                result
            }
            None => visitor.visit_none(),
        }
    }

    #[inline]
    fn deserialize_unit<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.decoder.decode_empty()?;
        visitor.visit_unit()
    }

    #[inline]
    fn deserialize_unit_struct<V>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.decoder.decode_empty()?;
        visitor.visit_unit()
    }

    #[inline]
    fn deserialize_newtype_struct<V>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        visitor.visit_newtype_struct(Deserializer::<M, _>::new(self.decoder))
    }

    #[inline]
    fn deserialize_seq<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self.decoder.decode_sequence(|d| {
            visitor
                .visit_seq(SeqAccess::<M, _>::new(d))
                .map_err(err(d.cx()))
        })?;

        Ok(ok)
    }

    #[inline]
    fn deserialize_tuple<V>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self.decoder.decode_sequence_hint(len, |d| {
            visitor
                .visit_seq(SequenceAccess::<M, _>::new(d))
                .map_err(err(d.cx()))
        })?;

        Ok(ok)
    }

    #[inline]
    fn deserialize_tuple_struct<V>(
        self,
        _: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_tuple(len, visitor)
    }

    #[inline]
    fn deserialize_map<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self.decoder.decode_map_entries(|d| {
            visitor
                .visit_map(MapAccess::<M, _>::new(d))
                .map_err(err(d.cx()))
        })?;

        Ok(ok)
    }

    #[inline]
    fn deserialize_struct<V>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self.decoder.decode_map_entries(|d| {
            visitor
                .visit_map(StructAccess::<M, _>::new(d))
                .map_err(err(d.cx()))
        })?;

        Ok(ok)
    }

    #[inline]
    fn deserialize_enum<V>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self.decoder.decode_variant(|d| {
            visitor
                .visit_enum(EnumAccess::<M, _>::new(d))
                .map_err(err(d.cx()))
        })?;

        Ok(ok)
    }

    #[inline]
    fn deserialize_identifier<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    #[inline]
    fn deserialize_ignored_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        self.decoder.skip()?;
        visitor.visit_unit()
    }

    #[inline]
    fn is_human_readable(&self) -> bool {
        M::IS_TEXT
    }
}

struct SequenceAccess<'a, M, D>
where
    D: ?Sized,
{
    decoder: &'a mut D,
    _marker: PhantomData<M>,
}

impl<'a, M, D> SequenceAccess<'a, M, D>
where
    D: ?Sized,
{
    #[inline]
    fn new(decoder: &'a mut D) -> Self {
        Self {
            decoder,
            _marker: PhantomData,
        }
    }
}

impl<'de, M, D> de::SeqAccess<'de> for SequenceAccess<'_, M, D>
where
    M: DefaultMode,
    D: SequenceDecoder<'de>,
{
    type Error = SerdeError<D::Error>;

    #[inline]
    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        let Some(decoder) = self.decoder.try_decode_next()? else {
            return Ok(None);
        };

        let output = seed.deserialize(Deserializer::<M, _>::new(decoder))?;
        Ok(Some(output))
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        self.decoder.size_hint().into_option()
    }
}
struct StructAccess<'a, M, D>
where
    D: ?Sized,
{
    decoder: &'a mut D,
    _marker: PhantomData<M>,
}

impl<'a, M, D> StructAccess<'a, M, D>
where
    D: ?Sized,
{
    #[inline]
    fn new(decoder: &'a mut D) -> Self {
        Self {
            decoder,
            _marker: PhantomData,
        }
    }
}

impl<'de, M, D> de::MapAccess<'de> for StructAccess<'_, M, D>
where
    M: DefaultMode,
    D: ?Sized + EntriesDecoder<'de>,
{
    type Error = SerdeError<D::Error>;

    #[inline]
    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: de::DeserializeSeed<'de>,
    {
        let Some(decoder) = self.decoder.decode_entry_key()? else {
            return Ok(None);
        };

        let output = seed.deserialize(Deserializer::<M, _>::new(decoder))?;
        Ok(Some(output))
    }

    #[inline]
    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let decoder = self.decoder.decode_entry_value()?;
        let output = seed.deserialize(Deserializer::<M, _>::new(decoder))?;
        Ok(output)
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        self.decoder.size_hint().into_option()
    }
}

struct BytesVisitor<V> {
    visitor: V,
}

impl<V> BytesVisitor<V> {
    #[inline]
    fn new(visitor: V) -> Self {
        Self { visitor }
    }
}

#[crate::trait_defaults(crate)]
impl<'de, C, V> UnsizedVisitor<'de, C, [u8]> for BytesVisitor<V>
where
    C: Context,
    V: de::Visitor<'de>,
{
    type Ok = V::Value;

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.visitor.expecting(f)
    }

    #[inline]
    #[cfg(feature = "alloc")]
    fn visit_owned(self, cx: C, value: Vec<u8, C::Allocator>) -> Result<Self::Ok, Self::Error> {
        match value.into_std() {
            Ok(value) => de::Visitor::visit_byte_buf(self.visitor, value).map_err(err(cx)),
            Err(value) => de::Visitor::visit_bytes(self.visitor, &value).map_err(err(cx)),
        }
    }

    #[inline]
    fn visit_borrowed(self, cx: C, value: &'de [u8]) -> Result<Self::Ok, Self::Error> {
        de::Visitor::visit_borrowed_bytes(self.visitor, value).map_err(err(cx))
    }

    #[inline]
    fn visit_ref(self, cx: C, value: &[u8]) -> Result<Self::Ok, Self::Error> {
        de::Visitor::visit_bytes(self.visitor, value).map_err(err(cx))
    }
}

struct SeqAccess<'a, M, D>
where
    D: ?Sized,
{
    decoder: &'a mut D,
    _marker: PhantomData<M>,
}

impl<'a, M, D> SeqAccess<'a, M, D>
where
    D: ?Sized,
{
    #[inline]
    fn new(decoder: &'a mut D) -> Self {
        Self {
            decoder,
            _marker: PhantomData,
        }
    }
}

impl<'de, M, D> de::SeqAccess<'de> for SeqAccess<'_, M, D>
where
    M: DefaultMode,
    D: ?Sized + SequenceDecoder<'de>,
{
    type Error = SerdeError<D::Error>;

    #[inline]
    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        let Some(decoder) = self.decoder.try_decode_next()? else {
            return Ok(None);
        };

        let output = seed.deserialize(Deserializer::<M, _>::new(decoder))?;
        Ok(Some(output))
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        self.decoder.size_hint().into_option()
    }
}

struct MapAccess<'a, M, D>
where
    D: ?Sized,
{
    decoder: &'a mut D,
    _marker: PhantomData<M>,
}

impl<'a, M, D> MapAccess<'a, M, D>
where
    D: ?Sized,
{
    #[inline]
    fn new(decoder: &'a mut D) -> Self {
        Self {
            decoder,
            _marker: PhantomData,
        }
    }
}

impl<'de, M, D> de::MapAccess<'de> for MapAccess<'_, M, D>
where
    M: DefaultMode,
    D: ?Sized + EntriesDecoder<'de>,
{
    type Error = SerdeError<D::Error>;

    #[inline]
    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: de::DeserializeSeed<'de>,
    {
        let Some(decoder) = self.decoder.decode_entry_key()? else {
            return Ok(None);
        };

        let output = seed.deserialize(Deserializer::<M, _>::new(decoder))?;
        Ok(Some(output))
    }

    #[inline]
    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let decoder = self.decoder.decode_entry_value()?;
        let output = seed.deserialize(Deserializer::<M, _>::new(decoder))?;
        Ok(output)
    }
}

struct StringVisitor<V> {
    visitor: V,
}

impl<V> StringVisitor<V> {
    #[inline]
    fn new(visitor: V) -> Self {
        Self { visitor }
    }
}

#[crate::trait_defaults(crate)]
impl<'de, C, V> UnsizedVisitor<'de, C, str> for StringVisitor<V>
where
    C: Context,
    V: de::Visitor<'de>,
{
    type Ok = V::Value;

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.visitor.expecting(f)
    }

    #[inline]
    #[cfg(feature = "alloc")]
    fn visit_owned(self, cx: C, value: String<C::Allocator>) -> Result<Self::Ok, Self::Error> {
        match value.into_std() {
            Ok(value) => de::Visitor::visit_string(self.visitor, value).map_err(err(cx)),
            Err(value) => de::Visitor::visit_str(self.visitor, &value).map_err(err(cx)),
        }
    }

    #[inline]
    fn visit_borrowed(self, cx: C, value: &'de str) -> Result<Self::Ok, Self::Error> {
        de::Visitor::visit_borrowed_str(self.visitor, value).map_err(err(cx))
    }

    #[inline]
    fn visit_ref(self, cx: C, value: &str) -> Result<Self::Ok, Self::Error> {
        de::Visitor::visit_str(self.visitor, value).map_err(err(cx))
    }
}

struct EnumAccess<'a, M, D>
where
    D: ?Sized,
{
    decoder: &'a mut D,
    _marker: PhantomData<M>,
}

impl<'a, M, D> EnumAccess<'a, M, D>
where
    D: ?Sized,
{
    #[inline]
    fn new(decoder: &'a mut D) -> Self {
        Self {
            decoder,
            _marker: PhantomData,
        }
    }
}

impl<'de, M, D> de::VariantAccess<'de> for EnumAccess<'_, M, D>
where
    M: DefaultMode,
    D: ?Sized + VariantDecoder<'de>,
{
    type Error = SerdeError<D::Error>;

    #[inline]
    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(self.decoder.decode_value()?.decode_empty()?)
    }

    #[inline]
    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        seed.deserialize(Deserializer::<M, _>::new(self.decoder.decode_value()?))
    }

    #[inline]
    fn tuple_variant<V>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self
            .decoder
            .decode_value()?
            .decode_sequence_hint(len, |d| {
                visitor
                    .visit_seq(SequenceAccess::<M, _>::new(d))
                    .map_err(err(d.cx()))
            })?;

        Ok(ok)
    }

    #[inline]
    fn struct_variant<V>(
        self,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: de::Visitor<'de>,
    {
        let ok = self.decoder.decode_value()?.decode_map_entries(|d| {
            visitor
                .visit_map(StructAccess::<M, _>::new(d))
                .map_err(err(d.cx()))
        })?;

        Ok(ok)
    }
}

impl<'de, M, D> de::EnumAccess<'de> for EnumAccess<'_, M, D>
where
    M: DefaultMode,
    D: VariantDecoder<'de>,
{
    type Error = SerdeError<D::Error>;
    type Variant = Self;

    #[inline]
    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        let tag = self.decoder.decode_tag()?;
        let value = seed.deserialize(Deserializer::<M, _>::new(tag))?;
        Ok((value, self))
    }
}

struct AnyVisitor<M, V> {
    visitor: V,
    _marker: PhantomData<M>,
}

impl<M, V> AnyVisitor<M, V> {
    #[inline]
    fn new(visitor: V) -> Self {
        Self {
            visitor,
            _marker: PhantomData,
        }
    }
}

#[crate::trait_defaults(crate)]
impl<'de, C, M, V> Visitor<'de, C> for AnyVisitor<M, V>
where
    M: DefaultMode,
    C: Context,
    V: de::Visitor<'de>,
{
    type Ok = V::Value;
    type String = StringVisitor<V>;
    type Bytes = BytesVisitor<V>;

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.visitor.expecting(f)
    }

    #[inline]
    fn visit_empty(self, cx: C) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_unit().map_err(err(cx))
    }

    #[inline]
    fn visit_bool(self, cx: C, v: bool) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_bool(v).map_err(err(cx))
    }

    #[inline]
    fn visit_char(self, cx: C, v: char) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_char(v).map_err(err(cx))
    }

    #[inline]
    fn visit_u8(self, cx: C, v: u8) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_u8(v).map_err(err(cx))
    }

    #[inline]
    fn visit_u16(self, cx: C, v: u16) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_u16(v).map_err(err(cx))
    }

    #[inline]
    fn visit_u32(self, cx: C, v: u32) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_u32(v).map_err(err(cx))
    }

    #[inline]
    fn visit_u64(self, cx: C, v: u64) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_u64(v).map_err(err(cx))
    }

    #[inline]
    fn visit_u128(self, cx: C, v: u128) -> Result<Self::Ok, Self::Error> {
        // Serde's 128-bit support is very broken, so just try to avoid it if we can.
        // See: https://github.com/serde-rs/serde/issues/2576
        if let Ok(v) = u64::try_from(v) {
            return self.visitor.visit_u64(v).map_err(err(cx));
        }

        self.visitor.visit_u128(v).map_err(err(cx))
    }

    #[inline]
    fn visit_i8(self, cx: C, v: i8) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_i8(v).map_err(err(cx))
    }

    #[inline]
    fn visit_i16(self, cx: C, v: i16) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_i16(v).map_err(err(cx))
    }

    #[inline]
    fn visit_i32(self, cx: C, v: i32) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_i32(v).map_err(err(cx))
    }

    #[inline]
    fn visit_i64(self, cx: C, v: i64) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_i64(v).map_err(err(cx))
    }

    #[inline]
    fn visit_i128(self, cx: C, v: i128) -> Result<Self::Ok, Self::Error> {
        // Serde's 128-bit support is very broken, so just try to avoid it if we can.
        // See: https://github.com/serde-rs/serde/issues/2576
        if let Ok(v) = i64::try_from(v) {
            return self.visitor.visit_i64(v).map_err(err(cx));
        }

        self.visitor.visit_i128(v).map_err(err(cx))
    }

    #[inline]
    fn visit_usize(self, cx: C, v: usize) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_u64(v as u64).map_err(err(cx))
    }

    #[inline]
    fn visit_isize(self, cx: C, v: isize) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_i64(v as i64).map_err(err(cx))
    }

    #[inline]
    fn visit_f32(self, cx: C, v: f32) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_f32(v).map_err(err(cx))
    }

    #[inline]
    fn visit_f64(self, cx: C, v: f64) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_f64(v).map_err(err(cx))
    }

    #[inline]
    fn visit_none(self, cx: C) -> Result<Self::Ok, Self::Error> {
        self.visitor.visit_none().map_err(err(cx))
    }

    #[inline]
    fn visit_some<D>(self, decoder: D) -> Result<Self::Ok, Self::Error>
    where
        D: Decoder<'de, Cx = C, Error = Self::Error>,
    {
        let cx = decoder.cx();

        self.visitor
            .visit_some(Deserializer::<M, _>::new(decoder))
            .map_err(err(cx))
    }

    #[inline]
    fn visit_sequence<D>(self, decoder: &mut D) -> Result<Self::Ok, Self::Error>
    where
        D: ?Sized + SequenceDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let cx = decoder.cx();

        self.visitor
            .visit_seq(SeqAccess::<M, _>::new(decoder))
            .map_err(err(cx))
    }

    #[inline]
    fn visit_map<D>(self, decoder: &mut D) -> Result<Self::Ok, Self::Error>
    where
        D: ?Sized + MapDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let mut decoder = decoder.decode_remaining_entries()?;
        let value = self
            .visitor
            .visit_map(MapAccess::<M, _>::new(&mut decoder))
            .map_err(err(decoder.cx()))?;
        decoder.end_entries()?;
        Ok(value)
    }

    #[inline]
    fn visit_string(self, _: C, _: SizeHint) -> Result<Self::String, Self::Error> {
        Ok(StringVisitor::new(self.visitor))
    }

    #[inline]
    fn visit_bytes(self, _: C, _: SizeHint) -> Result<Self::Bytes, Self::Error> {
        Ok(BytesVisitor::new(self.visitor))
    }
}
