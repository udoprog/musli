//! Tags and names which are byte strings are encoded as bytes, which is how
//! they are decoded.

use bstr::BStr;
use musli::mode::{Binary, Text};
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag(value = b"type", format_with = BStr::new))]
enum Internal {
    Fields { a: u32, b: u32 },
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag(value = b"type", type = [u8], method = "unsized", format_with = BStr::new))]
enum InternalUnsized {
    Fields { a: u32, b: u32 },
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag(value = b"type", format_with = BStr::new))]
#[musli(content(value = b"data", format_with = BStr::new))]
enum Adjacent {
    Fields { a: u32, b: u32 },
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = [u8], format_with = BStr::new))]
struct Fields {
    #[musli(name = b"a")]
    a: u32,
    #[musli(name = b"b\xff")]
    b: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = [u8], format_with = BStr::new))]
enum Variants {
    #[musli(name = b"v")]
    Fields { a: u32, b: u32 },
    #[musli(name = b"e\xff")]
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type", name(type = [u8], format_with = BStr::new))]
enum InternalVariants {
    #[musli(name = b"v")]
    Fields { a: u32, b: u32 },
    #[musli(name = b"e\xff")]
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = [u8], format_with = BStr::new))]
enum Names {
    #[musli(name = b"a")]
    A,
    #[musli(name = b"b\xff")]
    B,
}

macro_rules! roundtrip {
    ($format:ident, $ty:ty, $value:expr) => {{
        roundtrip!($format, $ty, $value, Binary);
        roundtrip!($format, $ty, $value, Text);
    }};

    ($format:ident, $ty:ty, $value:expr, $mode:ty) => {{
        let encoding = musli::$format::Encoding::new().with_mode::<$mode>();
        let bytes = encoding.to_vec(&$value).unwrap();
        let actual = encoding.from_slice::<$ty>(&bytes);
        assert_eq!(actual.unwrap(), $value, stringify!($format));
    }};
}

/// Formats which tell sequences and bytes apart.
macro_rules! typed {
    ($ty:ty, $value:expr) => {{
        roundtrip!(wire, $ty, $value);
        roundtrip!(descriptive, $ty, $value);

        let value = musli::value::encode(&$value).unwrap();
        assert_eq!(musli::value::decode::<$ty>(&value).unwrap(), $value);

        let value = musli::value::encode_text(&$value).unwrap();
        assert_eq!(musli::value::decode_text::<$ty>(&value).unwrap(), $value);
    }};
}

#[test]
fn internal_tag() {
    typed!(Internal, Internal::Fields { a: 1, b: 2 });
    typed!(Internal, Internal::Empty);
    typed!(InternalUnsized, InternalUnsized::Fields { a: 1, b: 2 });
    typed!(InternalUnsized, InternalUnsized::Empty);
}

#[test]
fn internal_variants() {
    typed!(InternalVariants, InternalVariants::Fields { a: 1, b: 2 });
    typed!(InternalVariants, InternalVariants::Empty);
}

#[test]
fn adjacent_tag() {
    typed!(Adjacent, Adjacent::Fields { a: 1, b: 2 });
    typed!(Adjacent, Adjacent::Empty);
}

#[test]
fn names() {
    typed!(Fields, Fields { a: 1, b: 2 });
    typed!(Variants, Variants::Fields { a: 1, b: 2 });
    typed!(Variants, Variants::Empty);
    typed!(Names, Names::A);
    typed!(Names, Names::B);
}

/// Formats where a byte string is stored the same as a sequence of bytes.
#[test]
fn stored() {
    macro_rules! test {
        ($format:ident, $ty:ty, $value:expr, $expected:expr) => {{
            let bytes = musli::$format::to_vec(&$value).unwrap();
            assert_eq!(BStr::new(&bytes), BStr::new($expected));
            assert_eq!(musli::$format::from_slice::<$ty>(&bytes).unwrap(), $value);
            roundtrip!($format, $ty, $value);
        }};
    }

    test!(
        storage,
        Adjacent,
        Adjacent::Empty,
        b"\x02\x04type\x01\x04data\x00"
    );

    test!(
        storage,
        Fields,
        Fields { a: 1, b: 2 },
        b"\x02\x01a\x01\x02b\xff\x02"
    );

    test!(
        storage,
        Variants,
        Variants::Fields { a: 1, b: 2 },
        b"\x01v\x02\x00\x01\x01\x02"
    );

    test!(storage, Variants, Variants::Empty, b"\x02e\xff\x00");
    test!(storage, Names, Names::B, b"\x02b\xff");

    test!(
        packed,
        Names,
        Names::B,
        b"\x02\x00\x00\x00\x00\x00\x00\x00b\xff"
    );

    test!(
        json,
        InternalVariants,
        InternalVariants::Fields { a: 1, b: 2 },
        br#"{"type":[118],"a":1,"b":2}"#
    );

    test!(json, Names, Names::B, b"[98,255]");
    test!(sqlite_jsonb, Names, Names::B, b"\x7b\x2398\x33255");
}
