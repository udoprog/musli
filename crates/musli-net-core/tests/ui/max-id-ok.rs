musli_net_macros::define! {
    #[musli(id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")]
    type Max;

    impl Endpoint for Max {
        type Response<'de> = ();
    }
}

fn main() {
    assert_eq!(Max::ID.as_str().len(), 31);
}
