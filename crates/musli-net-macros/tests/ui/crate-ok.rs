extern crate musli_net_core as renamed;

use renamed::api::Id;

mod inner {
    #[derive(musli::Encode, musli::Decode)]
    pub struct Body1;

    musli_net_macros::define! {
        #![musli(crate = ::renamed)]
        #![musli(namespace = "inner")]

        pub type Inner;

        impl Endpoint for Inner {
            impl Request for Body1;
            type Response<'de> = ();
        }
    }
}

mod hygienic {
    #[derive(musli::Encode, musli::Decode)]
    pub struct Body0;

    renamed::api::define! {
        #![musli(namespace = "hygienic")]

        pub type Hygienic;

        impl Endpoint for Hygienic {
            impl Request for Body0;
            type Response<'de> = ();
        }
    }
}

#[derive(musli::Encode, musli::Decode)]
pub struct Body2;

#[derive(musli::Encode, musli::Decode)]
pub struct Body3;

musli_net_macros::define! {
    #![musli(crate = renamed)]

    pub type Hello;

    impl Endpoint for Hello {
        impl Request for Body2;
        type Response<'de> = ();
    }

    pub type Session;

    impl Broadcast for Session {
        impl Event for Body3;
    }

    include inner as Inner;
    include hygienic as Hygienic;
}

fn main() {
    assert_eq!(Request::from_id(Hello::ID), Request::Hello);
    assert_eq!(Request::from_id(inner::Inner::ID), Request::Inner(inner::Request::Inner));
    assert_eq!(
        Request::from_id(hygienic::Hygienic::ID),
        Request::Hygienic(hygienic::Request::Hygienic)
    );
    assert_eq!(Event::from_id(Session::ID), Event::Session);
    assert_eq!(format!("{:?}", debug_id(inner::Inner::ID)), "Inner(Inner)");
    assert_eq!(
        format!("{:?}", debug_id(hygienic::Hygienic::ID)),
        "Hygienic(Hygienic)"
    );
}
