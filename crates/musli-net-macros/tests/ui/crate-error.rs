mod a {
    musli_net_macros::define! {
        #![musli(crate = renamed)]
        #![musli(crate = other)]
    }
}

mod b {
    musli_net_macros::define! {
        #![musli(path = renamed)]
    }
}

mod c {
    musli_net_macros::define! {
        #![allow(unused)]
    }
}

mod d {
    musli_net_macros::define! {
        pub type Hello;

        #![musli(crate = renamed)]
    }
}

fn main() {}
