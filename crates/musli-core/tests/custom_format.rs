//! A small format which is implemented using only the public API of
//! `musli-core`.
//!
//! Numbers are little-endian, `usize` and `isize` are 64-bit, and lengths are
//! `u32`. Strings, sequences and maps are prefixed by their length, options by a
//! byte, and variants by their tag.

#![cfg(feature = "std")]

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::net::Ipv4Addr;

use musli_core::alloc::{self, Disabled, Global};
use musli_core::de::{
    DecodeOwned, EntriesDecoder, EntryDecoder, MapDecoder, SequenceDecoder, SizeHint,
    UnsizedVisitor, VariantDecoder,
};
use musli_core::en::{EntryEncoder, MapEncoder, SequenceEncoder, VariantEncoder};
use musli_core::hint::{MapHint, SequenceHint};
use musli_core::mode::{Binary, Text};
use musli_core::{Allocator, Context, Decode, Decoder, Encode, Encoder};

const MAX_DEPTH: usize = 16;

#[derive(Debug, PartialEq)]
struct Error(String);

struct FormatContext<A> {
    alloc: A,
    depth: Cell<usize>,
}

impl<A> FormatContext<A> {
    fn new_in(alloc: A) -> Self {
        Self {
            alloc,
            depth: Cell::new(0),
        }
    }
}

impl<A> Context for &FormatContext<A>
where
    A: Allocator,
{
    type Error = Error;
    type Mark = ();
    type Allocator = A;

    fn clear(self) {
        self.depth.set(0);
    }

    fn advance(self, _: usize) {}

    fn mark(self) -> Self::Mark {}

    fn restore(self, _: &Self::Mark) {}

    fn alloc(self) -> Self::Allocator {
        self.alloc
    }

    fn custom<E>(self, error: E) -> Self::Error
    where
        E: 'static + Send + Sync + std::error::Error,
    {
        Error(error.to_string())
    }

    fn message<M>(self, message: M) -> Self::Error
    where
        M: fmt::Display,
    {
        Error(message.to_string())
    }

    fn enter_nesting(self) -> Result<(), Self::Error> {
        if self.depth.get() == MAX_DEPTH {
            return Err(self.message("Nested too deeply"));
        }

        self.depth.set(self.depth.get() + 1);
        Ok(())
    }

    fn leave_nesting(self) {
        self.depth.set(self.depth.get() - 1);
    }
}

fn to_vec<M, T>(value: &T) -> Result<Vec<u8>, Error>
where
    M: 'static,
    T: ?Sized + Encode<M>,
{
    let cx = FormatContext::new_in(Global::new());
    let mut out = Vec::new();
    FormatEncoder::<_, M>::new(&cx, &mut out).encode(value)?;
    Ok(out)
}

fn from_slice<'de, M, T>(input: &'de [u8]) -> Result<T, Error>
where
    M: 'static,
    T: Decode<'de, M, Global>,
{
    from_slice_in::<M, T, _>(input, Global::new())
}

fn from_slice_in<'de, M, T, A>(mut input: &'de [u8], alloc: A) -> Result<T, Error>
where
    M: 'static,
    T: Decode<'de, M, A>,
    A: Allocator,
{
    let cx = FormatContext::new_in(alloc);
    let value = FormatDecoder::<_, M>::new(&cx, &mut input).decode()?;

    if !input.is_empty() {
        return Err((&cx).message(format_args!("{} trailing bytes", input.len())));
    }

    Ok(value)
}

struct FormatEncoder<'a, C, M> {
    cx: C,
    out: &'a mut Vec<u8>,
    _marker: PhantomData<M>,
}

