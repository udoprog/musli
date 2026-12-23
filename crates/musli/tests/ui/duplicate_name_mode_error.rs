use core::marker::PhantomData;

use musli::{Decode, Encode};

enum Alt {}
enum Other {}
struct Older<M>(PhantomData<M>);

#[derive(Encode, Decode)]
struct Index {
    #[musli(mode = Alt, name = 1)]
    a: u32,
    b: u32,
}

#[derive(Encode, Decode)]
struct OneOfSeveral {
    #[musli(mode = Alt, name = 2)]
    #[musli(mode = crate::Other, name = 1)]
    a: u32,
    b: u32,
}

#[derive(Encode, Decode)]
struct GenericMode {
    #[musli(mode = Older<musli::mode::Binary>, name = 1)]
    a: u32,
    b: u32,
}

#[derive(Encode, Decode)]
#[musli(mode = Alt, name_all = "index")]
#[musli(mode = Other, name_all = "name")]
struct Every {
    #[musli(name = 7)]
    a: u32,
    #[musli(name = 7)]
    b: u32,
}

#[derive(Encode, Decode)]
struct OnlyBinary {
    #[musli(Binary, name = 1)]
    a: u32,
    b: u32,
}

#[derive(Encode, Decode)]
enum Variants {
    #[musli(mode = Alt, name = 1)]
    A,
    B,
}

fn main() {}
