use core::cmp::Ordering;
use core::fmt::{self, Write};
use core::marker::PhantomData;
use core::str;

#[cfg(feature = "alloc")]
use crate::alloc::Global;
use crate::alloc::{AllocError, Box, FromAllocator, GlobalAllocator, String, Vec};
use crate::de::{AsDecoder, Decode, Decoder, Visitor};
use crate::de::{
    EntryDecoder, MapDecoder, SequenceDecoder, SizeHint, UnsizedVisitor, VariantDecoder,
};
use crate::en::{Encode, Encoder};
use crate::en::{MapEncoder, SequenceEncoder, VariantEncoder};
use crate::{Allocator, Context, Options};

use super::de::ValueDecoder;
use super::type_hint::{FloatKind, IntegerKind, NumberHint, TypeHint};

#[inline]
fn cautious<T>(hint: impl Into<SizeHint>) -> usize {
    const MAX_PREALLOC_BYTES: usize = 1024 * 1024;

    if size_of::<T>() == 0 {
        return 0;
    }

    hint.into()
        .or_default()
        .min(MAX_PREALLOC_BYTES / size_of::<T>())
}

/// This is a type-erased value which can be deserialized from any [Müsli]
/// supported type.
///
/// It's primarily used to store or cache values for more complex processing,
/// but can also be used to store any value in-memory.
///
/// [Müsli]: https://github.com/udoprog/musli
///
/// # Nesting limit
///
/// Decoding a value is subject to the nesting limit of the context in use,
/// where sequences, maps, variants and optional values each count as one level.
/// The [`DefaultContext`] accepts at most 128 levels by default, deeper input
/// is rejected with an error instead of overflowing the stack. See
/// [`DefaultContext::with_nesting_limit`] to change it.
///
/// [`DefaultContext`]: crate::context::DefaultContext
/// [`DefaultContext::with_nesting_limit`]: crate::context::DefaultContext::with_nesting_limit
///
/// # Examples
///
/// ```
/// use musli::{Decode, Encode};
/// use musli::value::{self, Value};
/// use musli::mode::Binary;
///
/// #[derive(Decode, Encode)]
/// struct Person {
///     name: String,
///     age: u32,
/// }
///
/// let person = Person { name: "Alice".to_string(), age: 30 };
/// let value = value::encode(person)?;
///
/// let person: Person = value::decode(&value)?;
///
/// assert_eq!(person.name, "Alice");
/// assert_eq!(person.age, 30);
/// # Ok::<_, value::Error>(())
/// ```
///
/// Building a value directly:
///
/// ```
/// use musli::alloc::Global;
/// use musli::value::Value;
///
/// let alloc = Global::new();
///
/// let value: Value<Global> = Value::new_map_in([(Value::from(1u32), Value::from(2u32))], alloc)?;
/// # Ok::<_, musli::alloc::AllocError>(())
/// ```
///
/// # Reading a value
///
/// The accessors such as [`Value::as_str`], [`Value::as_u64`] or
/// [`Value::as_map`] read a value without decoding it, returning `None` if
/// the value is of a different kind.
///
/// ```
/// use musli::value::Value;
///
/// let value: Value = musli::json::from_str(r#"{"name": "Alice", "age": 30}"#)?;
///
/// let map = value.as_map().unwrap();
/// assert_eq!(map[0].0.as_str(), Some("name"));
/// assert_eq!(map[0].1.as_str(), Some("Alice"));
/// assert_eq!(map[1].1.as_u64(), Some(30));
/// assert_eq!(map[1].1.as_f64(), Some(30.0));
/// assert_eq!(map[1].1.as_str(), None);
/// # Ok::<_, Box<dyn core::error::Error>>(())
/// ```
///
/// # Allocators
///
/// A value stores its data in the allocator `A`, which defaults to [`Global`]
/// when the `alloc` feature is enabled, so `Value` is the same as
/// `Value<Global>`.
///
/// A `Value<Global>` can be decoded by any decoder, whichever allocator the
/// decoder uses, so a type holding one can derive [`Decode`] without further
/// attributes. Other allocators such as [`Slice`] can only be obtained from a
/// decoder using that same allocator, so a type holding a value in them has to
/// be generic over the allocator or pin it with `#[musli(allocator = <type>)]`.
///
/// Since a value can be decoded into more than one allocator, the allocator
/// cannot be inferred from the decoder, so decoding into `Value<_>` does not
/// compile. Write `Value` to decode into the [`Global`] allocator, or name the
/// allocator of the decoder such as `Value<&Slice<'_>>`.
///
/// ```
/// use musli::{Decode, Encode};
/// use musli::value::Value;
///
/// #[derive(Encode, Decode)]
/// struct Request {
///     method: String,
///     params: Value,
/// }
///
/// let request: Request = musli::json::from_str(r#"{"method": "add", "params": [1, 2]}"#)?;
/// assert_eq!(request.method, "add");
///
/// let params = request.params.as_sequence().unwrap();
/// assert_eq!(params[0].as_i64(), Some(1));
/// assert_eq!(params[1].as_i64(), Some(2));
/// # Ok::<_, Box<dyn core::error::Error>>(())
/// ```
///
/// [`Global`]: crate::alloc::Global
/// [`Slice`]: crate::alloc::Slice
#[cfg(feature = "alloc")]
pub struct Value<A = Global>
where
    A: Allocator,
{
    pub(super) kind: ValueKind<A>,
}

/// This is a type-erased value which can be deserialized from any [Müsli]
/// supported type.
///
/// See the documentation of this type when the `alloc` feature is enabled for
/// more details.
///
/// [Müsli]: https://github.com/udoprog/musli
#[cfg(not(feature = "alloc"))]
pub struct Value<A>
where
    A: Allocator,
{
    pub(super) kind: ValueKind<A>,
}

macro_rules! number {
    ($ty:ty, $variant:ident, $kind:path, $as:ty, $constructor:ident, $test:ident, $example:expr) => {
        #[doc = concat!(" Construct a `", stringify!($ty), "` value.")]
        ///
        /// # Examples
        ///
        /// ```
        /// use musli::value::Value;
        /// use musli::alloc::Global;
        ///
        #[doc = concat!(" let value = Value::<Global>::", stringify!($constructor), "(", $example, ");")]
        #[doc = concat!(" assert!(value.", stringify!($test), "());")]
        ///
        /// let value2 = Value::from(());
        /// assert_ne!(value, value2);
        /// ```
        pub const fn $constructor(value: $ty) -> Self {
            Self::new(ValueKind::Number(NumberKind::$variant($kind, value as $as)))
        }

        #[doc = concat!(" Check if the value is a `", stringify!($ty), "`.")]
        ///
        /// # Examples
        ///
        /// ```
        /// use musli::value::Value;
        /// use musli::alloc::Global;
        ///
        #[doc = concat!(" let value = Value::<Global>::", stringify!($constructor), "(", $example, ");")]
        #[doc = concat!(" assert!(value.", stringify!($test), "());")]
        /// ```
        pub fn $test(&self) -> bool {
            matches!(self.kind, ValueKind::Number(NumberKind::$variant($kind, _)))
        }
    }
}

