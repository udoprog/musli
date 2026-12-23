use musli::Encode;

struct Foreign;

#[derive(Encode)]
struct Struct {
    field: Foreign,
}

fn main() {}