impl<'a, C, M> FormatEncoder<'a, C, M>
where
    C: Context,
{
    fn new(cx: C, out: &'a mut Vec<u8>) -> Self {
        Self {
            cx,
            out,
            _marker: PhantomData,
        }
    }

    fn reborrow(&mut self) -> FormatEncoder<'_, C, M> {
        FormatEncoder::new(self.cx, self.out)
    }

    fn write(self, bytes: &[u8]) -> Result<(), C::Error> {
        self.out.extend_from_slice(bytes);
        self.cx.advance(bytes.len());
        Ok(())
    }

    fn write_len(&mut self, len: usize) -> Result<(), C::Error> {
        let len = u32::try_from(len).map_err(self.cx.map())?;
        self.reborrow().write(&len.to_le_bytes())
    }
}

#[musli_core::trait_defaults]
impl<'a, C, M> Encoder for FormatEncoder<'a, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Mode = M;
    type WithMode<N>
        = FormatEncoder<'a, C, N>
    where
        N: 'static;
    type EncodeSome = Self;
    type EncodePack = Self;
    type EncodeSequence = Self;
    type EncodeMap = Self;
    type EncodeVariant = Self;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a value supported by the custom format")
    }

    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        FormatEncoder::new(self.cx, self.out)
    }

    fn encode_u8(self, value: u8) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_u16(self, value: u16) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_u32(self, value: u32) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_u64(self, value: u64) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_u128(self, value: u128) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_i8(self, value: i8) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_i16(self, value: i16) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_i32(self, value: i32) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_i64(self, value: i64) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_i128(self, value: i128) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_f32(self, value: f32) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_f64(self, value: f64) -> Result<(), Self::Error> {
        self.write(&value.to_le_bytes())
    }

    fn encode_usize(self, value: usize) -> Result<(), Self::Error> {
        let value = u64::try_from(value).map_err(self.cx.map())?;
        self.encode_u64(value)
    }

    fn encode_isize(self, value: isize) -> Result<(), Self::Error> {
        let value = i64::try_from(value).map_err(self.cx.map())?;
        self.encode_i64(value)
    }

    fn encode_empty(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn encode_bool(self, value: bool) -> Result<(), Self::Error> {
        self.encode_u8(u8::from(value))
    }

    fn encode_char(self, value: char) -> Result<(), Self::Error> {
        self.encode_u32(u32::from(value))
    }

    fn encode_array<const N: usize>(self, array: &[u8; N]) -> Result<(), Self::Error> {
        self.write(array)
    }

    fn encode_bytes(mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.write_len(bytes.len())?;
        self.write(bytes)
    }

    fn encode_string(self, string: &str) -> Result<(), Self::Error> {
        self.encode_bytes(string.as_bytes())
    }

    fn encode_some(mut self) -> Result<Self::EncodeSome, Self::Error> {
        self.reborrow().write(&[1])?;
        Ok(self)
    }

    fn encode_none(self) -> Result<(), Self::Error> {
        self.write(&[0])
    }

    fn encode_pack(self) -> Result<Self::EncodePack, Self::Error> {
        Ok(self)
    }

    fn encode_sequence(
        mut self,
        hint: impl SequenceHint,
    ) -> Result<Self::EncodeSequence, Self::Error> {
        self.write_len(hint.require(self.cx)?)?;
        Ok(self)
    }

    fn encode_map(mut self, hint: impl MapHint) -> Result<Self::EncodeMap, Self::Error> {
        self.write_len(hint.require(self.cx)?)?;
        Ok(self)
    }

    fn encode_variant(self) -> Result<Self::EncodeVariant, Self::Error> {
        Ok(self)
    }
}

#[musli_core::trait_defaults]
impl<C, M> SequenceEncoder for FormatEncoder<'_, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Mode = M;
    type EncodeNext<'this>
        = FormatEncoder<'this, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn encode_next(&mut self) -> Result<Self::EncodeNext<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn finish_sequence(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[musli_core::trait_defaults]
impl<C, M> MapEncoder for FormatEncoder<'_, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Mode = M;
    type EncodeEntry<'this>
        = FormatEncoder<'this, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn encode_entry(&mut self) -> Result<Self::EncodeEntry<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn finish_map(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[musli_core::trait_defaults]