impl<A> Value<A>
where
    A: Allocator,
{
    /// Construct a new value around a kind.
    #[inline]
    pub(crate) const fn new(kind: ValueKind<A>) -> Self {
        Self { kind }
    }

    /// Construct an empty value.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    /// use musli::alloc::Global;
    ///
    /// let value = Value::<Global>::empty();
    /// assert!(value.is_empty());
    ///
    /// let value2 = Value::from(());
    /// assert_eq!(value, value2);
    /// ```
    pub const fn empty() -> Self {
        Self::new(ValueKind::Empty)
    }

    /// Check if the value is a unit.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    /// use musli::alloc::Global;
    ///
    /// let value = Value::<Global>::from(());
    /// assert!(value.is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        matches!(self.kind, ValueKind::Empty)
    }

    /// Construct a boolean value.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    /// use musli::alloc::Global;
    ///
    /// let value = Value::<Global>::bool(true);
    /// assert!(value.is_bool());
    ///
    /// let value2 = Value::from(true);
    /// assert_eq!(value, value2);
    /// ```
    pub const fn bool(value: bool) -> Self {
        Self::new(ValueKind::Bool(value))
    }

    /// Check if the value is a boolean.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    /// use musli::alloc::Global;
    ///
    /// let value = Value::<Global>::bool(true);
    /// assert!(value.is_bool());
    /// ```
    pub fn is_bool(&self) -> bool {
        matches!(self.kind, ValueKind::Bool(_))
    }

    /// Construct a character value.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    /// use musli::alloc::Global;
    ///
    /// let value = Value::<Global>::char('a');
    /// assert!(value.is_char());
    ///
    /// let value2 = Value::from('a');
    /// assert_eq!(value, value2);
    /// ```
    pub const fn char(value: char) -> Self {
        Self::new(ValueKind::Char(value))
    }

    /// Check if the value is a character.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    /// use musli::alloc::Global;
    ///
    /// let value = Value::<Global>::char('a');
    /// assert!(value.is_char());
    /// ```
    pub fn is_char(&self) -> bool {
        matches!(self.kind, ValueKind::Char(_))
    }

    number!(u8, Integer, IntegerKind::U8, u128, u8, is_u8, "42");
    number!(u16, Integer, IntegerKind::U16, u128, u16, is_u16, "42");
    number!(u32, Integer, IntegerKind::U32, u128, u32, is_u32, "42");
    number!(u64, Integer, IntegerKind::U64, u128, u64, is_u64, "42");
    number!(u128, Integer, IntegerKind::U128, u128, u128, is_u128, "42");
    number!(i8, Integer, IntegerKind::I8, u128, i8, is_i8, "42");
    number!(i16, Integer, IntegerKind::I16, u128, i16, is_i16, "42");
    number!(i32, Integer, IntegerKind::I32, u128, i32, is_i32, "42");
    number!(i64, Integer, IntegerKind::I64, u128, i64, is_i64, "42");
    number!(i128, Integer, IntegerKind::I128, u128, i128, is_i128, "42");
    number!(
        usize,
        Integer,
        IntegerKind::USIZE,
        u128,
        usize,
        is_usize,
        "42"
    );
    number!(
        isize,
        Integer,
        IntegerKind::ISIZE,
        u128,
        isize,
        is_isize,
        "42"
    );
    number!(f32, Float, FloatKind::F32, f64, f32, is_f32, "3.14");
    number!(f64, Float, FloatKind::F64, f64, f64, is_f64, "3.14");

    /// Get the value as a boolean.
    ///
    /// Returns `None` if the value is not a boolean.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// assert_eq!(Value::<Global>::bool(true).as_bool(), Some(true));
    /// assert_eq!(Value::<Global>::u32(1).as_bool(), None);
    /// ```
    #[inline]
    pub fn as_bool(&self) -> Option<bool> {
        match self.kind {
            ValueKind::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// Get the value as a character.
    ///
    /// Returns `None` if the value is not a character. A single character
    /// string is not a character.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// assert_eq!(Value::<Global>::char('a').as_char(), Some('a'));
    /// assert_eq!(Value::<Global>::try_from("a")?.as_char(), None);
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn as_char(&self) -> Option<char> {
        match self.kind {
            ValueKind::Char(value) => Some(value),
            _ => None,
        }
    }

    /// Get the value as a signed 64-bit integer.
    ///
    /// Integers of every width and signedness are accepted as long as their
    /// value fits in an `i64`. Returns `None` for integers outside of that
    /// range, for floats even when they have no fractional part, and for
    /// values which are not numbers.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// assert_eq!(Value::<Global>::i8(-42).as_i64(), Some(-42));
    /// assert_eq!(Value::<Global>::u64(42).as_i64(), Some(42));
    /// assert_eq!(Value::<Global>::u64(u64::MAX).as_i64(), None);
    /// assert_eq!(Value::<Global>::f64(42.0).as_i64(), None);
    /// ```
    #[inline]
    pub fn as_i64(&self) -> Option<i64> {
        match self.kind {
            ValueKind::Number(kind) => Number(kind).as_i64(),
            _ => None,
        }
    }

    /// Get the value as an unsigned 64-bit integer.
    ///
    /// Integers of every width and signedness are accepted as long as their
    /// value fits in a `u64`, so negative integers are rejected. Returns
    /// `None` for integers outside of that range, for floats even when they
    /// have no fractional part, and for values which are not numbers.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// assert_eq!(Value::<Global>::u8(42).as_u64(), Some(42));
    /// assert_eq!(Value::<Global>::i64(42).as_u64(), Some(42));
    /// assert_eq!(Value::<Global>::i64(-1).as_u64(), None);
    /// assert_eq!(Value::<Global>::u128(u128::MAX).as_u64(), None);
    /// assert_eq!(Value::<Global>::f64(42.0).as_u64(), None);
    /// ```
    #[inline]
    pub fn as_u64(&self) -> Option<u64> {
        match self.kind {
            ValueKind::Number(kind) => Number(kind).as_u64(),
            _ => None,
        }
    }

    /// Get the value as a 64-bit float.
    ///
    /// Floats are returned as they are, an `f32` widens to an `f64` without
    /// losing precision. Integers of every width are converted to the nearest
    /// `f64`, which is exact for integers whose magnitude is at most 2^53 and
    /// rounds beyond that. Returns `None` for values which are not numbers.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// assert_eq!(Value::<Global>::f32(1.5).as_f64(), Some(1.5));
    /// assert_eq!(Value::<Global>::f64(1.5).as_f64(), Some(1.5));
    /// assert_eq!(Value::<Global>::i32(-42).as_f64(), Some(-42.0));
    /// assert_eq!(Value::<Global>::bool(true).as_f64(), None);
    /// ```
    #[inline]
    pub fn as_f64(&self) -> Option<f64> {
        match self.kind {
            ValueKind::Number(kind) => Number(kind).as_f64(),
            _ => None,
        }
    }

    /// Get the value as a string.
    ///
    /// Returns `None` if the value is not a string, which includes byte
    /// values even when they are valid UTF-8.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    ///
    /// let value: Value = Value::try_from("hello")?;
    /// assert_eq!(value.as_str(), Some("hello"));
    ///
    /// let value: Value = Value::try_from(b"hello")?;
    /// assert_eq!(value.as_str(), None);
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn as_str(&self) -> Option<&str> {
        match &self.kind {
            ValueKind::String(string) => Some(string.as_str()),
            _ => None,
        }
    }

    /// Get the value as bytes.
    ///
    /// Returns `None` if the value is not a byte value, which includes
    /// strings and sequences of numbers.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    ///
    /// let value: Value = Value::try_from(b"hello")?;
    /// assert_eq!(value.as_bytes(), Some(&b"hello"[..]));
    ///
    /// let value: Value = Value::try_from("hello")?;
    /// assert_eq!(value.as_bytes(), None);
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match &self.kind {
            ValueKind::Bytes(bytes) => Some(bytes.as_slice()),
            _ => None,
        }
    }

    /// Get the value as a sequence of values.
    ///
    /// Returns `None` if the value is not a sequence.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::{self, Value};
    ///
    /// let value: Value = value::encode([1u32, 2, 3])?;
    ///
    /// let items = value.as_sequence().unwrap();
    /// assert_eq!(items.len(), 3);
    /// assert_eq!(items[0].as_u64(), Some(1));
    /// # Ok::<_, value::Error>(())
    /// ```
    #[inline]
    pub fn as_sequence(&self) -> Option<&[Value<A>]> {
        match &self.kind {
            ValueKind::Sequence(values) => Some(values.as_slice()),
            _ => None,
        }
    }

    /// Get the value as the entries of a map.
    ///
    /// The entries are in the order they were decoded or constructed in, and
    /// may contain duplicate keys. Returns `None` if the value is not a map.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::Value;
    ///
    /// let value: Value = musli::json::from_str(r#"{"a": 1, "b": 2}"#)?;
    ///
    /// let b = value
    ///     .as_map()
    ///     .unwrap()
    ///     .iter()
    ///     .find(|(key, _)| key.as_str() == Some("b"))
    ///     .map(|(_, value)| value);
    ///
    /// assert_eq!(b.and_then(Value::as_u64), Some(2));
    /// # Ok::<_, Box<dyn core::error::Error>>(())
    /// ```
    #[inline]
    pub fn as_map(&self) -> Option<&[(Value<A>, Value<A>)]> {
        match &self.kind {
            ValueKind::Map(entries) => Some(entries.as_slice()),
            _ => None,
        }
    }

    /// Get a view of the value to pattern match over.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::value::{Any, Value};
    ///
    /// let value: Value = musli::json::from_str(r#"[1, "two", 3.5]"#)?;
    ///
    /// let Any::Sequence(items) = value.as_any() else {
    ///     panic!("expected a sequence");
    /// };
    ///
    /// for item in items {
    ///     match item.as_any() {
    ///         Any::Number(n) if n.is_float() => assert_eq!(n.as_f64(), Some(3.5)),
    ///         Any::Number(n) => assert_eq!(n.as_u64(), Some(1)),
    ///         Any::String(s) => assert_eq!(s, "two"),
    ///         _ => panic!("unexpected value"),
    ///     }
    /// }
    /// # Ok::<_, Box<dyn core::error::Error>>(())
    /// ```
    #[inline]
    pub fn as_any(&self) -> Any<'_, A> {
        match &self.kind {
            ValueKind::Empty => Any::Empty,
            ValueKind::Bool(b) => Any::Bool(*b),
            ValueKind::Char(c) => Any::Char(*c),
            ValueKind::Number(kind) => Any::Number(Number(*kind)),
            ValueKind::Bytes(bytes) => Any::Bytes(bytes.as_slice()),
            ValueKind::String(string) => Any::String(string.as_str()),
            ValueKind::Sequence(values) => Any::Sequence(values.as_slice()),
            ValueKind::Map(entries) => Any::Map(entries.as_slice()),
            ValueKind::Variant(variant) => Any::Variant(&variant.0, &variant.1),
            ValueKind::Option(option) => Any::Option(option.as_deref()),
        }
    }

    /// Construct a map out of entries in the given iterator.
    ///
    /// Note that "maps" in musli can contain duplicate keys, and unless two
    /// maps are constructed from exactly the same input data they are not
    /// guaranteed to be equal.
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// let alloc = Global::new();
    ///
    /// let a: Value<Global> = Value::new_map_in([
    ///     (Value::from(1u32), Value::from(2u32)),
    ///     (Value::from(1u32), Value::from(2u32))
    /// ], alloc)?;
    ///
    /// let b: Value<Global> = Value::new_map_in([
    ///     (Value::from(2u32), Value::from(1u32)),
    ///     (Value::from(2u32), Value::from(1u32))
    /// ], alloc)?;
    ///
    /// assert_ne!(a, b);
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::value::Value;
    ///
    /// let alloc = Global::new();
    ///
    /// let value: Value<Global> = Value::new_map_in([(Value::from(1u32), Value::from(2u32))], alloc)?;
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    pub fn new_map_in(
        iter: impl IntoIterator<Item = (Value<A>, Value<A>)>,
        alloc: A,
    ) -> Result<Self, AllocError> {
        let mut entries = Vec::new_in(alloc);

        let iter = iter.into_iter();
        let (low, _) = iter.size_hint();
        entries.reserve(low)?;

        for (key, value) in iter {
            entries.push((key, value))?;
        }

        Ok(Self::new(ValueKind::Map(entries)))
    }

    /// Construct a [`IntoValueDecoder`] implementation out of the current
    /// value.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::context;
    /// use musli::value;
    /// use musli::mode::Binary;
    ///
    /// let cx = context::new();
    /// let value = value::encode(42u32)?;
    /// let decoder = value.into_decoder::<0, _, Binary>(&cx);
    /// # Ok::<_, value::Error>(())
    /// ```
    #[inline]
    pub fn into_decoder<const OPT: Options, C, M>(self, cx: C) -> IntoValueDecoder<OPT, C, A, M>
    where
        C: Context,
    {
        IntoValueDecoder::new(cx, self)
    }

    /// Construct a [`AsValueDecoder`] implementation out of the current value.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::{context, value};
    /// use musli::mode::Binary;
    ///
    /// let cx = context::new();
    /// let value = value::encode(42u32)?;
    /// let decoder = value.as_decoder::<0, _, Binary>(&cx);
    /// # Ok::<_, value::Error>(())
    /// ```
    #[inline]
    pub fn as_decoder<const OPT: Options, C, M>(&self, cx: C) -> AsValueDecoder<'_, OPT, C, A, M>
    where
        C: Context,
    {
        AsValueDecoder::new(cx, self)
    }

    /// Get a decoder associated with a value.
    #[inline]
    pub(crate) fn decoder<const OPT: Options, C, M>(&self, cx: C) -> ValueDecoder<'_, OPT, C, A, M>
    where
        C: Context,
    {
        ValueDecoder::new(cx, self)
    }

    /// Get the type hint corresponding to the value.
    pub(crate) fn type_hint(&self) -> TypeHint {
        match &self.kind {
            ValueKind::Empty => TypeHint::Empty,
            ValueKind::Bool(..) => TypeHint::Bool,
            ValueKind::Char(..) => TypeHint::Char,
            ValueKind::Number(number) => TypeHint::Number(number.type_hint()),
            ValueKind::Bytes(bytes) => TypeHint::Bytes(SizeHint::exact(bytes.len())),
            ValueKind::String(string) => TypeHint::String(SizeHint::exact(string.len())),
            ValueKind::Sequence(sequence) => TypeHint::Sequence(SizeHint::exact(sequence.len())),
            ValueKind::Map(map) => TypeHint::Map(SizeHint::exact(map.len())),
            ValueKind::Variant(..) => TypeHint::Variant,
            ValueKind::Option(..) => TypeHint::Option,
        }
    }
}

