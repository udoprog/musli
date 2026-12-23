use std::net::Ipv4Addr;

use musli::{Decode, Encode};

enum Packed {}

#[derive(Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Peer {
    addr: Ipv4Addr,
}

fn main() {}