impl<C, M> EntryEncoder for FormatEncoder<'_, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Mode = M;
    type EncodeKey<'this>
        = FormatEncoder<'this, C, M>
    where
        Self: 'this;
    type EncodeValue<'this>
        = FormatEncoder<'this, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn encode_key(&mut self) -> Result<Self::EncodeKey<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn encode_value(&mut self) -> Result<Self::EncodeValue<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn finish_entry(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[musli_core::trait_defaults]
impl<C, M> VariantEncoder for FormatEncoder<'_, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Mode = M;
    type EncodeTag<'this>
        = FormatEncoder<'this, C, M>
    where
        Self: 'this;
    type EncodeData<'this>
        = FormatEncoder<'this, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn encode_tag(&mut self) -> Result<Self::EncodeTag<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn encode_data(&mut self) -> Result<Self::EncodeData<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn finish_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

struct FormatDecoder<'a, 'de, C, M> {
    cx: C,
    input: &'a mut &'de [u8],
    _marker: PhantomData<M>,
}

impl<'a, 'de, C, M> FormatDecoder<'a, 'de, C, M>
where
    C: Context,
{
    fn new(cx: C, input: &'a mut &'de [u8]) -> Self {
        Self {
            cx,
            input,
            _marker: PhantomData,
        }
    }

    fn reborrow(&mut self) -> FormatDecoder<'_, 'de, C, M> {
        FormatDecoder::new(self.cx, self.input)
    }

    fn read(&mut self, n: usize) -> Result<&'de [u8], C::Error> {
        let Some((head, tail)) = self.input.split_at_checked(n) else {
            return Err(self.cx.message(format_args!(
                "Expected {n} bytes, but {} remain",
                self.input.len()
            )));
        };

        *self.input = tail;
        self.cx.advance(n);
        Ok(head)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], C::Error> {
        self.read(N)?.try_into().map_err(self.cx.map())
    }

    fn read_len(&mut self) -> Result<usize, C::Error> {
        let len = u32::from_le_bytes(self.read_array()?);
        usize::try_from(len).map_err(self.cx.map())
    }

    fn counted<O>(
        mut self,
        f: impl FnOnce(&mut CountedDecoder<'a, 'de, C, M>) -> Result<O, C::Error>,
    ) -> Result<O, C::Error> {
        let cx = self.cx;
        let remaining = self.read_len()?;

        let mut decoder = CountedDecoder {
            remaining,
            decoder: self,
        };

        let output = nested(cx, || f(&mut decoder))?;

        if decoder.remaining != 0 {
            return Err(cx.message(format_args!("{} elements remain", decoder.remaining)));
        }

        Ok(output)
    }
}

fn nested<C, O>(cx: C, f: impl FnOnce() -> Result<O, C::Error>) -> Result<O, C::Error>
where
    C: Context,
{
    cx.enter_nesting()?;
    let result = f();
    cx.leave_nesting();
    result
}