/// Debug implementation for a value.
///
/// # Example
///
/// ```
/// use musli::alloc::Global;
/// use musli::value::Value;
///
/// let value: Value<Global> = Value::try_from(b"hello world")?;
/// assert_eq!(format!("{value:?}"), "\"hello world\"");
/// # Ok::<_, musli::alloc::AllocError>(())
/// ```
impl<A> fmt::Debug for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ValueKind::Empty => write!(f, "()"),
            ValueKind::Bool(value) => value.fmt(f),
            ValueKind::Char(value) => value.fmt(f),
            ValueKind::Number(value) => value.fmt(f),
            ValueKind::Bytes(value) => BStr::new(value).fmt(f),
            ValueKind::String(value) => value.fmt(f),
            ValueKind::Sequence(value) => value.fmt(f),
            ValueKind::Map(items) => {
                let mut map = f.debug_map();

                for (key, value) in items.iter() {
                    map.entry(key, value);
                }

                map.finish()
            }
            ValueKind::Variant(value) => {
                let (variant, data) = &**value;
                f.debug_struct("Variant")
                    .field("variant", variant)
                    .field("data", data)
                    .finish()
            }
            ValueKind::Option(value) => match value {
                Some(v) => f.debug_tuple("Some").field(v).finish(),
                None => f.debug_tuple("None").finish(),
            },
        }
    }
}

