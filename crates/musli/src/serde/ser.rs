use core::fmt;
use core::marker::PhantomData;

use crate::Encoder;
use crate::en::{EntriesEncoder, EntryEncoder, MapEncoder, SequenceEncoder, VariantEncoder};
use crate::mode::DefaultMode;

use super::error::{SerdeError, err};

use serde::ser::{self, Serialize};

pub(super) struct Serializer<M, E> {
    encoder: E,
    _marker: PhantomData<M>,
}

impl<M, E> Serializer<M, E> {
    #[inline]
    pub(super) fn new(encoder: E) -> Self {
        Self {
            encoder,
            _marker: PhantomData,
        }
    }
}

impl<M, E> ser::Serializer for Serializer<M, E>
where
    M: DefaultMode,
    E: Encoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    type SerializeSeq = SerializeSeq<M, E::EncodeSequence>;
    type SerializeTuple = SerializeSeq<M, E::EncodeSequence>;
    type SerializeTupleStruct = SerializeSeq<M, E::EncodeSequence>;
    type SerializeTupleVariant = SerializeSeq<M, E::EncodeSequenceVariant>;
    type SerializeMap = SerializeMap<M, E::EncodeMapEntries>;
    type SerializeStruct = SerializeStruct<M, E::EncodeMap>;
    type SerializeStructVariant = SerializeStructVariant<M, E::EncodeMapVariant>;

    #[inline]
    fn serialize_bool(self, v: bool) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_bool(v)?)
    }

    #[inline]
    fn serialize_i8(self, v: i8) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_i8(v)?)
    }

    #[inline]
    fn serialize_i16(self, v: i16) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_i16(v)?)
    }

    #[inline]
    fn serialize_i32(self, v: i32) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_i32(v)?)
    }

    #[inline]
    fn serialize_i64(self, v: i64) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_i64(v)?)
    }

    #[inline]
    fn serialize_i128(self, v: i128) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_i128(v)?)
    }

    #[inline]
    fn serialize_u8(self, v: u8) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_u8(v)?)
    }

    #[inline]
    fn serialize_u16(self, v: u16) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_u16(v)?)
    }

    #[inline]
    fn serialize_u32(self, v: u32) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_u32(v)?)
    }

    #[inline]
    fn serialize_u64(self, v: u64) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_u64(v)?)
    }

    #[inline]
    fn serialize_u128(self, v: u128) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_u128(v)?)
    }

    #[inline]
    fn serialize_f32(self, v: f32) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_f32(v)?)
    }

    #[inline]
    fn serialize_f64(self, v: f64) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_f64(v)?)
    }

    #[inline]
    fn serialize_char(self, v: char) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_char(v)?)
    }

    #[inline]
    fn serialize_str(self, v: &str) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_string(v)?)
    }

    #[inline]
    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_bytes(v)?)
    }

    #[inline]
    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_none()?)
    }

    #[inline]
    fn serialize_some<T>(self, value: &T) -> Result<Self::Ok, Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        let encoder = self.encoder.encode_some()?;
        value.serialize(Serializer::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_empty()?)
    }

    #[inline]
    fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.encode_empty()?)
    }

    #[inline]
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant_name: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        encode_variant::<M, _, _, _, _>(self.encoder, variant_name, |encoder| {
            encoder.encode_empty()
        })
    }

    #[inline]
    fn serialize_newtype_struct<T>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        value.serialize(Serializer::<M, _>::new(self.encoder))
    }

    #[inline]
    fn serialize_newtype_variant<T>(
        self,
        _: &'static str,
        _: u32,
        variant_name: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        encode_variant::<M, _, _, _, _>(self.encoder, variant_name, move |encoder| {
            let err = err(encoder.cx());
            value
                .serialize(Serializer::<M, _>::new(encoder))
                .map_err(err)
        })
    }

    #[inline]
    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        let encoder = self.encoder.encode_sequence(len)?;
        Ok(SerializeSeq::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        let encoder = self.encoder.encode_sequence(len)?;
        Ok(SerializeSeq::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        let encoder = self.encoder.encode_sequence(len)?;
        Ok(SerializeSeq::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant_name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        let encoder = self.encoder.encode_sequence_variant(variant_name, len)?;
        Ok(SerializeSeq::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        let encoder = self.encoder.encode_map_entries(len)?;
        Ok(SerializeMap::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_struct(
        self,
        _: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        let encoder = self.encoder.encode_map(len)?;
        Ok(SerializeStruct::<M, _>::new(encoder))
    }

    #[inline]
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant_name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        let encoder = self.encoder.encode_map_variant(variant_name, len)?;
        Ok(SerializeStructVariant::<M, _>::new(encoder))
    }

    #[inline]
    fn collect_str<T>(self, value: &T) -> Result<Self::Ok, Self::Error>
    where
        T: ?Sized + fmt::Display,
    {
        Ok(self.encoder.collect_string(value)?)
    }

    #[inline]
    fn is_human_readable(&self) -> bool {
        M::IS_TEXT
    }
}

#[inline]
fn encode_variant<M, E, T, F, O>(
    encoder: E,
    variant_tag: &T,
    f: F,
) -> Result<O, SerdeError<E::Error>>
where
    M: DefaultMode,
    E: Encoder,
    T: ?Sized + Serialize,
    F: FnOnce(<E::EncodeVariant as VariantEncoder>::EncodeData<'_>) -> Result<O, E::Error>,
{
    let mut variant = encoder.encode_variant()?;
    variant_tag.serialize(Serializer::<M, _>::new(variant.encode_tag()?))?;
    let output = f(variant.encode_data()?)?;
    variant.finish_variant()?;
    Ok(output)
}

pub(super) struct SerializeSeq<M, E> {
    encoder: E,
    _marker: PhantomData<M>,
}

impl<M, E> SerializeSeq<M, E> {
    #[inline]
    fn new(encoder: E) -> Self {
        Self {
            encoder,
            _marker: PhantomData,
        }
    }
}

impl<M, E> ser::SerializeSeq for SerializeSeq<M, E>
where
    M: DefaultMode,
    E: SequenceEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_element<T>(&mut self, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        let encoder = self.encoder.encode_next()?;
        value.serialize(Serializer::<M, _>::new(encoder))?;
        Ok(())
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.finish_sequence()?)
    }
}

impl<M, E> ser::SerializeTupleStruct for SerializeSeq<M, E>
where
    M: DefaultMode,
    E: SequenceEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_field<T>(&mut self, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        ser::SerializeSeq::serialize_element(self, value)
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        ser::SerializeSeq::end(self)
    }
}

impl<M, E> ser::SerializeTuple for SerializeSeq<M, E>
where
    M: DefaultMode,
    E: SequenceEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_element<T>(&mut self, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        ser::SerializeSeq::serialize_element(self, value)
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        ser::SerializeSeq::end(self)
    }
}