#[musli_core::trait_defaults]
impl<'a, 'de, C, M> Decoder<'de> for FormatDecoder<'a, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Mode = M;
    type WithMode<N>
        = FormatDecoder<'a, 'de, C, N>
    where
        N: 'static;
    type DecodeSome = Self;
    type DecodePack = Self;
    type DecodeSequence = CountedDecoder<'a, 'de, C, M>;
    type DecodeMap = CountedDecoder<'a, 'de, C, M>;
    type DecodeVariant = Self;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a value supported by the custom format")
    }

    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        FormatDecoder::new(self.cx, self.input)
    }

    fn decode_u8(mut self) -> Result<u8, Self::Error> {
        Ok(u8::from_le_bytes(self.read_array()?))
    }

    fn decode_u16(mut self) -> Result<u16, Self::Error> {
        Ok(u16::from_le_bytes(self.read_array()?))
    }

    fn decode_u32(mut self) -> Result<u32, Self::Error> {
        Ok(u32::from_le_bytes(self.read_array()?))
    }

    fn decode_u64(mut self) -> Result<u64, Self::Error> {
        Ok(u64::from_le_bytes(self.read_array()?))
    }

    fn decode_u128(mut self) -> Result<u128, Self::Error> {
        Ok(u128::from_le_bytes(self.read_array()?))
    }

    fn decode_i8(mut self) -> Result<i8, Self::Error> {
        Ok(i8::from_le_bytes(self.read_array()?))
    }

    fn decode_i16(mut self) -> Result<i16, Self::Error> {
        Ok(i16::from_le_bytes(self.read_array()?))
    }

    fn decode_i32(mut self) -> Result<i32, Self::Error> {
        Ok(i32::from_le_bytes(self.read_array()?))
    }

    fn decode_i64(mut self) -> Result<i64, Self::Error> {
        Ok(i64::from_le_bytes(self.read_array()?))
    }

    fn decode_i128(mut self) -> Result<i128, Self::Error> {
        Ok(i128::from_le_bytes(self.read_array()?))
    }

    fn decode_f32(mut self) -> Result<f32, Self::Error> {
        Ok(f32::from_le_bytes(self.read_array()?))
    }

    fn decode_f64(mut self) -> Result<f64, Self::Error> {
        Ok(f64::from_le_bytes(self.read_array()?))
    }

    fn decode_usize(self) -> Result<usize, Self::Error> {
        let cx = self.cx;
        usize::try_from(self.decode_u64()?).map_err(cx.map())
    }

    fn decode_isize(self) -> Result<isize, Self::Error> {
        let cx = self.cx;
        isize::try_from(self.decode_i64()?).map_err(cx.map())
    }

    fn decode_empty(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn decode_bool(self) -> Result<bool, Self::Error> {
        let cx = self.cx;

        match self.decode_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            b => Err(cx.message(format_args!("Bad boolean {b}"))),
        }
    }

    fn decode_char(self) -> Result<char, Self::Error> {
        let cx = self.cx;
        char::try_from(self.decode_u32()?).map_err(cx.map())
    }

    fn decode_array<const N: usize>(mut self) -> Result<[u8; N], Self::Error> {
        self.read_array()
    }

    fn decode_bytes<V>(mut self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, [u8], Error = Self::Error, Allocator = Self::Allocator>,
    {
        let len = self.read_len()?;
        visitor.visit_borrowed(self.cx, self.read(len)?)
    }

    fn decode_string<V>(mut self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, str, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let len = self.read_len()?;
        let string = std::str::from_utf8(self.read(len)?).map_err(self.cx.map())?;
        visitor.visit_borrowed(self.cx, string)
    }

    fn decode_option(mut self) -> Result<Option<Self::DecodeSome>, Self::Error> {
        match self.reborrow().decode_u8()? {
            0 => Ok(None),
            1 => Ok(Some(self)),
            b => Err(self.cx.message(format_args!("Bad option {b}"))),
        }
    }

    fn decode_pack<F, O>(mut self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodePack) -> Result<O, Self::Error>,
    {
        nested(self.cx, || f(&mut self))
    }

    fn decode_sequence<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeSequence) -> Result<O, Self::Error>,
    {
        self.counted(f)
    }

    fn decode_map<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        self.counted(f)
    }

    fn decode_variant<F, O>(mut self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeVariant) -> Result<O, Self::Error>,
    {
        nested(self.cx, || f(&mut self))
    }
}

/// Packs have no length, so this only ends when the caller stops decoding.
#[musli_core::trait_defaults]
impl<'de, C, M> SequenceDecoder<'de> for FormatDecoder<'_, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeNext<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn decode_next(&mut self) -> Result<Self::DecodeNext<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn try_decode_next(&mut self) -> Result<Option<Self::DecodeNext<'_>>, Self::Error> {
        Ok(Some(self.reborrow()))
    }
}

#[musli_core::trait_defaults]
impl<'de, C, M> EntryDecoder<'de> for FormatDecoder<'_, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeKey<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;
    type DecodeValue = Self;
    type Checkpoint = &'de [u8];

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn checkpoint(&self) -> Option<Self::Checkpoint> {
        Some(*self.input)
    }

    fn restore(&mut self, checkpoint: Self::Checkpoint) {
        *self.input = checkpoint;
    }

    fn decode_key(&mut self) -> Result<Self::DecodeKey<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn decode_value(self) -> Result<Self::DecodeValue, Self::Error> {
        Ok(self)
    }
}