impl<A> PartialEq for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (&self.kind, &other.kind) {
            (ValueKind::Empty, ValueKind::Empty) => true,
            (ValueKind::Bool(lhs), ValueKind::Bool(rhs)) => lhs == rhs,
            (ValueKind::Char(lhs), ValueKind::Char(rhs)) => lhs == rhs,
            (ValueKind::Number(lhs), ValueKind::Number(rhs)) => lhs == rhs,
            (ValueKind::Bytes(lhs), ValueKind::Bytes(rhs)) => lhs == rhs,
            (ValueKind::String(lhs), ValueKind::String(rhs)) => lhs == rhs,
            (ValueKind::Sequence(lhs), ValueKind::Sequence(rhs)) => lhs == rhs,
            (ValueKind::Map(lhs), ValueKind::Map(rhs)) => lhs == rhs,
            (ValueKind::Variant(lhs), ValueKind::Variant(rhs)) => lhs == rhs,
            (ValueKind::Option(lhs), ValueKind::Option(rhs)) => lhs == rhs,
            _ => false,
        }
    }
}

impl<A> PartialOrd for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (&self.kind, &other.kind) {
            (ValueKind::Empty, ValueKind::Empty) => Some(Ordering::Equal),
            (ValueKind::Bool(lhs), ValueKind::Bool(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Char(lhs), ValueKind::Char(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Number(lhs), ValueKind::Number(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Bytes(lhs), ValueKind::Bytes(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::String(lhs), ValueKind::String(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Sequence(lhs), ValueKind::Sequence(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Map(lhs), ValueKind::Map(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Variant(lhs), ValueKind::Variant(rhs)) => lhs.partial_cmp(rhs),
            (ValueKind::Option(lhs), ValueKind::Option(rhs)) => lhs.partial_cmp(rhs),
            _ => None,
        }
    }
}

/// The kind of a value.
pub(crate) enum ValueKind<A>
where
    A: Allocator,
{
    /// The default empty value.
    Empty,
    /// A boolean value.
    Bool(bool),
    /// A character.
    Char(char),
    /// A number.
    Number(NumberKind),
    /// An array.
    Bytes(Vec<u8, A>),
    /// A string in a value.
    String(String<A>),
    /// A unit value.
    Sequence(Vec<Value<A>, A>),
    /// A pair stored in the value.
    Map(Vec<(Value<A>, Value<A>), A>),
    /// A variant pair. The first value identifies the variant, the second value
    /// contains the value of the variant.
    Variant(Box<(Value<A>, Value<A>), A>),
    /// An optional value.
    Option(Option<Box<Value<A>, A>>),
}

impl<A> Clone for ValueKind<A>
where
    A: GlobalAllocator,
{
    #[inline]
    fn clone(&self) -> Self {
        match self {
            ValueKind::Empty => ValueKind::Empty,
            ValueKind::Bool(b) => ValueKind::Bool(*b),
            ValueKind::Char(c) => ValueKind::Char(*c),
            ValueKind::Number(n) => ValueKind::Number(*n),
            ValueKind::Bytes(b) => ValueKind::Bytes(b.clone()),
            ValueKind::String(s) => ValueKind::String(s.clone()),
            ValueKind::Sequence(s) => ValueKind::Sequence(s.clone()),
            ValueKind::Map(m) => ValueKind::Map(m.clone()),
            ValueKind::Variant(v) => ValueKind::Variant(v.clone()),
            ValueKind::Option(o) => ValueKind::Option(o.clone()),
        }
    }
}

/// A dynamic number value.
///
/// This can represent any of the primitive number types in Rust. The exact
/// representation is preserved through the associated kind, while the value
/// itself is stored in a normalized form so that it can be converted to any
/// other number type on demand.
#[derive(Clone, Copy, PartialEq)]
#[non_exhaustive]
pub(crate) enum NumberKind {
    /// An integer. Signed integers are stored sign extended, so their value is
    /// recovered by casting the bits to an `i128`.
    Integer(IntegerKind, u128),
    /// A float. Every float is widened to an `f64`, which represents all of
    /// them exactly.
    Float(FloatKind, f64),
}

impl fmt::Debug for NumberKind {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NumberKind::Integer(kind, bits) if kind.is_signed() => (*bits as i128).fmt(f),
            NumberKind::Integer(_, bits) => bits.fmt(f),
            NumberKind::Float(FloatKind::F32, n) => (*n as f32).fmt(f),
            NumberKind::Float(_, n) => n.fmt(f),
        }
    }
}

impl PartialOrd for NumberKind {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (NumberKind::Integer(lhs, a), NumberKind::Integer(rhs, b)) => match lhs.cmp(rhs) {
                Ordering::Equal if lhs.is_signed() => (*a as i128).partial_cmp(&(*b as i128)),
                Ordering::Equal => a.partial_cmp(b),
                ordering => Some(ordering),
            },
            (NumberKind::Float(lhs, a), NumberKind::Float(rhs, b)) => match lhs.cmp(rhs) {
                Ordering::Equal => a.partial_cmp(b),
                ordering => Some(ordering),
            },
            (NumberKind::Integer(..), NumberKind::Float(..)) => Some(Ordering::Less),
            (NumberKind::Float(..), NumberKind::Integer(..)) => Some(Ordering::Greater),
        }
    }
}

impl<M> Encode<M> for NumberKind {
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        match self {
            NumberKind::Integer(IntegerKind::U8, n) => encoder.encode_u8(*n as u8),
            NumberKind::Integer(IntegerKind::U16, n) => encoder.encode_u16(*n as u16),
            NumberKind::Integer(IntegerKind::U32, n) => encoder.encode_u32(*n as u32),
            NumberKind::Integer(IntegerKind::U64, n) => encoder.encode_u64(*n as u64),
            NumberKind::Integer(IntegerKind::U128, n) => encoder.encode_u128(*n),
            NumberKind::Integer(IntegerKind::I8, n) => encoder.encode_i8(*n as i8),
            NumberKind::Integer(IntegerKind::I16, n) => encoder.encode_i16(*n as i16),
            NumberKind::Integer(IntegerKind::I32, n) => encoder.encode_i32(*n as i32),
            NumberKind::Integer(IntegerKind::I64, n) => encoder.encode_i64(*n as i64),
            NumberKind::Integer(IntegerKind::I128, n) => encoder.encode_i128(*n as i128),
            NumberKind::Float(FloatKind::F32, n) => encoder.encode_f32(*n as f32),
            NumberKind::Float(FloatKind::F64, n) => encoder.encode_f64(*n),
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

/// A borrowed view of a [`Value`], returned by [`Value::as_any`].
#[non_exhaustive]
pub enum Any<'a, A>
where
    A: Allocator,
{
    /// The empty value.
    Empty,
    /// A boolean.
    Bool(bool),
    /// A character.
    Char(char),
    /// A number.
    Number(Number),
    /// Bytes.
    Bytes(&'a [u8]),
    /// A string.
    String(&'a str),
    /// A sequence of values.
    Sequence(&'a [Value<A>]),
    /// The entries of a map, which may contain duplicate keys.
    Map(&'a [(Value<A>, Value<A>)]),
    /// A variant, as a tag and its value.
    Variant(&'a Value<A>, &'a Value<A>),
    /// An optional value.
    Option(Option<&'a Value<A>>),
}

/// A number stored in a [`Value`].
///
/// # Examples
///
/// ```
/// use musli::alloc::Global;
/// use musli::value::{Any, Value};
///
/// let Any::Number(n) = Value::<Global>::f32(1.5).as_any() else {
///     panic!("expected a number");
/// };
///
/// assert!(n.is_float());
/// assert_eq!(n.as_f64(), Some(1.5));
/// assert_eq!(n.as_i64(), None);
/// ```
#[derive(Clone, Copy, PartialEq)]
pub struct Number(NumberKind);

impl Number {
    /// Get the number as a signed 64-bit integer.
    ///
    /// Returns `None` for floats and for integers which do not fit in an
    /// `i64`.
    #[inline]
    pub fn as_i64(&self) -> Option<i64> {
        match self.0 {
            NumberKind::Integer(kind, bits) if kind.is_signed() => i64::try_from(bits as i128).ok(),
            NumberKind::Integer(_, bits) => i64::try_from(bits).ok(),
            NumberKind::Float(..) => None,
        }
    }

    /// Get the number as an unsigned 64-bit integer.
    ///
    /// Returns `None` for floats and for integers which do not fit in a
    /// `u64`.
    #[inline]
    pub fn as_u64(&self) -> Option<u64> {
        match self.0 {
            NumberKind::Integer(kind, bits) if kind.is_signed() => u64::try_from(bits as i128).ok(),
            NumberKind::Integer(_, bits) => u64::try_from(bits).ok(),
            NumberKind::Float(..) => None,
        }
    }

    /// Get the number as a 64-bit float.
    ///
    /// Integers are converted to the nearest `f64`, which rounds those whose
    /// magnitude is above 2^53.
    #[inline]
    pub fn as_f64(&self) -> Option<f64> {
        match self.0 {
            NumberKind::Float(_, value) => Some(value),
            NumberKind::Integer(kind, bits) if kind.is_signed() => Some(bits as i128 as f64),
            NumberKind::Integer(_, bits) => Some(bits as f64),
        }
    }

    /// Test if the number is a float.
    #[inline]
    pub fn is_float(&self) -> bool {
        matches!(self.0, NumberKind::Float(..))
    }
}

impl fmt::Debug for Number {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl NumberKind {
    /// Get the type hint for the number.
    pub(crate) fn type_hint(&self) -> NumberHint {
        match self {
            NumberKind::Integer(kind, _) => NumberHint::Integer(*kind),
            NumberKind::Float(kind, _) => NumberHint::Float(*kind),
        }
    }
}

/// Visitor decoding any [`Value`].
///
/// Decoding a value recurses once per level of nesting. Decoders bound this
/// through [`Context::enter_nesting`], which is called for every nested
/// container they decode.
///
/// The decoded value is allocated in `B`, which is not necessarily the
/// allocator of the decoder.
#[derive(Clone, Copy)]
struct AnyVisitor<B> {
    alloc: B,
}

#[crate::trait_defaults(crate)]
impl<'de, C, B> Visitor<'de, C> for AnyVisitor<B>
where
    C: Context,
    B: Allocator,
{
    type Ok = Value<B>;
    type String = StringVisitor<B>;
    type Bytes = BytesVisitor<B>;

    #[inline]
    fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "value that can be decoded into dynamic container")
    }

    #[inline]
    fn visit_empty(self, _: C) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Empty))
    }

    #[inline]
    fn visit_bool(self, _: C, value: bool) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Bool(value)))
    }

