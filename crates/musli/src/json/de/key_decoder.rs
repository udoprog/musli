use core::fmt;
use core::marker::PhantomData;

use crate::Context;
use crate::alloc::Vec;
use crate::de::{Decoder, SizeHint, Skip, UnsizedVisitor, Visitor};
use crate::number::{Integer, Json};

use super::super::parser::{Parser, Token};
use super::JsonDecoder;

/// A JSON object key decoder for Müsli.
pub(crate) struct JsonKeyDecoder<P, C, M> {
    cx: C,
    parser: P,
    _marker: PhantomData<M>,
}

impl<'de, P, C, M> JsonKeyDecoder<P, C, M>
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

    /// Decode an integer which makes up the whole key.
    #[inline]
    fn decode_integer<T>(mut self) -> Result<T, C::Error>
    where
        T: Integer,
    {
        let cx = self.cx;
        self.parser.skip_whitespace(cx);
        let start = cx.mark();

        let mut scratch = Vec::new_in(cx.alloc());
        let string = self.parser.parse_string(cx, true, &mut scratch)?;
        let bytes = string.as_str().as_bytes();

        match T::parse::<Json>(bytes) {
            Ok((value, len)) if len == bytes.len() => Ok(value),
            Ok(..) => Err(cx.message_at(&start, "Expected an object key which is only a number")),
            Err(error) => Err(cx.message_at(&start, error)),
        }
    }
}

#[crate::trait_defaults(crate)]
impl<'de, P, C, M> Decoder<'de> for JsonKeyDecoder<P, C, M>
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
        = JsonKeyDecoder<P, C, N>
    where
        N: 'static;
    type TryClone = JsonKeyDecoder<P::TryClone, C, M>;

    #[inline]
    fn with_mode<N>(self) -> Result<Self::WithMode<N>, Self::Error>
    where
        N: 'static,
    {
        Ok(JsonKeyDecoder {
            cx: self.cx,
            parser: self.parser,
            _marker: PhantomData,
        })
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.cx
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "value that can be decoded from a object key")
    }

    #[inline]
    fn try_clone(&self) -> Option<Self::TryClone> {
        Some(JsonKeyDecoder::new(self.cx, self.parser.try_clone()?))
    }

    #[inline]
    fn skip(self) -> Result<(), Self::Error> {
        JsonDecoder::<_, _, M>::new(self.cx, self.parser).skip()
    }

    #[inline]
    fn try_skip(self) -> Result<Skip, Self::Error> {
        self.skip()?;
        Ok(Skip::Skipped)
    }

    #[inline]
    fn decode_u8(self) -> Result<u8, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_u16(self) -> Result<u16, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_u32(self) -> Result<u32, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_u64(self) -> Result<u64, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_u128(self) -> Result<u128, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_i8(self) -> Result<i8, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_i16(self) -> Result<i16, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_i32(self) -> Result<i32, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_i64(self) -> Result<i64, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_i128(self) -> Result<i128, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_usize(self) -> Result<usize, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_isize(self) -> Result<isize, Self::Error> {
        self.decode_integer()
    }

    #[inline]
    fn decode_char(self) -> Result<char, Self::Error> {
        JsonDecoder::<_, _, M>::new(self.cx, self.parser).decode_char()
    }

    #[inline]
    fn decode_string<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, C, str, Error = Self::Error, Allocator = Self::Allocator>,
    {
        JsonDecoder::<_, _, M>::new(self.cx, self.parser).decode_string(visitor)
    }

    #[inline]
    fn decode_any<V>(mut self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        match self.parser.lex(self.cx) {
            Token::String => {
                let visitor = visitor.visit_string(self.cx, SizeHint::any())?;
                self.decode_string(visitor)
            }
            Token::Number => self.decode_number(visitor),
            token => Err(self
                .cx
                .message(format_args!("Unsupported key type {token:?}"))),
        }
    }
}
