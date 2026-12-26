use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Inner {
    a: u32,
}

#[derive(Encode, Decode)]
struct FlattenTakesValue {
    #[musli(flatten = true)]
    inner: Inner,
}

#[derive(Encode, Decode)]
#[musli(packed)]
struct FlattenInPacked {
    #[musli(flatten)]
    inner: Inner,
}

#[derive(Encode, Decode)]
#[musli(transparent)]
struct FlattenInTransparent {
    #[musli(flatten)]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithSkip {
    #[musli(flatten, skip)]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithName {
    #[musli(flatten, name = "inner")]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithPattern {
    #[musli(flatten, pattern = "inner")]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithDefault {
    #[musli(flatten, default)]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithSkipDefault {
    #[musli(flatten, skip_default)]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithBytes {
    #[musli(flatten, bytes)]
    inner: Inner,
}

#[derive(Encode, Decode)]
struct FlattenWithPacked {
    #[musli(flatten, packed)]
    inner: Inner,
}

fn main() {}