    #[inline]
    fn visit_char(self, _: C, value: char) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Char(value)))
    }

    #[inline]
    fn visit_u8(self, _: C, value: u8) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::U8,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_u16(self, _: C, value: u16) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::U16,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_u32(self, _: C, value: u32) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::U32,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_u64(self, _: C, value: u64) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::U64,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_u128(self, _: C, value: u128) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::U128,
            value,
        ))))
    }

    #[inline]
    fn visit_i8(self, _: C, value: i8) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::I8,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_i16(self, _: C, value: i16) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::I16,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_i32(self, _: C, value: i32) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::I32,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_i64(self, _: C, value: i64) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::I64,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_i128(self, _: C, value: i128) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::I128,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_usize(self, _: C, value: usize) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::USIZE,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_isize(self, _: C, value: isize) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Integer(
            IntegerKind::ISIZE,
            value as u128,
        ))))
    }

    #[inline]
    fn visit_f32(self, _: C, value: f32) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Float(
            FloatKind::F32,
            value as f64,
        ))))
    }

    #[inline]
    fn visit_f64(self, _: C, value: f64) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Number(NumberKind::Float(
            FloatKind::F64,
            value,
        ))))
    }

    #[inline]
    fn visit_none(self, _: C) -> Result<Self::Ok, Self::Error> {
        Ok(Value::new(ValueKind::Option(None)))
    }

    #[inline]
    fn visit_some<D>(self, decoder: D) -> Result<Self::Ok, Self::Error>
    where
        D: Decoder<'de, Cx = C, Error = C::Error, Allocator = C::Allocator>,
    {
        let cx = decoder.cx();
        let value = decoder.decode_any(self)?;
        let value = Box::new_in(value, self.alloc).map_err(cx.map())?;
        Ok(Value::new(ValueKind::Option(Some(value))))
    }

    #[inline]
    fn visit_sequence<D>(self, seq: &mut D) -> Result<Self::Ok, Self::Error>
    where
        D: ?Sized + SequenceDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let cx = seq.cx();

        let size = cautious::<Value<B>>(seq.size_hint());
        let mut out = Vec::with_capacity_in(size, self.alloc).map_err(cx.map())?;

        while let Some(item) = seq.try_decode_next()? {
            let item = item.decode_any(self)?;
            out.push(item).map_err(cx.map())?;
        }

        Ok(Value::new(ValueKind::Sequence(out)))
    }

    #[inline]
    fn visit_map<D>(self, map: &mut D) -> Result<Self::Ok, D::Error>
    where
        D: ?Sized + MapDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let cx = map.cx();

        let size = cautious::<(Value<B>, Value<B>)>(map.size_hint());
        let mut out = Vec::with_capacity_in(size, self.alloc).map_err(cx.map())?;

        while let Some(mut entry) = map.decode_entry()? {
            let first = entry.decode_key()?.decode_any(self)?;
            let second = entry.decode_value()?.decode_any(self)?;
            out.push((first, second)).map_err(cx.map())?;
        }

        Ok(Value::new(ValueKind::Map(out)))
    }

    #[inline]
    fn visit_bytes(self, _: C, _: SizeHint) -> Result<Self::Bytes, Self::Error> {
        Ok(BytesVisitor { alloc: self.alloc })
    }

    #[inline]
    fn visit_string(self, _: C, _: SizeHint) -> Result<Self::String, Self::Error> {
        Ok(StringVisitor { alloc: self.alloc })
    }

    #[inline]
    fn visit_variant<D>(self, variant: &mut D) -> Result<Self::Ok, Self::Error>
    where
        D: ?Sized + VariantDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
    {
        let first = variant.decode_tag()?.decode_any(self)?;
        let second = variant.decode_value()?.decode_any(self)?;
        let value = Box::new_in((first, second), self.alloc).map_err(variant.cx().map())?;
        Ok(Value::new(ValueKind::Variant(value)))
    }
}

