use musli::Decode;

struct Foreign;

#[derive(Decode)]
struct Struct {
    field: Foreign,
}

fn main() {}
