//! Default and skipped fields in packed containers.

#![cfg(feature = "test")]

use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode)]
#[musli(packed)]
struct Old {
    a: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct New {
    a: u32,
    #[musli(default)]
    b: u32,
    #[musli(default = default_c)]
    c: String,
}

fn default_c() -> String {
    String::from("default")
}

fn new_default() -> New {
    New {
        a: 1,
        b: 0,
        c: default_c(),
    }
}

#[test]
fn missing_trailing_fields() {
    musli::macros::assert_decode_eq!(full, Old { a: 1 }, new_default(), json = r#"[1]"#);

    let bytes = musli::packed::to_vec(&Old { a: 1 }).unwrap();
    assert_eq!(
        musli::packed::from_slice::<New>(&bytes).unwrap(),
        new_default()
    );

    let value = musli::value::encode(Old { a: 1 }).unwrap();
    assert_eq!(musli::value::decode::<New>(&value).unwrap(), new_default());
}

#[test]
fn present_trailing_fields() {
    let new = || New {
        a: 1,
        b: 2,
        c: String::from("present"),
    };

    musli::macros::assert_roundtrip_eq!(full, new(), json = r#"[1,2,"present"]"#);

    let bytes = musli::packed::to_vec(&new()).unwrap();
    assert_eq!(musli::packed::from_slice::<New>(&bytes).unwrap(), new());
}

#[derive(Debug, PartialEq, Encode)]
struct OuterOld {
    inner: Old,
    after: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct OuterNew {
    inner: New,
    after: u32,
}

// Storage is not included since it does not know where the inner pack ends.
#[test]
fn missing_trailing_fields_when_nested() {
    musli::macros::assert_decode_eq!(
        upgrade_stable,
        OuterOld {
            inner: Old { a: 1 },
            after: 42,
        },
        OuterNew {
            inner: new_default(),
            after: 42,
        },
        json = r#"{"inner":[1],"after":42}"#
    );
}

#[derive(Debug, PartialEq, Encode)]
enum EnumOld {
    #[musli(packed)]
    Variant { a: u32 },
}

#[derive(Debug, PartialEq, Encode, Decode)]
enum EnumNew {
    #[musli(packed)]
    Variant {
        a: u32,
        #[musli(skip, default = default_skipped)]
        skipped: u32,
        #[musli(default)]
        b: Option<u32>,
    },
}

fn default_skipped() -> u32 {
    7
}

#[test]
fn packed_variant() {
    musli::macros::assert_decode_eq!(
        full,
        EnumOld::Variant { a: 1 },
        EnumNew::Variant {
            a: 1,
            skipped: 7,
            b: None
        },
        json = r#"{"Variant":[1]}"#
    );

    musli::macros::assert_roundtrip_eq!(
        full,
        EnumNew::Variant {
            a: 1,
            skipped: 7,
            b: Some(2)
        },
        json = r#"{"Variant":[1,2]}"#
    );
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Skipped {
    #[musli(skip)]
    first: u32,
    a: u32,
    #[musli(skip, default = default_skipped)]
    middle: u32,
    b: String,
    #[musli(skip)]
    last: Option<u32>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct SkippedTuple(u32, #[musli(skip)] u32, u32);

#[test]
fn skipped_fields() {
    musli::macros::assert_roundtrip_eq!(
        full,
        Skipped {
            first: 0,
            a: 1,
            middle: 7,
            b: String::from("b"),
            last: None,
        },
        json = r#"[1,"b"]"#
    );

    musli::macros::assert_roundtrip_eq!(full, SkippedTuple(1, 0, 2), json = r#"[1,2]"#);

    // A skipped field is not encoded, regardless of its value.
    let bytes = musli::storage::to_vec(&SkippedTuple(1, 42, 2)).unwrap();
    assert_eq!(bytes, [1, 2]);
}

#[derive(Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct SkippedBits {
    a: u32,
    #[musli(skip)]
    b: u32,
}

const _: () = assert!(!musli::is_bitwise_encode::<SkippedBits>());
const _: () = assert!(!musli::is_bitwise_decode::<SkippedBits>());

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct DefaultBits {
    a: u32,
    #[musli(default)]
    b: u32,
}

const _: () = assert!(musli::is_bitwise_encode::<DefaultBits>());
const _: () = assert!(!musli::is_bitwise_decode::<DefaultBits>());

// The packed format uses fixed integers in native byte order, which is where
// bitwise decoding applies.
#[test]
fn default_is_not_bitwise_decoded() {
    let bytes = musli::packed::to_vec(&Old { a: 1 }).unwrap();
    assert_eq!(
        musli::packed::from_slice::<DefaultBits>(&bytes).unwrap(),
        DefaultBits { a: 1, b: 0 }
    );

    let values = [DefaultBits { a: 1, b: 2 }, DefaultBits { a: 3, b: 4 }];
    let bytes = musli::packed::to_vec(&values[..]).unwrap();
    assert_eq!(
        musli::packed::from_slice::<Vec<DefaultBits>>(&bytes).unwrap(),
        values
    );
}
