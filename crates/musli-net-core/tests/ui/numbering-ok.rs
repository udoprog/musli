use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Body;

musli_net_macros::define! {
    #![musli(namespace = "app")]

    type Before;

    impl Endpoint for Before {
        type Response<'de> = ();
    }

    #[musli(id = "custom")]
    type Pinned;

    #[musli(id = "other.id")]
    type Taken;

    type After;

    impl Broadcast for After {
        impl Event for Body;
    }

    type Last;
}

fn main() {
    // Pinning an id never shifts any other default id.
    assert_eq!(Before::ID.as_str(), "app.Before");
    assert_eq!(Pinned::ID.as_str(), "custom");
    assert_eq!(Taken::ID.as_str(), "other.id");
    assert_eq!(After::ID.as_str(), "app.After");
    assert_eq!(Last::ID.as_str(), "app.Last");
}