#[musli_core::trait_defaults]
impl<'de, C, M> VariantDecoder<'de> for FormatDecoder<'_, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeTag<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;
    type DecodeValue<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn decode_tag(&mut self) -> Result<Self::DecodeTag<'_>, Self::Error> {
        Ok(self.reborrow())
    }

    fn decode_value(&mut self) -> Result<Self::DecodeValue<'_>, Self::Error> {
        Ok(self.reborrow())
    }
}

struct CountedDecoder<'a, 'de, C, M> {
    remaining: usize,
    decoder: FormatDecoder<'a, 'de, C, M>,
}

impl<'de, C, M> CountedDecoder<'_, 'de, C, M>
where
    C: Context,
{
    fn next_element(&mut self) -> Option<FormatDecoder<'_, 'de, C, M>> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(self.decoder.reborrow())
    }

    /// The length comes from the input, so it is only reported if the input has
    /// at least one byte per element. Elements can be empty, so a larger length
    /// is unknown rather than an error.
    fn remaining_hint(&self) -> SizeHint {
        if self.remaining > self.decoder.input.len() {
            return SizeHint::any();
        }

        SizeHint::exact(self.remaining)
    }
}

#[musli_core::trait_defaults]
impl<'de, C, M> SequenceDecoder<'de> for CountedDecoder<'_, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeNext<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.decoder.cx
    }

    fn size_hint(&self) -> SizeHint {
        self.remaining_hint()
    }

    fn decode_next(&mut self) -> Result<Self::DecodeNext<'_>, Self::Error> {
        let cx = self.decoder.cx;
        self.next_element()
            .ok_or_else(|| cx.message("No remaining elements"))
    }

    fn try_decode_next(&mut self) -> Result<Option<Self::DecodeNext<'_>>, Self::Error> {
        Ok(self.next_element())
    }
}

#[musli_core::trait_defaults]
impl<'de, C, M> MapDecoder<'de> for CountedDecoder<'_, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeEntry<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;
    type DecodeRemainingEntries<'this>
        = CountedDecoder<'this, 'de, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.decoder.cx
    }

    fn size_hint(&self) -> SizeHint {
        self.remaining_hint()
    }

    fn decode_entry(&mut self) -> Result<Option<Self::DecodeEntry<'_>>, Self::Error> {
        Ok(self.next_element())
    }

    fn decode_remaining_entries(
        &mut self,
    ) -> Result<Self::DecodeRemainingEntries<'_>, Self::Error> {
        Ok(CountedDecoder {
            remaining: std::mem::take(&mut self.remaining),
            decoder: self.decoder.reborrow(),
        })
    }
}

#[musli_core::trait_defaults]
impl<'de, C, M> EntriesDecoder<'de> for CountedDecoder<'_, 'de, C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type DecodeEntryKey<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;
    type DecodeEntryValue<'this>
        = FormatDecoder<'this, 'de, C, M>
    where
        Self: 'this;

    fn cx(&self) -> Self::Cx {
        self.decoder.cx
    }

    fn size_hint(&self) -> SizeHint {
        self.remaining_hint()
    }

    fn decode_entry_key(&mut self) -> Result<Option<Self::DecodeEntryKey<'_>>, Self::Error> {
        Ok(self.next_element())
    }

    fn decode_entry_value(&mut self) -> Result<Self::DecodeEntryValue<'_>, Self::Error> {
        Ok(self.decoder.reborrow())
    }

    fn end_entries(self) -> Result<(), Self::Error> {
        if self.remaining != 0 {
            return Err(self.decoder.cx.message("Entries remain"));
        }

        Ok(())
    }
}

