//! Optional values in packed containers, which are written without a marker.

#![cfg(feature = "test")]

use core::fmt::Debug;

use musli::mode::Binary;
use musli::{Decode, Encode};

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Packed {
    a: Option<u32>,
    b: Option<u32>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Outer {
    before: u32,
    inner: Packed,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Followed {
    inner: Packed,
    after: u32,
}

/// Assert that `value` cannot be encoded by any of the binary formats.
#[track_caller]
fn assert_rejected<T>(value: T)
where
    T: Debug + Encode<Binary>,
{
    assert!(musli::packed::to_vec(&value).is_err(), "packed: {value:?}");
    assert!(
        musli::storage::to_vec(&value).is_err(),
        "storage: {value:?}"
    );
    assert!(musli::wire::to_vec(&value).is_err(), "wire: {value:?}");
    assert!(
        musli::descriptive::to_vec(&value).is_err(),
        "descriptive: {value:?}"
    );
    assert!(musli::value::encode(&value).is_err(), "value: {value:?}");
}

macro_rules! assert_packed_eq {
    ($ty:ty, $expr:expr) => {{
        let expected: $ty = $expr;
        let bytes = musli::packed::to_vec(&expected).unwrap();
        let actual: $ty = musli::packed::from_slice(&bytes).unwrap();
        assert_eq!(expected, actual);
    }};
}

#[test]
fn trailing_none() {
    for (a, b) in [
        (Some(1), Some(2)),
        (Some(1), None),
        (None, None),
        (Some(0), Some(0)),
    ] {
        let packed = || Packed { a, b };

        musli::macros::assert_roundtrip_eq!(full, packed());
        musli::macros::assert_roundtrip_eq!(
            full,
            Outer {
                before: 42,
                inner: packed(),
            }
        );

        // The formats which know where the pack ends.
        musli::macros::assert_roundtrip_eq!(
            upgrade_stable,
            Followed {
                inner: packed(),
                after: 42,
            }
        );
    }
}

#[test]
fn stored_form() {
    let value = Packed {
        a: Some(1),
        b: None,
    };

    assert_eq!(musli::storage::to_vec(&value).unwrap(), [1]);
    assert_eq!(
        musli::packed::to_vec(&value).unwrap(),
        1u32.to_ne_bytes().to_vec()
    );

    let value = Packed { a: None, b: None };
    assert_eq!(musli::storage::to_vec(&value).unwrap(), []);
    assert_eq!(musli::packed::to_vec(&value).unwrap(), []);
}

#[test]
fn value_after_none() {
    let packed = Packed {
        a: None,
        b: Some(5),
    };

    assert_rejected(packed.clone());
    assert_rejected(Outer {
        before: 42,
        inner: packed.clone(),
    });
    assert_rejected(Followed {
        inner: packed.clone(),
        after: 42,
    });

    // JSON writes a null.
    let json = musli::json::to_string(&packed).unwrap();
    assert_eq!(json, "[null,5]");
    assert_eq!(musli::json::from_str::<Packed>(&json).unwrap(), packed);
}

/// The storage and packed formats do not store where a pack ends, so what
/// follows it would be decoded as the absent value.
#[test]
fn value_after_pack() {
    let value = Followed {
        inner: Packed {
            a: Some(1),
            b: None,
        },
        after: 42,
    };

    assert!(musli::storage::to_vec(&value).is_err());
    assert!(musli::packed::to_vec(&value).is_err());
}

#[test]
fn nested_packs() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Nested {
        inner: Packed,
        after: Option<u32>,
    }

    let nested = |a, b, after| Nested {
        inner: Packed { a, b },
        after,
    };

    musli::macros::assert_roundtrip_eq!(full, nested(Some(1), Some(2), Some(3)));
    musli::macros::assert_roundtrip_eq!(full, nested(Some(1), Some(2), None));
    musli::macros::assert_roundtrip_eq!(full, nested(Some(1), None, None));

    assert_rejected(nested(Some(1), None, Some(3)));
    assert_rejected(nested(None, None, Some(3)));
}

#[test]
fn nested_options() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Nested {
        value: Option<Option<u32>>,
    }

    let bytes = |value| musli::storage::to_vec(&Nested { value });

    assert_eq!(bytes(Some(Some(1))).unwrap(), [1]);
    assert_eq!(bytes(None).unwrap(), []);

    assert_rejected(Nested { value: Some(None) });
    assert!(musli::packed::to_vec(&Some(None::<u32>)).is_err());

    // Something which is present but empty.
    assert!(musli::packed::to_vec(&Some(Packed { a: None, b: None })).is_err());
}

#[test]
fn present_but_empty() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Empty {}

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Last {
        value: Option<Empty>,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct NotLast {
        value: Option<Empty>,
        after: u32,
    }

    musli::macros::assert_roundtrip_eq!(full, Last { value: None });
    assert_rejected(Last {
        value: Some(Empty {}),
    });

    musli::macros::assert_roundtrip_eq!(
        full,
        NotLast {
            value: Some(Empty {}),
            after: 42,
        }
    );
}

/// Something which does not take up any space can follow an absent value.
#[test]
fn empty_after_none() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Empty {}

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Struct {
        value: Option<u32>,
        #[musli(bytes)]
        array: [u8; 0],
        empty: Empty,
    }

    musli::macros::assert_roundtrip_eq!(
        full,
        Struct {
            value: None,
            array: [],
            empty: Empty {},
        }
    );
}

