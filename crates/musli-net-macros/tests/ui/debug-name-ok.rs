musli_net_macros::define! {
    pub type Debug;

    impl Endpoint for Debug {
        type Response<'de> = ();
    }
}

fn main() {
    assert_eq!(format!("{:?}", debug_id(Debug::ID)), "Debug");
    assert_eq!(
        Request::Debug,
        <Request as musli_net_core::api::Id>::from_id(Debug::ID)
    );
}
