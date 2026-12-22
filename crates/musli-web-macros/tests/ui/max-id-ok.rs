musli_web_macros::define! {
    #[musli(id = 32767)]
    type Max;

    impl Endpoint for Max {
        type Response<'de> = ();
    }
}

fn main() {
    assert_eq!(Max::ID.get(), 32767);
}
