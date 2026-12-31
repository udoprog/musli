//! Private field types must not leak through the implementations generated for
//! a public type.

#![cfg(feature = "test")]
#![deny(private_bounds, private_interfaces)]

use core::fmt;

use musli::json;
use musli::mode::Text;
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(transparent)]
pub struct TransparentEnum {
    kind: Kind,
}

#[derive(Debug, PartialEq, Encode, Decode)]
enum Kind {
    A,
    B { value: u32 },
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(transparent)]
pub struct TransparentStruct {
    inner: Inner,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Inner {
    a: u32,
    b: String,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(transparent)]
pub struct TransparentCrate {
    inner: CrateInner,
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub(crate) struct CrateInner {
    c: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(transparent)]
pub struct TransparentGeneric<T> {
    inner: GenericInner<T>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct GenericInner<T> {
    d: T,
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub struct Flatten {
    id: u32,
    #[musli(flatten)]
    inner: Inner,
    #[musli(flatten)]
    shared: CrateInner,
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub struct FlattenTransparent {
    id: u32,
    #[musli(flatten)]
    inner: TransparentStruct,
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub struct FlattenGeneric<T> {
    id: u32,
    #[musli(flatten)]
    inner: GenericInner<T>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize))]
pub struct FlattenIndexed<'de> {
    #[musli(name = 0)]
    id: &'de str,
    #[musli(flatten)]
    inner: IndexedInner,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = u8))]
pub struct FlattenByteIndexed {
    #[musli(name = 0)]
    id: u32,
    #[musli(flatten)]
    inner: IndexedInner,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize))]
struct IndexedInner {
    #[musli(name = 1)]
    a: u32,
}

#[track_caller]
fn roundtrip<T>(value: T, expected: &str)
where
    T: PartialEq + fmt::Debug + Encode<Text> + for<'de> Decode<'de, Text, musli::alloc::Global>,
{
    let string = json::to_string(&value).unwrap();
    assert_eq!(string, expected);
    assert_eq!(json::from_str::<T>(&string).unwrap(), value);
}

fn inner() -> Inner {
    Inner {
        a: 1,
        b: String::from("two"),
    }
}

#[test]
fn private_transparent() {
    roundtrip(TransparentEnum { kind: Kind::A }, r#"{"A":{}}"#);
    roundtrip(
        TransparentEnum {
            kind: Kind::B { value: 1 },
        },
        r#"{"B":{"value":1}}"#,
    );
    roundtrip(TransparentStruct { inner: inner() }, r#"{"a":1,"b":"two"}"#);
    roundtrip(
        TransparentCrate {
            inner: CrateInner { c: 3 },
        },
        r#"{"c":3}"#,
    );
    roundtrip(
        TransparentGeneric {
            inner: GenericInner { d: 4u32 },
        },
        r#"{"d":4}"#,
    );
}

#[test]
fn private_flatten() {
    roundtrip(
        Flatten {
            id: 0,
            inner: inner(),
            shared: CrateInner { c: 3 },
        },
        r#"{"id":0,"a":1,"b":"two","c":3}"#,
    );
    roundtrip(
        FlattenTransparent {
            id: 0,
            inner: TransparentStruct { inner: inner() },
        },
        r#"{"id":0,"a":1,"b":"two"}"#,
    );
    roundtrip(
        FlattenGeneric {
            id: 0,
            inner: GenericInner { d: 4u32 },
        },
        r#"{"id":0,"d":4}"#,
    );
    roundtrip(
        FlattenByteIndexed {
            id: 5,
            inner: IndexedInner { a: 1 },
        },
        r#"{"0":5,"1":1}"#,
    );

    let value = FlattenIndexed {
        id: "zero",
        inner: IndexedInner { a: 1 },
    };
    let string = json::to_string(&value).unwrap();
    assert_eq!(string, r#"{"0":"zero","1":1}"#);
    assert_eq!(
        json::from_str::<FlattenIndexed<'_>>(&string).unwrap(),
        value
    );
}
