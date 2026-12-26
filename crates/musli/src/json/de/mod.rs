mod object_decoder;
use self::object_decoder::JsonObjectDecoder;

mod object_pair_decoder;
use self::object_pair_decoder::JsonObjectPairDecoder;

mod key_decoder;
use self::key_decoder::JsonKeyDecoder;

mod sequence_decoder;
use self::sequence_decoder::JsonSequenceDecoder;

mod variant_decoder;
use self::variant_decoder::JsonVariantDecoder;

use core::fmt;
use core::marker::PhantomData;
use core::str;

use crate::Context;
use crate::Options;
use crate::alloc::{AllocError, Allocator, Vec};
use crate::context::nested;
use crate::de::{Decoder, SequenceDecoder, SizeHint, Skip, UnsizedVisitor, Visitor};
use crate::hint::{MapHint, SequenceHint};
use crate::options;
use crate::value::{IntoValueDecoder, Value};

#[cfg(not(feature = "parse-full"))]
use super::parser::number::{
    parse_signed_base as parse_signed, parse_unsigned_base as parse_unsigned,
};
#[cfg(feature = "parse-full")]
use super::parser::number::{
    parse_signed_full as parse_signed, parse_unsigned_full as parse_unsigned,
};
use super::parser::{Parser, StringReference, Token, number};

const BUFFER_OPTIONS: Options = options::new().map_keys_as_numbers().build();

/// A JSON decoder for Müsli.
pub(crate) struct JsonDecoder<P, C, M> {
    cx: C,
    parser: P,
    _marker: PhantomData<M>,
}

impl<'de, P, C, M> JsonDecoder<P, C, M>
where
    P: Parser<'de>,
    C: Context,
    M: 'static,
{
    /// Construct a new decoder.
    #[inline]
    pub(crate) fn new(cx: C, parser: P) -> Self {
        Self {
            cx,
            parser,
            _marker: PhantomData,
        }
    }

    /// Skip over any values.
    ///
    /// This is iterative so that deeply nested input cannot overflow the
    /// stack. It accepts the same grammar as decoding through
    /// [`JsonSequenceDecoder`] and [`JsonObjectDecoder`] does.
    pub(crate) fn skip_any(mut self) -> Result<(), C::Error> {
        let cx = self.cx;
        let mut nesting = Nesting::new(cx.alloc());
        // Whether we are at the first entry of the innermost container, which is
        // the only one not preceded by a comma.
        let mut first;

        'value: loop {
            self.parser.skip_whitespace(cx);
            let start = cx.mark();

            match self.parser.lex(cx) {
                Token::OpenBrace => {
                    self.parser.skip(cx, 1)?;
                    nesting.push(true).map_err(cx.map())?;
                    first = true;
                }
                Token::OpenBracket => {
                    self.parser.skip(cx, 1)?;
                    nesting.push(false).map_err(cx.map())?;
                    first = true;
                }
                Token::Null => {
                    self.parser.parse_exact(cx, "null")?;
                    first = false;
                }
                Token::True => {
                    self.parser.parse_exact(cx, "true")?;
                    first = false;
                }
                Token::False => {
                    self.parser.parse_exact(cx, "false")?;
                    first = false;
                }
                Token::Number => {
                    number::skip_number(cx, self.parser.borrow_mut())?;
                    first = false;
                }
                Token::String => {
                    // Skip over opening quote.
                    self.parser.skip(cx, 1)?;
                    self.parser.skip_string_inner(cx)?;
                    first = false;
                }
                actual => {
                    return Err(
                        cx.message_at(&start, format_args!("Expected value, found {actual}"))
                    );
                }
            }

            // Find the next value in the enclosing containers, closing the ones
            // that end along the way.
            while let Some(is_object) = nesting.last() {
                let token = self.parser.lex(cx);

                if matches!(
                    (is_object, token),
                    (true, Token::CloseBrace) | (false, Token::CloseBracket)
                ) {
                    self.parser.skip(cx, 1)?;
                    nesting.pop();
                    first = false;
                    continue;
                }

                if !first {
                    if !matches!(token, Token::Comma) {
                        let end = if is_object { '}' } else { ']' };

                        return Err(cx.message(format_args!(
                            "Expected `,` or closing `{end}`, but found {token}"
                        )));
                    }

                    self.parser.skip(cx, 1)?;
                }

                if is_object {
                    let token = self.parser.lex(cx);

                    if !matches!(token, Token::String) {
                        return Err(
                            cx.message(format_args!("Expected object key, but found {token}"))
                        );
                    }

                    // Skip over the key and its opening quote.
                    self.parser.skip(cx, 1)?;
                    self.parser.skip_string_inner(cx)?;

                    let actual = self.parser.lex(cx);

                    if !matches!(actual, Token::Colon) {
                        return Err(cx.message(format_args!("Expected colon `:`, was {actual}")));
                    }

                    self.parser.skip(cx, 1)?;
                }

                continue 'value;
            }

            return Ok(());
        }
    }

    #[inline]
    fn parse_true(mut self) -> Result<(), C::Error> {
        self.parser.parse_exact(self.cx, "true")
    }

    #[inline]
    fn parse_false(mut self) -> Result<(), C::Error> {
        self.parser.parse_exact(self.cx, "false")
    }

    #[inline]
    fn parse_null(mut self) -> Result<(), C::Error> {
        self.parser.parse_exact(self.cx, "null")
    }
}

