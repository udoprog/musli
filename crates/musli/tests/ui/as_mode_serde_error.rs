use musli::{Decode, Encode};

enum Packed {}

#[derive(Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Peer {
    #[musli(with = musli::serde)]
    name: String,
}

fn main() {}
