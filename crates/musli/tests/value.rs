use core::fmt::Debug;

use anyhow::Result;
use musli::alloc::Allocator;
use musli::alloc::Global;
use musli::de::{
    AsDecoder, Decoder, EntriesDecoder, EntryDecoder, MapDecoder, SequenceDecoder, VariantDecoder,
};
use musli::json;
use musli::mode::Text;
use musli::value::{self, Value};
use musli::{Context, Decode, Encode};

#[derive(Decode, Encode)]
struct Struct {
    #[musli(default, skip_encoding_if = Option::is_none)]
    field: Option<u32>,
}

/// We want to assert that an option type can be decode from a plain unknown value.
#[test]
fn option() -> Result<()> {
    let value: Value<Global> = json::from_str(r#"{"field":null}"#)?;
    let st: Struct = value::decode_text(&value)?;
    assert_eq!(st.field, None);

    let value: Value<Global> = json::from_str(r#"{"field":42}"#)?;
    let st: Struct = value::decode_text(&value)?;
    assert_eq!(st.field, Some(42));

    let value: Value<Global> = json::from_str(r#"{}"#)?;
    let st: Struct = value::decode_text(&value)?;
    assert_eq!(st.field, None);
    Ok(())
}

/// Numbers are implicitly converted when decoded out of a value.
#[test]
fn number_coercion() -> Result<()> {
    let value = Value::<Global>::from(42u8);
    assert_eq!(value::decode::<u64>(&value)?, 42u64);
    assert_eq!(value::decode::<i32>(&value)?, 42i32);
    assert_eq!(value::decode::<f32>(&value)?, 42.0f32);

    let value = Value::<Global>::from(-1i64);
    assert_eq!(value::decode::<i8>(&value)?, -1i8);
    assert_eq!(value::decode::<f64>(&value)?, -1.0f64);
    assert!(value::decode::<u32>(&value).is_err());

    let value = Value::<Global>::from(3.5f32);
    assert_eq!(value::decode::<f64>(&value)?, 3.5f64);
    assert_eq!(value::decode::<u32>(&value)?, 3u32);

    let value = Value::<Global>::from(u128::MAX);
    assert_eq!(value::decode::<u128>(&value)?, u128::MAX);
    assert!(value::decode::<i128>(&value).is_err());

    let value = Value::<Global>::from(i128::MIN);
    assert_eq!(value::decode::<i128>(&value)?, i128::MIN);
    Ok(())
}

/// Floats which do not fit in the target integer type are rejected rather than
/// silently saturating.
#[test]
fn float_to_integer_coercion() -> Result<()> {
    // Truncation towards zero is fine as long as the result is in range.
    assert_eq!(value::decode::<i32>(&Value::<Global>::from(-3.5f64))?, -3);
    assert_eq!(value::decode::<u8>(&Value::<Global>::from(255.9f64))?, 255);
    assert_eq!(
        value::decode::<u64>(&Value::<Global>::from(9.007199254740992e15f64))?,
        9007199254740992
    );

    // Out of range in either direction.
    assert!(value::decode::<u8>(&Value::<Global>::from(1e30f64)).is_err());
    assert!(value::decode::<u64>(&Value::<Global>::from(1e30f64)).is_err());
    assert!(value::decode::<u32>(&Value::<Global>::from(-1.0f64)).is_err());
    assert!(value::decode::<i8>(&Value::<Global>::from(128.0f64)).is_err());
    assert!(value::decode::<u64>(&Value::<Global>::from(1.8446744073709552e19f64)).is_err());

    // Non-finite values are never integers.
    assert!(value::decode::<u8>(&Value::<Global>::from(f64::NAN)).is_err());
    assert!(value::decode::<i32>(&Value::<Global>::from(f64::INFINITY)).is_err());
    assert!(value::decode::<i32>(&Value::<Global>::from(f64::NEG_INFINITY)).is_err());
    Ok(())
}

/// A JSON document with numerical map keys must decode the same whether or not
/// it is routed through a [`Value`], since object keys are always strings.
#[test]
fn numeric_map_keys() -> Result<()> {
    use std::collections::BTreeMap;

    for (input, expected) in [
        (r#"{}"#, BTreeMap::new()),
        (r#"{"1":2}"#, BTreeMap::from([(1u32, 2u32)])),
        (
            r#"{"0":1,"4294967295":2}"#,
            BTreeMap::from([(0u32, 1u32), (u32::MAX, 2u32)]),
        ),
    ] {
        assert_eq!(json::from_str::<BTreeMap<u32, u32>>(input)?, expected);

        let value: Value<Global> = json::from_str(input)?;
        assert_eq!(value::decode_text::<BTreeMap<u32, u32>>(&value)?, expected);
    }

    // Signed and wide keys.
    let expected = BTreeMap::from([(i64::MIN, 1u32), (-1i64, 2u32)]);
    let value: Value<Global> = json::from_str(&json::to_string(&expected)?)?;
    assert_eq!(value::decode_text::<BTreeMap<i64, u32>>(&value)?, expected);

    let expected = BTreeMap::from([(u128::MAX, 1u32)]);
    let value: Value<Global> = json::from_str(&json::to_string(&expected)?)?;
    assert_eq!(value::decode_text::<BTreeMap<u128, u32>>(&value)?, expected);

    // Binary mode does not coerce string keys into numbers.
    let value: Value<Global> = json::from_str(r#"{"1":2}"#)?;
    assert!(value::decode::<BTreeMap<u32, u32>>(&value).is_err());
    Ok(())
}

/// The exact number representation is preserved.
#[test]
fn number_representation() -> Result<()> {
    let value: Value<Global> = value::encode(-3i16)?;
    assert!(value.is_i16());
    assert_eq!(format!("{value:?}"), "-3");

    let value: Value<Global> = value::encode(1.5f32)?;
    assert!(value.is_f32());
    assert_eq!(format!("{value:?}"), "1.5");
    Ok(())
}

/// A `usize` and an `isize` use the platform specific representation.
#[test]
fn platform_sized_integers() -> Result<()> {
    let value: Value<Global> = value::encode(42usize)?;
    assert!(value.is_usize());
    #[cfg(target_pointer_width = "32")]
    assert_eq!(value, Value::from(42u32));
    #[cfg(target_pointer_width = "64")]
    assert_eq!(value, Value::from(42u64));

    let value: Value<Global> = value::encode(-42isize)?;
    assert!(value.is_isize());
    #[cfg(target_pointer_width = "32")]
    assert_eq!(value, Value::from(-42i32));
    #[cfg(target_pointer_width = "64")]
    assert_eq!(value, Value::from(-42i64));
    Ok(())
}

#[derive(Debug, PartialEq, Decode, Encode)]
enum Enum {
    Unit,
    Tuple(u32, String),
    Struct { a: u32, b: String },
}

/// A value decoded from JSON stores an externally tagged variant as a map with
/// a single entry, which must still decode as a variant.
#[test]
fn json_enum() -> Result<()> {
    for expected in [
        Enum::Unit,
        Enum::Tuple(42, String::from("hello")),
        Enum::Struct {
            a: 42,
            b: String::from("hello"),
        },
    ] {
        let json = json::to_string(&expected)?;
        let value: Value<Global> = json::from_str(&json)?;
        let actual: Enum = value::decode_text(&value)?;
        assert_eq!(actual, expected, "{json}");
    }

    Ok(())
}

/// Maps which do not have exactly one entry are not variants.
#[test]
fn json_enum_malformed() -> Result<()> {
    for json in [
        r#"{}"#,
        r#"{"Unit":{},"Unit":{}}"#,
        r#"{"Unit":{},"Struct":{"a":42,"b":"hello"}}"#,
        r#"[]"#,
        r#"42"#,
    ] {
        let value: Value<Global> = json::from_str(json)?;
        assert!(value::decode_text::<Enum>(&value).is_err(), "{json}");
    }

    let value: Value<Global> = json::from_str(r#"{"Missing":{}}"#)?;
    assert!(value::decode_text::<Enum>(&value).is_err());

    let value: Value<Global> = json::from_str(r#"{"Struct":{"a":"wrong"}}"#)?;
    assert!(value::decode_text::<Enum>(&value).is_err());
    Ok(())
}

/// Decodes a `T` by buffering it first, which for JSON goes through a
/// value.
#[derive(Debug, PartialEq)]
struct Buffered<T>(T);

impl<'de, T, A> Decode<'de, Text, A> for Buffered<T>
where
    A: Allocator,
    T: for<'a> Decode<'a, Text, A>,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = Text, Allocator = A>,
    {
        let buffer = decoder.decode_buffer()?;
        Ok(Buffered(buffer.as_decoder()?.decode()?))
    }
}

/// A buffered JSON enum is decoded through a value.
#[test]
fn json_enum_buffered() -> Result<()> {
    let expected = Enum::Struct {
        a: 42,
        b: String::from("hello"),
    };

    let json = json::to_string(&expected)?;
    let Buffered(actual) = json::from_str::<Buffered<Enum>>(&json)?;
    assert_eq!(actual, expected);
    Ok(())
}

/// Empty values are values like any other.
#[test]
fn empty_values() -> Result<()> {
    macro_rules! roundtrip {
        ($ty:ty, $value:expr) => {{
            let expected: $ty = $value;
            assert_eq!(value::decode::<$ty>(&value::encode(&expected)?)?, expected);
            assert_eq!(
                value::decode_text::<$ty>(&value::encode_text(&expected)?)?,
                expected
            );
        }};
    }

    roundtrip!((), ());
    roundtrip!(Vec<()>, vec![(), (), ()]);
    roundtrip!(Option<()>, Some(()));
    roundtrip!(Option<()>, None);
    roundtrip!(Option<Option<()>>, Some(None));
    roundtrip!(Vec<Option<()>>, vec![Some(()), None, Some(())]);
    roundtrip!(((), u32, ()), ((), 42, ()));
    roundtrip!(Vec<((), u32)>, vec![((), 1), ((), 2)]);
    Ok(())
}

/// Assert that a JSON document decodes to the same thing directly, through a
/// [`Value`], and through a buffer.
#[track_caller]
fn assert_json<T>(json: &str, expected: T)
where
    T: Debug + PartialEq + for<'de> Decode<'de, Text, Global>,
{
    assert_eq!(json::from_str::<T>(json).unwrap(), expected, "{json}");

    let value: Value<Global> = json::from_str(json).unwrap();
    assert_eq!(value::decode_text::<T>(&value).unwrap(), expected, "{json}");

    let Buffered(actual) = json::from_str::<Buffered<T>>(json).unwrap();
    assert_eq!(actual, expected, "{json}");
}

/// Assert that a JSON document is rejected directly, through a [`Value`], and
/// through a buffer.
#[track_caller]
fn assert_json_err<T>(json: &str)
where
    T: Debug + for<'de> Decode<'de, Text, Global>,
{
    assert!(json::from_str::<T>(json).is_err(), "{json}");

    let value: Value<Global> = json::from_str(json).unwrap();
    assert!(value::decode_text::<T>(&value).is_err(), "{json}");
    assert!(json::from_str::<Buffered<T>>(json).is_err(), "{json}");
}

#[test]
fn json_chars() {
    use std::collections::BTreeMap;

    assert_json(r#""a""#, 'a');
    assert_json(r#""\u00e9""#, 'é');
    assert_json(r#"["a","😀"]"#, vec!['a', '😀']);
    assert_json(r#"{"a":1}"#, BTreeMap::from([('a', 1u32)]));

    assert_json_err::<char>(r#""""#);
    assert_json_err::<char>(r#""ab""#);
    assert_json_err::<char>("1");

    // Only textual formats use strings for characters.
    let value: Value<Global> = json::from_str(r#""a""#).unwrap();
    assert!(value::decode::<char>(&value).is_err());
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Bytes {
    #[musli(bytes)]
    bytes: Vec<u8>,
    #[musli(bytes)]
    array: [u8; 4],
}

#[test]
fn json_bytes() {
    let expected = Bytes {
        bytes: vec![0, 127, 255],
        array: [1, 2, 3, 4],
    };

    assert_json(&json::to_string(&expected).unwrap(), expected);

    assert_json(
        r#"{"bytes":[],"array":[1,2,3,4]}"#,
        Bytes {
            bytes: vec![],
            array: [1, 2, 3, 4],
        },
    );

    assert_json_err::<Bytes>(r#"{"bytes":[256],"array":[1,2,3,4]}"#);
    assert_json_err::<Bytes>(r#"{"bytes":["a"],"array":[1,2,3,4]}"#);
    assert_json_err::<Bytes>(r#"{"bytes":[],"array":[1,2,3]}"#);
    assert_json_err::<Bytes>(r#"{"bytes":[],"array":[1,2,3,4,5]}"#);
    assert_json_err::<Bytes>(r#"{"bytes":"a","array":[1,2,3,4]}"#);

    // Only textual formats use sequences for bytes.
    let value: Value<Global> = json::from_str(r#"{"bytes":[1],"array":[1,2,3,4]}"#).unwrap();
    assert!(value::decode::<Bytes>(&value).is_err());
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Inner {
    a: u8,
    b: String,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Packed {
    number: i32,
    float: f64,
    c: char,
    string: String,
    list: Vec<u32>,
    map: std::collections::BTreeMap<u32, bool>,
    variant: Enum,
    inner: Inner,
    #[musli(bytes)]
    bytes: Vec<u8>,
    unit: (),
    option: Option<u32>,
    #[musli(default)]
    last: u32,
}

/// Exercises the decoders which are used inside of a pack without going through
/// [`Decoder::decode`] first.
#[derive(Debug, PartialEq)]
struct Direct {
    string: String,
    list: Vec<u32>,
    map: Vec<(u32, u32)>,
    variant: (String, u32),
    pack: (u8, u8),
    cloned: (u32, u32),
    some: Option<u32>,
    rest: usize,
}

impl<'de, M, A> Decode<'de, M, A> for Direct
where
    M: 'static,
    A: Allocator,
    u8: Decode<'de, M, A>,
    u32: Decode<'de, M, A>,
    String: Decode<'de, M, A>,
{
    const IS_BITWISE_DECODE: bool = false;

    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        decoder.decode_pack(|pack| {
            let string = pack.decode_next()?.decode_unsized(|s: &str| Ok(s.into()))?;

            let list = pack.decode_next()?.decode_sequence(|seq| {
                let mut out = Vec::new();

                while let Some(item) = seq.try_decode_next()? {
                    out.push(item.decode_u32()?);
                }

                Ok(out)
            })?;

            let map = pack.decode_next()?.decode_map(|map| {
                let mut out = Vec::new();

                if let Some(mut entry) = map.decode_entry()? {
                    let key = entry.decode_key()?.decode_u32()?;
                    out.push((key, entry.decode_value()?.decode_u32()?));
                }

                let mut entries = map.decode_remaining_entries()?;

                loop {
                    let key = match entries.decode_entry_key()? {
                        Some(key) => key.decode_u32()?,
                        None => break,
                    };

                    out.push((key, entries.decode_entry_value()?.decode_u32()?));
                }

                entries.end_entries()?;
                Ok(out)
            })?;

            let variant = pack.decode_next()?.decode_variant(|variant| {
                let tag = variant.decode_tag()?.decode()?;
                Ok((tag, variant.decode_value()?.decode_u32()?))
            })?;

            let pack_ = pack.decode_next()?.decode_pack(|pack| {
                let a = pack.decode_next()?.decode_u8()?;
                let b = pack.decode_next()?.decode_u8()?;
                Ok((a, b))
            })?;

            let next = pack.decode_next()?;
            let clone = next.try_clone().map(|d| d.decode_u32()).transpose()?;
            let cloned = (clone.unwrap_or_default(), next.decode_u32()?);

            let some = match pack.decode_next()?.decode_option()? {
                Some(some) => Some(some.decode_u32()?),
                None => None,
            };

            let mut rest = 0;

            while let Some(item) = pack.try_decode_next()? {
                item.decode_u32()?;
                rest += 1;
            }

            Ok(Direct {
                string,
                list,
                map,
                variant,
                pack: pack_,
                cloned,
                some,
                rest,
            })
        })
    }
}

#[test]
fn json_packs() {
    let expected = |option| Packed {
        number: -42,
        float: 1.5,
        c: 'c',
        string: String::from("hello"),
        list: vec![1, 2, 3],
        map: [(1, true), (2, false)].into(),
        variant: Enum::Tuple(42, String::from("world")),
        inner: Inner {
            a: 1,
            b: String::from("inner"),
        },
        bytes: vec![1, 2, 3],
        unit: (),
        option,
        last: 7,
    };

    for option in [None, Some(1)] {
        let json = json::to_string(&expected(option)).unwrap();
        assert_json(&json, expected(option));
    }

    // What a value encodes by itself is a pack of bytes.
    let expected = expected(Some(1));

    let value = value::encode_text(&expected).unwrap();
    assert_eq!(value::decode_text::<Packed>(&value).unwrap(), expected);

    let value = value::encode(&expected).unwrap();
    assert_eq!(value::decode::<Packed>(&value).unwrap(), expected);

    let inner = Inner {
        a: 1,
        b: String::from("b"),
    };
    assert_json(r#"[1,"b"]"#, inner);
    assert_json_err::<Inner>("[1]");
    assert_json_err::<Inner>(r#"["b",1]"#);
    assert_json_err::<Inner>(r#"{"a":1,"b":"b"}"#);

    // Only textual formats use sequences for packs.
    let value: Value<Global> = json::from_str(r#"[1,"b"]"#).unwrap();
    assert!(value::decode::<Inner>(&value).is_err());
}

#[test]
fn json_packs_decoded_directly() {
    assert_json(
        r#"["s",[1,2],{"1":2,"3":4,"5":6},{"tag":7},[8,9],10,11,12,13]"#,
        Direct {
            string: String::from("s"),
            list: vec![1, 2],
            map: vec![(1, 2), (3, 4), (5, 6)],
            variant: (String::from("tag"), 7),
            pack: (8, 9),
            cloned: (10, 10),
            some: Some(11),
            rest: 2,
        },
    );
}

/// Decodes a number by way of [`Decoder::try_clone`].
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Cloned(u32);

impl<'de, M, A> Decode<'de, M, A> for Cloned
where
    M: 'static,
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        let cx = decoder.cx();

        let Some(clone) = decoder.try_clone() else {
            return Err(cx.message("Decoder cannot be cloned"));
        };

        decoder.skip()?;
        Ok(Cloned(clone.decode_u32()?))
    }
}

/// A clone of a decoder for a map key still decodes a map key.
#[test]
fn json_cloned_map_keys() {
    use std::collections::BTreeMap;

    assert_json(r#"{"1":2}"#, BTreeMap::from([(Cloned(1), Cloned(2))]));
}