/// Decode a value allocated in `B` using a decoder with the allocator `A`.
///
/// This is implemented for any `B` which can be obtained from `A` through
/// [`FromAllocator`]. So a [`Value`] can always be decoded into the allocator
/// of the decoder, and a `Value<Global>` can be decoded by a decoder using any
/// allocator.
impl<'de, M, A, B> Decode<'de, M, A> for Value<B>
where
    A: Allocator,
    B: Allocator + FromAllocator<A>,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        let alloc = B::from_allocator(decoder.cx().alloc());
        decoder.decode_any(AnyVisitor { alloc })
    }
}

/// [`FieldsBuilder`] for [`Value`].
///
/// [`FieldsBuilder`]: crate::de::FieldsBuilder
pub struct ValueFieldsBuilder<A>
where
    A: Allocator,
{
    entries: Vec<(Value<A>, Value<A>), A>,
    alloc: A,
}

impl<'de, M, A, B> crate::de::FieldsBuilder<'de, M, A> for ValueFieldsBuilder<B>
where
    M: 'static,
    A: Allocator,
    B: Allocator,
{
    type Output = Value<B>;
    type Field = Value<B>;

    #[inline]
    fn match_key<E>(&mut self, entry: &mut E) -> Result<Option<Self::Field>, E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        let key = entry
            .decode_key()?
            .with_mode::<M>()
            .decode_any(AnyVisitor { alloc: self.alloc })?;
        Ok(Some(key))
    }

    #[inline]
    fn decode_field<E>(&mut self, key: Self::Field, entry: E) -> Result<(), E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        let cx = entry.cx();
        let value = entry
            .decode_value()?
            .with_mode::<M>()
            .decode_any(AnyVisitor { alloc: self.alloc })?;
        self.entries.push((key, value)).map_err(cx.map())?;
        Ok(())
    }

    #[inline]
    fn finish<C>(self, _: C) -> Result<Self::Output, C::Error>
    where
        C: Context<Allocator = A>,
    {
        Ok(Value::new(ValueKind::Map(self.entries)))
    }
}

impl<'de, M, A, B> crate::de::DecodeFields<'de, M, A> for Value<B>
where
    M: 'static,
    A: Allocator,
    B: Allocator + FromAllocator<A>,
{
    const IS_INCREMENTAL: bool = true;
    const IS_CATCH_ALL: bool = true;
    const MATCHES_STR: bool = false;
    const MATCHES_USIZE: bool = false;

    type Builder = ValueFieldsBuilder<B>;

    #[inline]
    fn build_fields<C>(cx: C, hint: SizeHint) -> Result<Self::Builder, C::Error>
    where
        C: Context<Allocator = A>,
    {
        let alloc = B::from_allocator(cx.alloc());
        let size = cautious::<(Value<B>, Value<B>)>(hint);
        let entries = Vec::with_capacity_in(size, alloc).map_err(cx.map())?;
        Ok(ValueFieldsBuilder { entries, alloc })
    }
}

struct BytesVisitor<B> {
    alloc: B,
}

#[crate::trait_defaults(crate)]
impl<C, B> UnsizedVisitor<'_, C, [u8]> for BytesVisitor<B>
where
    C: Context,
    B: Allocator,
{
    type Ok = Value<B>;

    #[inline]
    fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "bytes")
    }

    #[inline]
    fn visit_ref(self, cx: C, b: &[u8]) -> Result<Self::Ok, Self::Error> {
        let mut bytes = Vec::with_capacity_in(b.len(), self.alloc).map_err(cx.map())?;
        bytes.extend_from_slice(b).map_err(cx.map())?;
        Ok(Value::new(ValueKind::Bytes(bytes)))
    }
}

struct StringVisitor<B> {
    alloc: B,
}

