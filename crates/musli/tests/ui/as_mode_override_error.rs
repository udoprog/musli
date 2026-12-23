use std::net::Ipv4Addr;

use musli::Encode;

enum Alt {}

#[derive(Encode)]
#[musli(mode = Alt, as = Binary)]
struct Struct {
    one: Ipv4Addr,
    #[musli(mode = Alt, as = Alt)]
    two: Ipv4Addr,
}

fn main() {}
