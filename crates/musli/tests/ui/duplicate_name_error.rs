use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Fields {
    #[musli(name = "a")]
    first: u32,
    #[musli(name = "a")]
    second: u32,
}

#[derive(Encode, Decode)]
struct DefaultName {
    a: u32,
    #[musli(Text, name = "a")]
    b: u32,
}

#[derive(Encode, Decode)]
struct DefaultIndex(u32, #[musli(name = 0)] u32);

#[derive(Encode, Decode)]
#[musli(name_all = "camelCase")]
struct Renamed {
    foo_bar: u32,
    #[musli(name = "fooBar")]
    other: u32,
}

#[derive(Encode)]
struct NotAllConditional {
    #[musli(name = "a", skip_encoding_if = Option::is_none)]
    first: Option<u32>,
    #[musli(name = "a")]
    second: u32,
}

#[derive(Encode, Decode)]
enum VariantFields {
    Variant {
        #[musli(name = b"a")]
        first: u32,
        #[musli(name = b"a")]
        second: u32,
    },
}

#[derive(Encode, Decode)]
#[musli(name(type = str))]
enum Variants {
    #[musli(name = "a")]
    First(u32),
    #[musli(name = "a")]
    Second(u32),
}

#[derive(Encode, Decode)]
#[musli(name(type = usize))]
enum EmptyVariants {
    #[musli(name = 1)]
    First,
    #[musli(name = 1)]
    Second,
}

fn main() {}
