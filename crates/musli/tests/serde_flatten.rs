//! Types with a flattened field are serialized as maps of unknown length.

use std::collections::BTreeMap;

use musli::{Decode, Encode};

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Flat {
    a: u32,
    #[serde(flatten)]
    rest: BTreeMap<String, u32>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Outer {
    #[musli(with = musli::serde)]
    flat: Flat,
}

fn outer() -> Outer {
    Outer {
        flat: Flat {
            a: 1,
            rest: BTreeMap::from([(String::from("b"), 2), (String::from("c"), 3)]),
        },
    }
}

#[test]
fn json() {
    let json = musli::json::to_string(&outer()).unwrap();
    assert_eq!(json, r#"{"flat":{"a":1,"b":2,"c":3}}"#);
    assert_eq!(musli::json::from_str::<Outer>(&json).unwrap(), outer());
}

#[test]
fn sqlite_jsonb() {
    let bytes = musli::sqlite_jsonb::to_vec(&outer()).unwrap();
    assert_eq!(
        musli::sqlite_jsonb::from_slice::<Outer>(&bytes).unwrap(),
        outer()
    );
}

/// Formats which store the length of a map cannot encode it.
#[test]
fn length_is_required() {
    const EXPECTED: &str = "Format cannot handle maps with an unknown number of entries";

    let error = musli::storage::to_vec(&outer()).unwrap_err();
    assert_eq!(error.to_string(), EXPECTED);
    let error = musli::wire::to_vec(&outer()).unwrap_err();
    assert_eq!(error.to_string(), EXPECTED);
    let error = musli::descriptive::to_vec(&outer()).unwrap_err();
    assert_eq!(error.to_string(), EXPECTED);
}