impl<M, E> ser::SerializeTupleVariant for SerializeSeq<M, E>
where
    M: DefaultMode,
    E: SequenceEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_field<T>(&mut self, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        ser::SerializeSeq::serialize_element(self, value)
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        ser::SerializeSeq::end(self)
    }
}

pub(super) struct SerializeMap<M, E> {
    encoder: E,
    _marker: PhantomData<M>,
}

impl<M, E> SerializeMap<M, E> {
    #[inline]
    fn new(encoder: E) -> Self {
        Self {
            encoder,
            _marker: PhantomData,
        }
    }
}

impl<M, E> ser::SerializeMap for SerializeMap<M, E>
where
    M: DefaultMode,
    E: EntriesEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_key<T>(&mut self, key: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        let encoder = self.encoder.encode_entry_key()?;
        key.serialize(Serializer::<M, _>::new(encoder))?;
        Ok(())
    }

    #[inline]
    fn serialize_value<T>(&mut self, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        let encoder = self.encoder.encode_entry_value()?;
        value.serialize(Serializer::<M, _>::new(encoder))?;
        Ok(())
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.finish_entries()?)
    }
}

pub(super) struct SerializeStruct<M, E> {
    encoder: E,
    _marker: PhantomData<M>,
}

impl<M, E> SerializeStruct<M, E> {
    #[inline]
    fn new(encoder: E) -> Self {
        Self {
            encoder,
            _marker: PhantomData,
        }
    }
}

impl<M, E> ser::SerializeStruct for SerializeStruct<M, E>
where
    M: DefaultMode,
    E: MapEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        let mut field = self.encoder.encode_entry()?;
        field.encode_key()?.encode(key)?;
        value.serialize(Serializer::<M, _>::new(field.encode_value()?))?;
        field.finish_entry()?;
        Ok(())
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.finish_map()?)
    }
}

pub(super) struct SerializeStructVariant<M, E> {
    encoder: E,
    _marker: PhantomData<M>,
}

impl<M, E> SerializeStructVariant<M, E> {
    #[inline]
    fn new(encoder: E) -> Self {
        Self {
            encoder,
            _marker: PhantomData,
        }
    }
}

impl<M, E> ser::SerializeStructVariant for SerializeStructVariant<M, E>
where
    M: DefaultMode,
    E: MapEncoder,
{
    type Ok = ();
    type Error = SerdeError<E::Error>;

    #[inline]
    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Self::Error>
    where
        T: ?Sized + ser::Serialize,
    {
        self.encoder.encode_entry_fn(|field| {
            let err = err(field.cx());
            field.encode_key()?.encode(key)?;
            value
                .serialize(Serializer::<M, _>::new(field.encode_value()?))
                .map_err(err)?;
            Ok(())
        })?;

        Ok(())
    }

    #[inline]
    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(self.encoder.finish_map()?)
    }
}
