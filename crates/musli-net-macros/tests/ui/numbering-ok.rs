use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Body;

musli_net_macros::define! {
    type Before;

    impl Endpoint for Before {
        type Response<'de> = ();
    }

    #[musli(id = 100)]
    type Pinned;

    #[musli(id = 4)]
    type Taken;

    type After;

    impl Broadcast for After {
        impl Event for Body;
    }

    type Last;
}

fn main() {
    // Implicit ids start after the number of pinned ones and skip those,
    // wherever in the list the pinned ids are declared.
    assert_eq!(Before::ID.get(), 3);
    assert_eq!(Pinned::ID.get(), 100);
    assert_eq!(Taken::ID.get(), 4);
    assert_eq!(After::ID.get(), 5);
}
