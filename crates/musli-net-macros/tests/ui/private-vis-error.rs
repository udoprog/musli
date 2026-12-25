mod private_api {
    musli_net_core::api::define! {
        type Secret;

        impl Endpoint for Secret {
            type Response<'de> = ();
        }
    }
}

fn main() {
    let _ = private_api::Request::Secret;
}