#[crate::trait_defaults(crate)]
impl<C, B> UnsizedVisitor<'_, C, str> for StringVisitor<B>
where
    C: Context,
    B: Allocator,
{
    type Ok = Value<B>;

    #[inline]
    fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "string")
    }

    #[inline]
    fn visit_ref(self, cx: C, s: &str) -> Result<Self::Ok, Self::Error> {
        let mut string = String::new_in(self.alloc);
        string.push_str(s).map_err(cx.map())?;
        Ok(Value::new(ValueKind::String(string)))
    }
}

impl<M, C> Encode<M> for Value<C>
where
    C: Allocator,
{
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        match &self.kind {
            ValueKind::Empty => encoder.encode_empty(),
            ValueKind::Bool(b) => encoder.encode_bool(*b),
            ValueKind::Char(c) => encoder.encode_char(*c),
            ValueKind::Number(n) => encoder.encode(n),
            ValueKind::Bytes(bytes) => encoder.encode_bytes(bytes),
            ValueKind::String(string) => encoder.encode_string(string),
            ValueKind::Sequence(values) => encoder.encode_sequence_fn(values.len(), |sequence| {
                for value in values.iter() {
                    sequence.encode_next()?.encode(value)?;
                }

                Ok(())
            }),
            ValueKind::Map(values) => {
                let hint = values.len();

                encoder.encode_map_fn(hint, |map| {
                    for (first, second) in values.iter() {
                        map.insert_entry(first, second)?;
                    }

                    Ok(())
                })
            }
            ValueKind::Variant(variant) => {
                let (tag, variant) = &**variant;
                let encoder = encoder.encode_variant()?;
                encoder.insert_variant(tag, variant)
            }
            ValueKind::Option(option) => match option {
                Some(value) => encoder.encode_some()?.encode(&**value),
                None => encoder.encode_none(),
            },
        }
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        match &self.kind {
            ValueKind::Map(values) => Some(values.len()),
            ValueKind::Option(Some(value)) => <Self as Encode<M>>::size_hint(value),
            ValueKind::Option(None) => Some(0),
            _ => None,
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

/// Value's [`AsDecoder`] implementation.
pub struct IntoValueDecoder<const OPT: Options, C, A, M>
where
    C: Context,
    A: Allocator,
    M: 'static,
{
    cx: C,
    value: Value<A>,
    _marker: PhantomData<M>,
}

impl<const OPT: Options, C, A, M> IntoValueDecoder<OPT, C, A, M>
where
    C: Context,
    A: Allocator,
    M: 'static,
{
    /// Construct a new buffered value decoder.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::{Allocator, Context};
    /// use musli::options::{self, Options};
    /// use musli::value::{Value, IntoValueDecoder};
    /// use musli::alloc::Global;
    ///
    /// const OPTIONS: Options = options::new().build();
    ///
    /// let alloc = Global::new();
    /// let cx = musli::context::new();
    /// let value: Value<Global> = Value::from(());
    /// let decoder = IntoValueDecoder::<OPTIONS, _, _, ()>::new(&cx, value);
    /// ```
    #[inline]
    pub fn new(cx: C, value: Value<A>) -> Self {
        Self {
            cx,
            value,
            _marker: PhantomData,
        }
    }
}

#[crate::trait_defaults(crate)]
impl<const OPT: Options, C, A, M> AsDecoder for IntoValueDecoder<OPT, C, A, M>
where
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type Decoder<'this>
        = ValueDecoder<'this, OPT, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn as_decoder(&self) -> Result<Self::Decoder<'_>, Self::Error> {
        Ok(self.value.decoder(self.cx))
    }
}

/// Value's [`AsDecoder`] implementation.
pub struct AsValueDecoder<'de, const OPT: Options, C, A, M>
where
    C: Context,
    A: Allocator,
    M: 'static,
{
    cx: C,
    value: &'de Value<A>,
    map_key: bool,
    _marker: PhantomData<M>,
}

impl<'de, const OPT: Options, C, A, M> AsValueDecoder<'de, OPT, C, A, M>
where
    C: Context,
    A: Allocator,
    M: 'static,
{
    /// Construct a new buffered value decoder.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::{Allocator, Context};
    /// use musli::options::{self, Options};
    /// use musli::value::{Value, AsValueDecoder};
    /// use musli::alloc::Global;
    ///
    /// const OPTIONS: Options = options::new().build();
    ///
    /// let alloc = Global::new();
    /// let cx = musli::context::new();
    /// let value: Value<Global> = Value::from(());
    /// let decoder = AsValueDecoder::<OPTIONS, _, _, ()>::new(&cx, &value);
    /// ```
    #[inline]
    pub fn new(cx: C, value: &'de Value<A>) -> Self {
        Self::with_map_key(cx, value, false)
    }

    #[inline]
    pub(super) fn with_map_key(cx: C, value: &'de Value<A>, map_key: bool) -> Self {
        Self {
            cx,
            value,
            map_key,
            _marker: PhantomData,
        }
    }
}

#[crate::trait_defaults(crate)]
impl<const OPT: Options, C, A, M> AsDecoder for AsValueDecoder<'_, OPT, C, A, M>
where
    C: Context,
    A: Allocator,
    M: 'static,
{
    type Cx = C;
    type Error = C::Error;
    type Allocator = C::Allocator;
    type Mode = M;
    type Decoder<'this>
        = ValueDecoder<'this, OPT, C, A, M>
    where
        Self: 'this;

    #[inline]
    fn as_decoder(&self) -> Result<Self::Decoder<'_>, Self::Error> {
        if self.map_key {
            Ok(ValueDecoder::with_map_key(self.cx, self.value))
        } else {
            Ok(ValueDecoder::new(self.cx, self.value))
        }
    }
}

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[allow(clippy::try_from_instead_of_from_str)]
impl<A> TryFrom<&str> for Value<A>
where
    A: GlobalAllocator,
{
    type Error = AllocError;

    #[inline]
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let mut string = String::new_in(A::new());
        string.push_str(value)?;
        Ok(Value::new(ValueKind::String(string)))
    }
}

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
impl<A> From<rust_alloc::string::String> for Value<A>
where
    A: GlobalAllocator,
{
    #[inline]
    fn from(value: rust_alloc::string::String) -> Self {
        Value::new(ValueKind::String(String::from(value)))
    }
}

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
impl<A> From<rust_alloc::vec::Vec<Value<A>>> for Value<A>
where
    A: GlobalAllocator,
{
    #[inline]
    fn from(value: rust_alloc::vec::Vec<Value<A>>) -> Self {
        Value::new(ValueKind::Sequence(Vec::from(value)))
    }
}

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
impl<A> TryFrom<&[u8]> for Value<A>
where
    A: GlobalAllocator,
{
    type Error = AllocError;

    #[inline]
    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        let mut string = Vec::new_in(A::new());
        string.extend_from_slice(value)?;
        Ok(Value::new(ValueKind::Bytes(string)))
    }
}

