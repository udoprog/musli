use core::fmt;

use musli::{Decode, Encode};

enum Alt {}

#[derive(Encode, Decode)]
#[musli(mode = Alt, as = Binary)]
struct Unit;

#[derive(Encode, Decode)]
#[musli(mode = Alt, as = Binary)]
enum EmptyVariants {
    A,
    B {},
}

#[derive(Encode, Decode)]
#[musli(mode = Alt, as = Alt)]
struct SameMode {
    field: u32,
}

#[derive(Encode, Decode)]
#[musli(mode = Alt, as = Alt)]
#[musli(Binary, as = Text)]
struct OtherMode {
    field: u32,
}

#[derive(Encode, Decode)]
#[musli(mode = Alt, as = Binary, as = Text)]
struct Several {
    field: u32,
}

#[derive(Encode, Decode)]
enum OnVariant {
    #[musli(mode = Alt, as = Binary)]
    A(u32),
}

#[derive(Encode)]
#[musli(display, as = Binary)]
struct Display(u32);

impl fmt::Display for Display {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

fn main() {}
