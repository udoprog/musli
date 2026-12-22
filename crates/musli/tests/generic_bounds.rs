use musli::mode::{Binary, Text};
use musli::{Decode, Encode};

#[derive(Clone, Debug, PartialEq, Encode, Decode)]
#[musli(Binary, bound = {T: Encode<Binary>}, decode_bound<'de, A> = {T: Decode<'de, Binary, A>})]
#[musli(Text, bound = {T: Encode<Text>}, decode_bound<'de, A> = {T: Decode<'de, Text, A>})]
pub struct GenericWithBound<T> {
    value: T,
}

#[test]
fn generic_with_bound() {
    musli::macros::assert_roundtrip_eq!(
        full,
        GenericWithBound {
            value: String::from("Hello"),
        }
    );
}

/// A `decode_bound` without a `bound`.
#[derive(Clone, Debug, PartialEq, Encode, Decode)]
#[musli(Binary, decode_bound<'de, A> = {T: Decode<'de, Binary, A>})]
#[musli(Text, decode_bound<'de, A> = {T: Decode<'de, Text, A>})]
pub struct OnlyDecodeBound<T> {
    value: T,
}

#[test]
fn only_decode_bound() {
    musli::macros::assert_roundtrip_eq!(
        full,
        OnlyDecodeBound {
            value: String::from("Hello"),
        }
    );
}

/// A `bound` without a `decode_bound`, which applies to both implementations.
#[derive(Clone, Debug, PartialEq, Encode, Decode)]
#[musli(Binary, bound = {T: Encode<Binary> + Default})]
#[musli(Text, bound = {T: Encode<Text> + Default})]
pub struct OnlyBound<T> {
    #[musli(default)]
    value: T,
}

#[test]
fn only_bound() {
    musli::macros::assert_roundtrip_eq!(
        full,
        OnlyBound {
            value: String::from("Hello"),
        }
    );

    assert_eq!(
        musli::json::from_str::<OnlyBound<u32>>("{}").unwrap(),
        OnlyBound { value: 0 }
    );
}