#[test]
fn sequences() {
    assert_packed_eq!(Vec<Option<u32>>, vec![Some(1), Some(2)]);
    assert_packed_eq!(Vec<Option<u32>>, vec![Some(1), None]);
    assert_packed_eq!(Vec<Option<u32>>, vec![None, None]);
    assert_packed_eq!((u32, Option<u32>), (1, None));
    assert!(musli::packed::to_vec(&vec![None, Some(5u32)]).is_err());
    assert!(musli::packed::to_vec(&(None::<u32>, 5u32)).is_err());

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Fields {
        #[musli(packed)]
        tuple: (Option<u32>, Option<u32>),
        #[musli(packed)]
        array: [Option<u32>; 2],
    }

    musli::macros::assert_roundtrip_eq!(
        upgrade_stable,
        Fields {
            tuple: (Some(1), None),
            array: [Some(1), None],
        }
    );

    assert_rejected(Fields {
        tuple: (None, Some(1)),
        array: [None, None],
    });

    assert_rejected(Fields {
        tuple: (Some(1), Some(1)),
        array: [None, Some(1)],
    });
}

/// Markers are written outside of packed containers.
#[test]
fn not_packed() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct NotPacked {
        a: Option<Option<u32>>,
        b: Option<u32>,
    }

    for (a, b) in [(None, Some(5)), (Some(None), Some(5)), (Some(None), None)] {
        let value = NotPacked { a, b };

        let bytes = musli::storage::to_vec(&value).unwrap();
        assert_eq!(musli::storage::from_slice::<NotPacked>(&bytes), Ok(value));
    }
}

#[test]
fn error_message() {
    let error = musli::storage::to_vec(&Packed {
        a: None,
        b: Some(5),
    })
    .unwrap_err();

    assert_eq!(
        error.to_string(),
        "Nothing can be encoded after an optional value which is `None` in a packed container, \
         since it would be decoded as that value"
    );
}

/// What follows a pack outside of it is only a problem if it takes up space.
#[test]
fn empty_after_pack() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Empty {}

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Present {
        value: Option<Empty>,
    }

    let none = || Packed { a: None, b: None };
    let some = |a, b| Packed { a, b };

    let value = vec![none(), none()];
    let bytes = musli::storage::to_vec(&value).unwrap();
    assert_eq!(bytes, [2]);
    assert_eq!(musli::storage::from_slice(&bytes), Ok(value));

    let value = vec![some(Some(1), Some(2)), some(Some(3), None), none()];
    let bytes = musli::storage::to_vec(&value).unwrap();
    assert_eq!(bytes, [3, 1, 2, 3]);
    assert_eq!(musli::storage::from_slice(&bytes), Ok(value));

    assert!(musli::storage::to_vec(&vec![none(), some(Some(1), None)]).is_err());
    assert!(musli::storage::to_vec(&vec![(none(), 1u32), (none(), 2u32)]).is_err());
    assert!(musli::storage::to_vec(&(none(), None::<u32>)).is_err());
    assert!(musli::storage::to_vec(&(none(), String::new())).is_err());

    let present = || Present {
        value: Some(Empty {}),
    };

    let value = (present(), 1u32);
    let bytes = musli::storage::to_vec(&value).unwrap();
    assert_eq!(musli::storage::from_slice(&bytes), Ok(value));
    assert!(musli::storage::to_vec(&(1u32, present())).is_err());
    assert!(musli::storage::to_vec(&(present(), none())).is_err());
}

/// Values are told apart in the same way by every kind of writer.
#[test]
fn writers() {
    #[track_caller]
    fn check<T>(value: &T, expected: Option<&[u8]>)
    where
        T: Debug + Encode<Binary>,
    {
        let mut buf = Vec::new();
        let result = musli::storage::encode(&mut buf, value);
        assert_eq!(result.is_ok().then_some(&buf[..]), expected, "vec");

        let mut buf = [0; 16];
        let result = musli::storage::encode(&mut buf[..], value);
        let written = result.ok().map(|remaining| &buf[..16 - remaining]);
        assert_eq!(written, expected, "slice");

        let mut buf = musli::fixed::FixedBytes::<16>::new();
        let result = musli::storage::encode(&mut buf, value);
        assert_eq!(result.is_ok().then_some(buf.as_slice()), expected, "fixed");

        let mut buf = Vec::new();
        let result = musli::storage::encode(musli::wrap::wrap(&mut buf), value);
        assert_eq!(result.is_ok().then_some(&buf[..]), expected, "io");
    }

    let packed = |a, b| Packed { a, b };

    check(&packed(Some(1), Some(2)), Some(&[1, 2]));
    check(&packed(Some(1), None), Some(&[1]));
    check(&packed(None, None), Some(&[]));
    check(&packed(None, Some(2)), None);
    check(&(1u32, packed(Some(2), None)), Some(&[2, 1, 2]));
    check(&(packed(Some(1), Some(2)), 3u32), Some(&[2, 1, 2, 3]));
    check(&(packed(Some(1), None), 3u32), None);
    check(&(packed(None, None), packed(None, None)), Some(&[2]));
}