/// Construct a value from a reference to a byte array using a global allocator.
///
/// # Examples
///
/// ```
/// use musli::alloc::Global;
/// use musli::value::Value;
///
/// let value: Value<Global> = Value::try_from(&[1, 2, 3, 4])?;
/// # Ok::<_, musli::alloc::AllocError>(())
/// ```
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
impl<const N: usize, A> TryFrom<&[u8; N]> for Value<A>
where
    A: GlobalAllocator,
{
    type Error = AllocError;

    #[inline]
    fn try_from(value: &[u8; N]) -> Result<Self, Self::Error> {
        Self::try_from(&value[..])
    }
}

/// Construct a value from a byte array using a global allocator.
///
/// # Examples
///
/// ```
/// use musli::alloc::Global;
/// use musli::value::Value;
///
/// let value: Value<Global> = Value::try_from([1, 2, 3, 4])?;
/// # Ok::<_, musli::alloc::AllocError>(())
/// ```
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
impl<const N: usize, A> TryFrom<[u8; N]> for Value<A>
where
    A: GlobalAllocator,
{
    type Error = AllocError;

    #[inline]
    fn try_from(value: [u8; N]) -> Result<Self, Self::Error> {
        Self::try_from(&value[..])
    }
}

/// Construct a value from a unit type.
///
/// # Examples
///
/// ```
/// use musli::value::Value;
/// use musli::alloc::Global;
///
/// let unit: Value<Global> = Value::from(());
/// let number: Value<Global> = Value::from(42u32);
///
/// assert_eq!(unit, unit);
/// assert_ne!(unit, number);
/// ```
impl<A> From<()> for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn from((): ()) -> Self {
        Value::new(ValueKind::Empty)
    }
}

/// Default implementation for [`Value`] is the empty type.
///
/// # Examples
///
/// ```
/// use musli::value::Value;
/// use musli::alloc::Global;
///
/// let value = Value::<Global>::default();
/// assert!(value.is_empty());
/// let value2 = value.clone();
/// assert_eq!(value, value2);
///
/// let value = Value::<Global>::try_from("hello world")?;
/// let value2 = value.clone();
/// assert_eq!(value, value2);
/// # Ok::<_, musli::alloc::AllocError>(())
/// ```
impl<A> Clone for Value<A>
where
    A: GlobalAllocator,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            kind: self.kind.clone(),
        }
    }
}

/// Default implementation for [`Value`] is the empty type.
///
/// # Examples
///
/// ```
/// use musli::value::Value;
/// use musli::alloc::Global;
///
/// let value = Value::<Global>::default();
/// assert!(value.is_empty());
/// ```
impl<A> Default for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn default() -> Self {
        Self::new(ValueKind::Empty)
    }
}

/// Convert from a boolean value.
///
/// # Examples
///
/// ```
/// use musli::value::Value;
/// use musli::alloc::Global;
///
/// let value = Value::<Global>::from(true);
/// assert!(value.is_bool());
/// ```
impl<A> From<bool> for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn from(value: bool) -> Self {
        Value::new(ValueKind::Bool(value))
    }
}

/// Convert from a character.
///
/// # Examples
///
/// ```
/// use musli::value::Value;
/// use musli::alloc::Global;
///
/// let value = Value::<Global>::from('a');
/// assert!(value.is_char());
/// ```
impl<A> From<char> for Value<A>
where
    A: Allocator,
{
    #[inline]
    fn from(value: char) -> Self {
        Value::new(ValueKind::Char(value))
    }
}

macro_rules! number_from {
    ($($ty:ty => $variant:ident($kind:path) as $as:ty, $example:expr, $min:expr, $max:expr, $test:ident),* $(,)?) => {
        $(
            /// Convert from a primitive number.
            ///
            /// # Examples
            ///
            /// ```
            /// use musli::value::Value;
            /// use musli::alloc::Global;
            ///
            #[doc = concat!(" let value: ", stringify!($ty), " = ", stringify!($example), ";")]
            /// let value = Value::<Global>::from(value);
            #[doc = concat!(" assert!(value.", stringify!($test), "());")]
            ///
            #[doc = concat!(" let value: ", stringify!($ty), " = ", stringify!($min), ";")]
            /// let min = Value::<Global>::from(value);
            #[doc = concat!(" assert!(min.", stringify!($test), "());")]
            ///
            #[doc = concat!(" let value: ", stringify!($ty), " = ", stringify!($max), ";")]
            /// let max = Value::<Global>::from(value);
            #[doc = concat!(" assert!(max.", stringify!($test), "());")]
            ///
            /// assert_eq!(value, value);
            /// assert_ne!(min, max);
            /// ```
            impl<A> From<$ty> for Value<A>
            where
                A: Allocator,
            {
                #[inline]
                fn from(value: $ty) -> Self {
                    Value::new(ValueKind::Number(NumberKind::$variant($kind, value as $as)))
                }
            }
        )*
    };
}

number_from! {
    i8 => Integer(IntegerKind::I8) as u128, 42, i8::MAX, i8::MIN, is_i8,
    i16 => Integer(IntegerKind::I16) as u128, 42, i16::MAX, i16::MIN, is_i16,
    i32 => Integer(IntegerKind::I32) as u128, 42, i32::MAX, i32::MIN, is_i32,
    i64 => Integer(IntegerKind::I64) as u128, 42, i64::MAX, i64::MIN, is_i64,
    i128 => Integer(IntegerKind::I128) as u128, 42, i128::MAX, i128::MIN, is_i128,
    isize => Integer(IntegerKind::ISIZE) as u128, 42, isize::MAX, isize::MIN, is_isize,
    u8 => Integer(IntegerKind::U8) as u128, 42, u8::MAX, u8::MIN, is_u8,
    u16 => Integer(IntegerKind::U16) as u128, 42, u16::MAX, u16::MIN, is_u16,
    u32 => Integer(IntegerKind::U32) as u128, 42, u32::MAX, u32::MIN, is_u32,
    u64 => Integer(IntegerKind::U64) as u128, 42, u64::MAX, u64::MIN, is_u64,
    u128 => Integer(IntegerKind::U128) as u128, 42, u128::MAX, u128::MIN, is_u128,
    usize => Integer(IntegerKind::USIZE) as u128, 42, usize::MAX, usize::MIN, is_usize,
    f32 => Float(FloatKind::F32) as f64, 42.42, 0.42, 100000.42, is_f32,
    f64 => Float(FloatKind::F64) as f64, 42.42, 0.42, 100000.42, is_f64,
}

#[repr(transparent)]
struct BStr([u8]);

impl BStr {
    fn new(bytes: &[u8]) -> &Self {
        unsafe { &*(bytes as *const [u8] as *const Self) }
    }
}

impl fmt::Debug for BStr {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;

        for chunk in self.0.utf8_chunks() {
            f.write_str(chunk.valid())?;

            for b in chunk.invalid() {
                write!(f, "\\x{:02x}", b)?;
            }
        }

        f.write_char('"')?;
        Ok(())
    }
}