#[track_caller]
fn roundtrip<M, T>(value: T) -> Vec<u8>
where
    M: 'static,
    T: fmt::Debug + PartialEq + Encode<M> + DecodeOwned<M, Global>,
{
    let bytes = to_vec::<M, _>(&value).unwrap();
    assert_eq!(from_slice::<M, T>(&bytes).unwrap(), value);
    bytes
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Person {
    name: String,
    age: Option<u8>,
    tags: Vec<String>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
enum Shape {
    Empty,
    Circle(f32),
    Rect { width: u32, height: u32 },
}

enum Custom {}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(mode = Custom, packed)]
struct Peer {
    port: u16,
    #[musli(mode = Custom, as = Binary)]
    addr: Ipv4Addr,
    #[musli(mode = Custom, as = Text)]
    person: Person,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Tree {
    children: Vec<Tree>,
}

/// The size hints of a sequence of bytes, before each element and at the end.
struct SequenceHints(Vec<Option<usize>>);

impl<'de, M, A> Decode<'de, M, A> for SequenceHints
where
    A: Allocator,
{
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de>,
    {
        decoder.decode_sequence(|seq| {
            let mut hints = vec![seq.size_hint().into_option()];

            loop {
                let Some(decoder) = seq.try_decode_next()? else {
                    break;
                };

                decoder.decode_u8()?;
                hints.push(seq.size_hint().into_option());
            }

            Ok(Self(hints))
        })
    }
}

/// The size hints of a map of bytes, as a map and as its remaining entries.
struct MapHints(Option<usize>, Option<usize>);

impl<'de, M, A> Decode<'de, M, A> for MapHints
where
    A: Allocator,
{
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de>,
    {
        decoder.decode_map(|map| {
            let map_hint = map.size_hint().into_option();
            let mut entries = map.decode_remaining_entries()?;
            let entries_hint = entries.size_hint().into_option();

            loop {
                let Some(key) = entries.decode_entry_key()? else {
                    break;
                };

                key.decode_u8()?;
                entries.decode_entry_value()?.decode_u8()?;
            }

            entries.end_entries()?;
            Ok(Self(map_hint, entries_hint))
        })
    }
}

fn person() -> Person {
    Person {
        name: String::from("Aristotle"),
        age: Some(61),
        tags: vec![String::from("a"), String::from("b")],
    }
}

#[test]
fn numbers() {
    macro_rules! integers {
        ($($ty:ty),*) => {
            $(
                roundtrip::<Binary, _>(<$ty>::MIN);
                roundtrip::<Binary, _>(<$ty>::MAX);
            )*
        };
    }

    integers!(u8, u16, u32, u64, u128, usize);
    integers!(i8, i16, i32, i64, i128, isize);
    integers!(f32, f64);

    assert_eq!(roundtrip::<Binary, _>(0x0102u16), [2, 1]);
    assert_eq!(roundtrip::<Binary, _>(true), [1]);
    assert_eq!(roundtrip::<Binary, _>('a'), [97, 0, 0, 0]);
}

#[test]
fn strings() {
    let bytes = roundtrip::<Binary, _>(String::from("hi"));
    assert_eq!(bytes, [2, 0, 0, 0, b'h', b'i']);
    assert_eq!(from_slice::<Binary, &str>(&bytes), Ok("hi"));
}

#[test]
fn options() {
    assert_eq!(roundtrip::<Binary, _>(None::<u8>), [0]);
    assert_eq!(roundtrip::<Binary, _>(Some(7u8)), [1, 7]);
    assert_eq!(roundtrip::<Binary, _>(Some(None::<u8>)), [1, 0]);
}

#[test]
fn sequences() {
    assert_eq!(roundtrip::<Binary, _>(vec![1u8, 2]), [2, 0, 0, 0, 1, 2]);
    roundtrip::<Binary, _>(vec![vec![1u32], vec![], vec![2, 3]]);
    roundtrip::<Binary, _>((1u8, String::from("two"), [3u64; 3]));
}

#[test]
fn maps() {
    let map = BTreeMap::from([(1u8, String::from("a")), (2, String::from("b"))]);

    assert_eq!(
        roundtrip::<Binary, _>(map),
        [2, 0, 0, 0, 1, 1, 0, 0, 0, b'a', 2, 1, 0, 0, 0, b'b']
    );
}

#[test]
fn size_hints() {
    let bytes = to_vec::<Binary, _>(&vec![1u8, 2]).unwrap();
    let SequenceHints(hints) = from_slice::<Binary, _>(&bytes).unwrap();
    assert_eq!(hints, [Some(2), Some(1), Some(0)]);

    let bytes = to_vec::<Binary, _>(&BTreeMap::from([(1u8, 2u8), (3, 4)])).unwrap();
    let MapHints(map, entries) = from_slice::<Binary, _>(&bytes).unwrap();
    assert_eq!((map, entries), (Some(2), Some(2)));
}

#[test]
fn size_hints_are_bounded_by_the_input() {
    let bytes = [255, 255, 255, 255, 1, 2];
    let cx = FormatContext::new_in(Global::new());

    let hint = FormatDecoder::<_, Binary>::new(&cx, &mut &bytes[..]).decode_sequence(|seq| {
        let hint = SequenceDecoder::size_hint(seq).into_option();
        seq.remaining = 0;
        Ok(hint)
    });

    assert_eq!(hint, Ok(None));
    assert!(from_slice::<Binary, Vec<u8>>(&bytes).is_err());

    // Empty elements can outnumber the bytes.
    assert_eq!(roundtrip::<Binary, _>(vec![(); 3]), [3, 0, 0, 0]);
}

#[test]
fn without_an_allocator() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Borrowed<'de> {
        name: &'de str,
        shape: Shape,
    }

    let value = Borrowed {
        name: "circle",
        shape: Shape::Circle(1.5),
    };

    let bytes = to_vec::<Text, _>(&value).unwrap();
    let actual = from_slice_in::<Text, Borrowed<'_>, _>(&bytes, Disabled::new());
    assert_eq!(actual, Ok(value));

    let bytes = to_vec::<Binary, _>("circle").unwrap();
    let error = from_slice_in::<Binary, alloc::String<Disabled>, _>(&bytes, Disabled::new())
        .err()
        .unwrap();
    assert_eq!(error, Error(String::from("Failed to allocate memory")));
}

