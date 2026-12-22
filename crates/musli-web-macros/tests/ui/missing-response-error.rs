use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Body;

musli_web_macros::define! {
    type Type1;

    impl Endpoint for Type1 {
        impl Request for Body;
    }
}

fn main() {}
