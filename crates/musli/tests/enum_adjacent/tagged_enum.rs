#![cfg(feature = "test")]

use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
pub enum EmptyVariants {
    Variant1,
    Variant2,
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub enum TupleVariants {
    Variant1(String),
    Variant2(u32),
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub enum Variants {
    Variant1 { value: String },
    Variant2 { value: u32 },
}

#[test]
fn tagged_enums() {
    musli::macros::assert_roundtrip_eq!(full, EmptyVariants::Variant1);
    musli::macros::assert_roundtrip_eq!(full, EmptyVariants::Variant2);

    musli::macros::assert_roundtrip_eq!(full, TupleVariants::Variant1(String::from("foo")));
    musli::macros::assert_roundtrip_eq!(full, TupleVariants::Variant2(42));

    musli::macros::assert_roundtrip_eq!(
        full,
        Variants::Variant1 {
            value: String::from("foo"),
        }
    );
    musli::macros::assert_roundtrip_eq!(full, Variants::Variant2 { value: 42 });
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub enum BorrowedVariants<'de> {
    Str {
        value: &'de str,
    },
    Bytes {
        #[musli(bytes)]
        bytes: &'de [u8],
        value: &'de str,
    },
    Number {
        value: u32,
    },
}

#[test]
fn borrowed_tagged_enums() {
    musli::macros::assert_roundtrip_borrowed_eq! {
        full,
        BorrowedVariants::Str { value: "foo" },
    };

    musli::macros::assert_roundtrip_borrowed_eq! {
        no_json,
        BorrowedVariants::Bytes {
            bytes: b"hello",
            value: "world",
        },
    };

    let value: musli::value::Value = musli::json::from_str(r#"{"Str":{"value":"foo"}}"#).unwrap();
    let decoded: BorrowedVariants<'_> = musli::value::decode_text(&value).unwrap();
    assert_eq!(decoded, BorrowedVariants::Str { value: "foo" });
}
