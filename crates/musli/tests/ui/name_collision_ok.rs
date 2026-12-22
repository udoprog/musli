//! Names in scope which are the same as ones used in the generated code.

#![allow(non_snake_case)]

use musli::{Decode, Encode};

fn Ok<T>(value: T) -> Result<T, String> {
    Result::Ok(value)
}

fn Err<T>(value: T) -> Result<T, T> {
    Result::Err(value)
}

fn Some<T>(value: T) -> Option<T> {
    Option::Some(value)
}

#[derive(Encode, Decode)]
struct T0(u32);

#[derive(Encode, Decode)]
enum T1 {
    Variant { a: u32 },
}

#[derive(Encode, Decode)]
struct D;

#[derive(Encode, Decode)]
struct E;

#[derive(Encode, Decode)]
struct Outcome;

#[derive(Encode, Decode)]
struct Struct {
    a: T0,
    b: T1,
    c: D,
    d: E,
    e: Outcome,
}

#[derive(Encode, Decode)]
struct Generic<T0, T1, T2, T3, D, E, B> {
    a: T0,
    b: T1,
    c: T2,
    d: T3,
    e: D,
    f: E,
    g: B,
}

#[derive(Encode, Decode)]
enum External<T0, T1, T2, T3> {
    A { a: T0, b: T1 },
    B(T2, T3),
}

#[derive(Encode, Decode)]
#[musli(tag = "type")]
enum Internal<T0, T1, T2, T3> {
    A { a: T0, b: T1 },
    B { c: T2, d: T3 },
}

#[derive(Encode, Decode)]
#[musli(tag = "type", content = "content")]
enum Adjacent<T0, T1, T2, T3> {
    A { a: T0, b: T1 },
    B(T2, T3),
    #[musli(default)]
    C,
}

#[derive(Encode, Decode)]
#[musli(packed)]
struct Packed<T0, T1> {
    a: T0,
    #[musli(default)]
    b: Option<u32>,
    #[musli(skip)]
    c: Option<T1>,
}

#[derive(Encode, Decode)]
#[musli(untagged)]
enum Untagged<T0, T1> {
    A { a: T0 },
    B { b: T1 },
}

#[derive(Encode, Decode)]
#[musli(transparent)]
struct Transparent(T0);

#[derive(Encode, Decode)]
enum Empty {
    A,
    #[musli(default)]
    B,
}

#[derive(Encode, Decode)]
struct Conditional {
    #[musli(skip_default)]
    a: u32,
    #[musli(default, skip_encoding_if = Option::is_none)]
    b: Option<u32>,
}

fn main() {
    _ = Ok(());
    _ = Err(());
    _ = Some(());
}
