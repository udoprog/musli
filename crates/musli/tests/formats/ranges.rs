use core::ops::RangeFull;

use musli::mode::Binary;
use musli::options::{self, Options};
use musli::{Decode, Encode};

/// The field after the range catches anything of it which is left unread.
#[derive(Debug, PartialEq, Encode, Decode)]
struct Full {
    a: RangeFull,
    b: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Ranges {
    range: core::ops::Range<u32>,
    from: core::ops::RangeFrom<u32>,
    to: core::ops::RangeTo<u32>,
    to_inclusive: core::ops::RangeToInclusive<u32>,
    inclusive: core::ops::RangeInclusive<u32>,
}

#[test]
fn range_full() {
    musli::macros::assert_roundtrip_eq! {
        full,
        Full { a: .., b: 42 },
        json = r#"{"a":[],"b":42}"#
    };
}

#[test]
fn range_full_native_fixed() {
    const OPTIONS: Options = options::new().fixed().native_byte_order().build();

    const ENCODING: musli::storage::Encoding<OPTIONS, Binary> =
        musli::storage::Encoding::new().with_options();

    let value = Full { a: .., b: 42 };
    let bytes = ENCODING.to_vec(&value).unwrap();
    assert_eq!(ENCODING.from_slice::<Full>(&bytes).unwrap(), value);
}

#[test]
fn ranges() {
    musli::macros::assert_roundtrip_eq! {
        full,
        Ranges {
            range: 1..2,
            from: 3..,
            to: ..4,
            to_inclusive: ..=5,
            inclusive: 6..=7,
        },
        json = r#"{"range":[1,2],"from":[3],"to":[4],"to_inclusive":[5],"inclusive":[6,7]}"#
    };
}
