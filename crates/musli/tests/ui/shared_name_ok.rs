use musli::{Decode, Encode};

/// Only one of the fields is encoded.
#[derive(Encode)]
#[musli(name(type = str))]
struct Alternatives {
    #[musli(name = "value", skip_encoding_if = Option::is_none)]
    number: Option<u32>,
    #[musli(name = "value", skip_encoding_if = Option::is_none)]
    string: Option<String>,
}

/// Several variants are encoded the same way.
#[derive(Encode)]
#[musli(name(type = str))]
enum Lossy {
    #[musli(name = "a")]
    First,
    #[musli(name = "a")]
    Second,
}

/// The pattern is used instead of the name when decoding.
#[derive(Encode, Decode)]
#[musli(name(type = usize))]
enum Pattern {
    #[musli(name = 1)]
    Current,
    #[musli(name = 1, pattern = 2..=4)]
    Deprecated,
}

/// A skipped field has no name.
#[derive(Encode, Decode)]
#[musli(name(type = str))]
struct Skipped {
    #[musli(name = "a")]
    first: u32,
    #[musli(name = "a", skip)]
    second: u32,
}

/// The variants are never named.
#[derive(Encode, Decode)]
#[musli(untagged, name(type = str))]
enum Untagged {
    #[musli(name = "a")]
    First { a: u32 },
    #[musli(name = "a")]
    Second { b: u32 },
}

fn main() {}
