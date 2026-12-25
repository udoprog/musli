#![forbid(unsafe_code)]
#![deny(warnings)]

use musli::{Decode, Encode};
use musli_net_core::api::{self, BroadcastWithEvent, Decodable, EncodeBody, Id};

// Explicit `type Event<'de>` works even when a generic sender is listed first.
mod explicit_broadcast {
    use super::*;

    #[derive(Encode, Decode)]
    pub struct TickEvent<'a> {
        pub text: &'a str,
    }

    #[derive(Encode)]
    pub struct OwnedTick<S>
    where
        S: AsRef<str>,
    {
        pub text: S,
    }

    api::define! {
        pub type Tick;

        impl Broadcast for Tick {
            impl<S> Event for OwnedTick<S> where S: AsRef<str> + EncodeBody;
            impl<'a> Event for TickEvent<'a>;
            type Event<'a> = TickEvent<'a>;
        }
    }
}

// Inferred primary event works with non-`'de` lifetime names and skips generic senders.
mod inferred_broadcast {
    use super::*;

    #[derive(Encode, Decode)]
    pub struct TickEvent<'a> {
        pub text: &'a str,
    }

    #[derive(Encode)]
    pub struct OwnedTick<S>
    where
        S: AsRef<str>,
    {
        pub text: S,
    }

    api::define! {
        pub type Tick;

        impl Broadcast for Tick {
            impl<S> Event for OwnedTick<S> where S: AsRef<str> + EncodeBody;
            impl<'a> Event for TickEvent<'a>;
        }
    }
}

// Derived and explicit visibility on generated items.
mod vis_test {
    use super::*;

    pub mod inner {
        use super::*;

        api::define! {
            #![musli(vis = pub(super))]

            pub(super) type Hidden;

            impl Endpoint for Hidden {
                type Response<'de> = ();
            }
        }
    }

    pub fn check() {
        let req = inner::Request::from_id(inner::Hidden::ID);
        assert_eq!(req, inner::Request::Hidden);
        assert_eq!(format!("{:?}", inner::debug_id(inner::Hidden::ID)), "Hidden");
    }
}

// Explicit `type Event = OwnedEvent;` (without lifetime) and `#[allow(deprecated)]`
// propagated onto `Broadcast`, `BroadcastWithEvent`, `Decodable`, and `Event`.
mod old_types {
    #![allow(deprecated)]
    use super::*;

    #[deprecated]
    #[derive(Encode, Decode)]
    pub struct OldTick;
}

mod owned_and_deprecated_broadcast {
    use super::*;

    api::define! {
        #![musli(namespace = "legacy", vis = pub(super), crate = musli_net_core)]

        #[musli(id = "legacy.old",)]
        pub type Tick;

        #[allow(deprecated)]
        impl Broadcast for Tick {
            impl Event for super::old_types::OldTick;
            type Event = super::old_types::OldTick;
        }
    }
}

// Explicit `#![musli(vis = )]` overrides `pub type` to keep generated items private.
mod private_override {
    use super::*;

    api::define! {
        #![musli(vis = )]

        pub type OnlyTypePublic;

        impl Endpoint for OnlyTypePublic {
            type Response<'de> = ();
        }
    }

    pub fn check() {
        assert_eq!(Request::from_id(OnlyTypePublic::ID), Request::OnlyTypePublic);
    }
}

fn assert_broadcast_event<B: BroadcastWithEvent + Decodable>() {}

fn main() {
    assert_broadcast_event::<explicit_broadcast::Tick>();
    assert_broadcast_event::<inferred_broadcast::Tick>();
    assert_broadcast_event::<owned_and_deprecated_broadcast::Tick>();
    assert_eq!(explicit_broadcast::Tick::ID.as_str(), "Tick");
    assert_eq!(owned_and_deprecated_broadcast::Tick::ID.as_str(), "legacy.old");
    vis_test::check();
    private_override::check();
}
