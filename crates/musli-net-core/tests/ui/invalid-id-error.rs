musli_net_macros::define! {
    #[musli(id = "")]
    type Empty;

    #[musli(id = "$reserved")]
    type Reserved;

    #[musli(id = "has space")]
    type Space;

    #[musli(id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")]
    type TooLongExplicit;

    type ThisDefaultIdentifierNameIsWayTooLongForThirtyOneBytes;

    #[musli(id = "dup")]
    type First;

    #[musli(id = "dup")]
    type Second;
}

fn main() {}