use musli::{Decode, Encode};

enum Alt {}

#[derive(Encode, Decode)]
struct OnField {
    #[musli(Binary, encode_only, as = Text)]
    a: u32,
    #[musli(mode = Alt, decode_only, as = Binary)]
    b: u32,
    #[musli(mode = Alt, encode_only, as = Binary)]
    #[musli(mode = Alt, decode_only, as = Text)]
    c: u32,
}

#[derive(Encode, Decode)]
#[musli(mode = Alt, encode_only, as = Binary)]
enum OnContainer {
    A(u32),
    B {
        #[musli(mode = Alt, as = Text)]
        same: u32,
    },
}

#[derive(Encode, Decode)]
#[musli(mode = Alt, as = Binary)]
struct Override {
    #[musli(mode = Alt, decode_only, as = Alt)]
    a: u32,
}

// It is not known that `Decode` is not derived.
#[derive(Encode)]
struct OnlyEncode {
    #[musli(Binary, encode_only, as = Text)]
    a: u32,
}

fn main() {}