#[crate::trait_defaults(crate)]
impl<'de, P, C, M> Decoder<'de> for JsonDecoder<P, C, M>
where
    P: Parser<'de>,
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type WithMode<N>
        = JsonDecoder<P, C, N>
    where
        N: 'static;
    type TryClone = JsonDecoder<P::TryClone, C, M>;
    type DecodeBuffer = IntoValueDecoder<BUFFER_OPTIONS, C, C::Allocator, M>;
    type DecodePack = JsonSequenceDecoder<P, C, M>;
    type DecodeSequence = JsonSequenceDecoder<P, C, M>;
    type DecodeMap = JsonObjectDecoder<P, C, M>;
    type DecodeMapEntries = JsonObjectDecoder<P, C, M>;
    type DecodeSome = JsonDecoder<P, C, M>;
    type DecodeVariant = JsonVariantDecoder<P, C, M>;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        JsonDecoder {
            cx: self.cx,
            parser: self.parser,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.cx
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "value that can be decoded from JSON")
    }

    #[inline]
    fn try_clone(&self) -> Option<Self::TryClone> {
        Some(JsonDecoder::new(self.cx, self.parser.try_clone()?))
    }

    #[inline]
    fn skip(self) -> Result<(), Self::Error> {
        self.skip_any()
    }

    #[inline]
    fn try_skip(self) -> Result<Skip, Self::Error> {
        self.skip()?;
        Ok(Skip::Skipped)
    }

    #[inline]
    fn decode_buffer(self) -> Result<Self::DecodeBuffer, Self::Error> {
        let cx = self.cx;
        let value = self.decode::<Value<Self::Allocator>>()?;
        // JSON: Encodes numbers in objects as strings, so we need to permit
        // treating them as such here as well.
        Ok(value.into_decoder(cx))
    }

    #[inline]
    fn decode_empty(mut self) -> Result<(), Self::Error> {
        match self.parser.lex(self.cx) {
            Token::Null => self.parse_null(),
            actual => Err(self.cx.message(format_args!("Expected null, was {actual}"))),
        }
    }

    #[inline]
    fn decode_bool(mut self) -> Result<bool, Self::Error> {
        match self.parser.lex(self.cx) {
            Token::True => {
                self.parse_true()?;
                Ok(true)
            }
            Token::False => {
                self.parse_false()?;
                Ok(false)
            }
            actual => Err(self
                .cx
                .message(format_args!("Expected boolean, was {actual}"))),
        }
    }

    #[inline]
    fn decode_char(mut self) -> Result<char, Self::Error> {
        self.parser.skip_whitespace(self.cx);
        let start = self.cx.mark();
        let mut scratch = Vec::new_in(self.cx.alloc());

        let string = self.parser.parse_string(self.cx, true, &mut scratch)?;
        let string = string.as_str();

        let mut it = string.chars();
        let first = it.next();

        match (first, it.next()) {
            (Some(c), None) => Ok(c),
            _ => Err(self
                .cx
                .message_at(&start, "Expected string with a single character")),
        }
    }

    #[inline]
    fn decode_u8(mut self) -> Result<u8, Self::Error> {
        parse_unsigned(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_u16(mut self) -> Result<u16, Self::Error> {
        parse_unsigned(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_u32(mut self) -> Result<u32, Self::Error> {
        parse_unsigned(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_u64(mut self) -> Result<u64, Self::Error> {
        parse_unsigned(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_u128(mut self) -> Result<u128, Self::Error> {
        parse_unsigned(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_i8(mut self) -> Result<i8, Self::Error> {
        parse_signed(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_i16(mut self) -> Result<i16, Self::Error> {
        parse_signed(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_i32(mut self) -> Result<i32, Self::Error> {
        parse_signed(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_i64(mut self) -> Result<i64, Self::Error> {
        parse_signed(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_i128(mut self) -> Result<i128, Self::Error> {
        parse_signed(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_usize(mut self) -> Result<usize, Self::Error> {
        parse_unsigned(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_isize(mut self) -> Result<isize, Self::Error> {
        parse_signed(self.cx, self.parser.borrow_mut())
    }

    #[inline]
    fn decode_f32(mut self) -> Result<f32, Self::Error> {
        self.parser.skip_whitespace(self.cx);
        self.parser.parse_f32(self.cx)
    }

    #[inline]
    fn decode_f64(mut self) -> Result<f64, Self::Error> {
        self.parser.skip_whitespace(self.cx);
        self.parser.parse_f64(self.cx)
    }

    #[inline]
    fn decode_array<const N: usize>(self) -> Result<[u8; N], Self::Error> {
        let cx = self.cx;
        let mut this = self;
        this.parser.skip_whitespace(cx);
        let mark = cx.mark();

        this.decode_sequence(|seq| {
            let mut bytes = [0; N];
            let mut index = 0;

            while let Some(item) = seq.try_decode_next()? {
                if let Some(byte) = bytes.get_mut(index) {
                    *byte = item.decode_u8()?;
                } else {
                    item.skip()?;
                }

                index = index.saturating_add(1);
            }

            if index != N {
                return Err(cx.message_at(
                    &mark,
                    format_args!(
                        "Array with length {index} does not have the expected {N} number of elements"
                    ),
                ));
            }

            Ok(bytes)
        })
    }

    #[inline]
    fn decode_bytes<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, [u8], Error = Self::Error, Allocator = Self::Allocator>,
    {
        let cx = self.cx;

        self.decode_sequence(|seq| {
            let mut bytes = Vec::with_capacity_in(seq.size_hint().or_default(), cx.alloc())
                .map_err(cx.map())?;

            while let Some(item) = seq.try_decode_next()? {
                let b = item.decode_u8()?;
                bytes.push(b).map_err(cx.map())?;
            }

            visitor.visit_owned(cx, bytes)
        })
    }

    #[inline]
    fn decode_string<V>(mut self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, str, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let mut scratch = Vec::new_in(self.cx.alloc());

        match self.parser.parse_string(self.cx, true, &mut scratch)? {
            StringReference::Borrowed(borrowed) => visitor.visit_borrowed(self.cx, borrowed),
            StringReference::Scratch(string) => visitor.visit_ref(self.cx, string),
        }
    }

    #[inline]
    fn decode_option(mut self) -> Result<Option<Self::DecodeSome>, Self::Error> {
        if self.parser.lex(self.cx).is_null() {
            self.parse_null()?;
            Ok(None)
        } else {
            Ok(Some(self))
        }
    }

    #[inline]
    fn decode_pack<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodePack) -> Result<O, Self::Error>,
    {
        let mut decoder = JsonSequenceDecoder::new(self.cx, None, self.parser)?;
        let output = nested(self.cx, || f(&mut decoder))?;
        decoder.skip_sequence_remaining()?;
        Ok(output)
    }

    #[inline]
    fn decode_sequence<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeSequence) -> Result<O, Self::Error>,
    {
        let mut decoder = JsonSequenceDecoder::new(self.cx, None, self.parser)?;
        let output = nested(self.cx, || f(&mut decoder))?;
        decoder.skip_sequence_remaining()?;
        Ok(output)
    }

    #[inline]
    fn decode_sequence_hint<F, O>(self, hint: impl SequenceHint, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeSequence) -> Result<O, Self::Error>,
    {
        let size = hint.get();
        let mut decoder = JsonSequenceDecoder::new(self.cx, size, self.parser)?;
        let output = nested(self.cx, || f(&mut decoder))?;
        decoder.skip_sequence_remaining()?;
        Ok(output)
    }

    #[inline]
    fn decode_map<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        let mut decoder = JsonObjectDecoder::new(self.cx, None, self.parser)?;
        let output = nested(self.cx, || f(&mut decoder))?;
        decoder.skip_object_remaining()?;
        Ok(output)
    }

    #[inline]
    fn decode_map_hint<F, O>(self, hint: impl MapHint, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        let mut decoder = JsonObjectDecoder::new(self.cx, hint.get(), self.parser)?;
        let output = nested(self.cx, || f(&mut decoder))?;
        decoder.skip_object_remaining()?;
        Ok(output)
    }

    #[inline]
    fn decode_map_begin(self) -> Result<Self::DecodeMap, Self::Error> {
        JsonObjectDecoder::new(self.cx, None, self.parser)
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
        JsonObjectDecoder::new(self.cx, None, self.parser)
    }

    #[inline]
    fn decode_variant<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeVariant) -> Result<O, Self::Error>,
    {
        let mut decoder = JsonVariantDecoder::new(self.cx, self.parser)?;
        let output = nested(self.cx, || f(&mut decoder))?;
        decoder.end()?;
        Ok(output)
    }

    #[inline]
    fn decode_number<V>(mut self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        self.parser.parse_number(self.cx, visitor)
    }

    #[inline]
    fn decode_any<V>(mut self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let cx = self.cx;

        match self.parser.lex(cx) {
            Token::OpenBrace => self.decode_map(|decoder| visitor.visit_map(decoder)),
            Token::OpenBracket => self.decode_sequence(|decoder| visitor.visit_sequence(decoder)),
            Token::String => {
                let visitor = visitor.visit_string(cx, SizeHint::any())?;
                self.decode_string(visitor)
            }
            Token::Number => self.decode_number(visitor),
            Token::Null => {
                self.parse_null()?;
                visitor.visit_empty(cx)
            }
            Token::True => {
                self.parse_true()?;
                visitor.visit_bool(cx, true)
            }
            Token::False => {
                self.parse_false()?;
                visitor.visit_bool(cx, false)
            }
            token => Err(cx.message(format_args!("Expected value, found {token:?}"))),
        }
    }
}

/// A stack of the kinds of containers being skipped over, `true` for objects
/// and `false` for arrays.
///
/// The first levels are tracked inline, deeper levels spill into the
/// allocator.
struct Nesting<A>
where
    A: Allocator,
{
    len: usize,
    inline: u64,
    spill: Vec<u64, A>,
}

impl<A> Nesting<A>
where
    A: Allocator,
{
    #[inline]
    fn new(alloc: A) -> Self {
        Self {
            len: 0,
            inline: 0,
            spill: Vec::new_in(alloc),
        }
    }

    #[inline]
    fn push(&mut self, is_object: bool) -> Result<(), AllocError> {
        let (word, bit) = (self.len / 64, self.len % 64);

        let slot = if word == 0 {
            &mut self.inline
        } else {
            if word > self.spill.len() {
                self.spill.push(0)?;
            }

            &mut self.spill.as_mut_slice()[word - 1]
        };

        if is_object {
            *slot |= 1 << bit;
        } else {
            *slot &= !(1 << bit);
        }

        self.len += 1;
        Ok(())
    }

    #[inline]
    fn pop(&mut self) {
        self.len -= 1;
    }

    #[inline]
    fn last(&self) -> Option<bool> {
        let index = self.len.checked_sub(1)?;
        let (word, bit) = (index / 64, index % 64);

        let slot = if word == 0 {
            self.inline
        } else {
            self.spill.as_slice()[word - 1]
        };

        Some(slot & (1 << bit) != 0)
    }
}