#[test]
fn derived_struct() {
    let binary = roundtrip::<Binary, _>(person());
    let text = roundtrip::<Text, _>(person());

    // The first field is named by its index or its name.
    assert_eq!(binary[..12], [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(text[..12], *b"\x03\0\0\0\x04\0\0\0name");
}

#[test]
fn derived_enum() {
    for shape in [
        Shape::Empty,
        Shape::Circle(1.5),
        Shape::Rect {
            width: 1,
            height: 2,
        },
    ] {
        let binary = to_vec::<Binary, _>(&shape).unwrap();
        assert_eq!(from_slice::<Binary, Shape>(&binary).unwrap(), shape);
        roundtrip::<Text, _>(shape);
    }
}

#[test]
fn changes_mode() {
    let bytes = roundtrip::<Custom, _>(Peer {
        port: 80,
        addr: Ipv4Addr::LOCALHOST,
        person: person(),
    });

    let mut expected = vec![80, 0, 127, 0, 0, 1];
    expected.extend(to_vec::<Text, _>(&person()).unwrap());
    assert_eq!(bytes, expected);
}

#[test]
fn errors() {
    let error = from_slice::<Binary, u32>(&[1, 2]).unwrap_err();
    assert_eq!(error, Error(String::from("Expected 4 bytes, but 2 remain")));

    let error = from_slice::<Binary, u8>(&[1, 2]).unwrap_err();
    assert_eq!(error, Error(String::from("1 trailing bytes")));

    let bytes = to_vec::<Binary, _>(&person()).unwrap();

    for n in 0..bytes.len() {
        assert!(from_slice::<Binary, Person>(&bytes[..n]).is_err());
    }
}

#[test]
fn nesting_is_limited() {
    let tree = |depth: usize| {
        (0..depth).fold(Tree { children: vec![] }, |tree, _| Tree {
            children: vec![tree],
        })
    };

    // Each tree is a map with a sequence in it.
    roundtrip::<Binary, _>(tree(MAX_DEPTH / 2 - 1));

    let bytes = to_vec::<Binary, _>(&tree(MAX_DEPTH / 2)).unwrap();
    let error = from_slice::<Binary, Tree>(&bytes).unwrap_err();
    assert_eq!(error, Error(String::from("Nested too deeply")));
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Pair<A, B>(A, B);

#[derive(Debug, PartialEq, Encode, Decode)]
enum EitherGeneric<A, B> {
    Left(A),
    Right(B),
}

#[derive(Debug, PartialEq, Encode, Decode)]
enum HygieneEnum {
    Fields { _0: u32, _encoder: String },
}

struct InnerAttrVisitor;

#[musli_core::trait_defaults]
impl<C> UnsizedVisitor<'_, C, str> for InnerAttrVisitor
where
    C: Context,
{
    #![allow(unused)]

    type Ok = usize;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a string")
    }

    fn visit_ref(self, _: C, v: &str) -> Result<Self::Ok, Self::Error> {
        Ok(v.len())
    }
}

fn roundtrip_default<M, T>(value: T)
where
    M: musli_core::mode::DefaultMode,
    T: fmt::Debug + PartialEq + Encode<M> + DecodeOwned<M, Global>,
{
    let bytes = to_vec::<M, _>(&value).unwrap();
    let decoded: T = from_slice::<M, _>(&bytes).unwrap();
    assert_eq!(decoded, value);
}

#[test]
fn generic_a_and_hygiene_and_default_mode() {
    use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV4};
    use std::rc::Rc;
    use std::sync::Arc;

    roundtrip::<Binary, _>(Pair(42u32, String::from("ok")));
    roundtrip::<Text, _>(EitherGeneric::<u32, String>::Left(7));
    roundtrip::<Text, _>(EitherGeneric::<u32, String>::Right(String::from("r")));
    roundtrip::<Binary, _>(HygieneEnum::Fields {
        _0: 1,
        _encoder: String::from("x"),
    });
    roundtrip::<Text, _>(HygieneEnum::Fields {
        _0: 2,
        _encoder: String::from("y"),
    });

    // Generic over `M: DefaultMode` without leaking private tag bounds.
    roundtrip_default::<Binary, Result<u32, String>>(Ok(10));
    roundtrip_default::<Text, Result<u32, String>>(Err(String::from("nope")));
    roundtrip_default::<Binary, IpAddr>(IpAddr::V4(Ipv4Addr::LOCALHOST));
    roundtrip_default::<Text, IpAddr>(IpAddr::V6(Ipv6Addr::LOCALHOST));
    roundtrip_default::<Binary, SocketAddr>(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::LOCALHOST,
        8080,
    )));
    roundtrip_default::<Text, SocketAddr>(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::LOCALHOST,
        8080,
    )));
    roundtrip_default::<Binary, PhantomData<str>>(PhantomData);

    // `musli_core::alloc::Box<T, A>` Encode/Decode.
    let boxed = alloc::Box::new_in(123u32, Global::new()).unwrap();
    let bytes = to_vec::<Binary, _>(&boxed).unwrap();
    let decoded: alloc::Box<u32, Global> = from_slice::<Binary, _>(&bytes).unwrap();
    assert_eq!(*decoded, 123);

    // `Arc<[u8]>` and `Rc<[u8]>` EncodeBytes/DecodeBytes.
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct SharedBytes {
        #[musli(bytes)]
        arc: Arc<[u8]>,
        #[musli(bytes)]
        rc: Rc<[u8]>,
    }

    roundtrip::<Binary, _>(SharedBytes {
        arc: Arc::from(&b"hello"[..]),
        rc: Rc::from(&b"world"[..]),
    });

    // Ensure `InnerAttrVisitor` compiled with inner `#![allow(unused)]`.
    let _ = InnerAttrVisitor;
}
