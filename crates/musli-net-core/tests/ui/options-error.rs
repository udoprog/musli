mod empty_ns {
    musli_net_macros::define! {
        #![musli(namespace = "")]
    }
}

mod dot_ns {
    musli_net_macros::define! {
        #![musli(namespace = ".auth")]
    }
}

mod reserved_ns {
    musli_net_macros::define! {
        #![musli(namespace = "$auth")]
    }
}

mod mixed_vis {
    musli_net_macros::define! {
        pub(crate) type A;
        pub(super) type B;
    }
}

mod bad_vis {
    musli_net_macros::define! {
        #![musli(vis = private)]
    }
}

mod trailing_dot_ns {
    musli_net_macros::define! {
        #![musli(namespace = "auth.")]
    }
}

mod dup_options {
    musli_net_macros::define! {
        #![musli(namespace = "a", namespace = "b")]
    }
}

mod dup_vis {
    musli_net_macros::define! {
        #![musli(vis = pub, vis = pub(crate))]
    }
}

mod dup_id_attr {
    musli_net_macros::define! {
        #[musli(id = "a")]
        #[musli(id = "b")]
        type Foo;
    }
}

mod dup_id_same_attr {
    musli_net_macros::define! {
        #[musli(id = "a", id = "b")]
        type Foo;
    }
}

mod endpoint_and_broadcast {
    musli_net_macros::define! {
        type Both;

        impl Endpoint for Both {
            type Response = ();
        }

        impl Broadcast for Both {
            impl Event for ();
        }
    }
}

mod generic_endpoint {
    musli_net_macros::define! {
        type Gen;

        impl<T> Endpoint for Gen {
            type Response = ();
        }
    }
}

fn main() {}
