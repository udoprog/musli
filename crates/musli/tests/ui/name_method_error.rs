use musli::{Decode, Encode};

#[derive(Encode, Decode)]
#[musli(name(type = u32, method = "value"))]
struct Struct {
    #[musli(name = 1)]
    field: u32,
}

fn main() {}
