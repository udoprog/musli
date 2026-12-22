#![cfg(feature = "test")]

use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize))]
pub enum Enum {
    Variant1,
    Variant2,
    Variant3,
    Variant4,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize))]
pub enum EnumDefault {
    #[musli(name = 3)]
    Variant4,
    #[musli(default)]
    Fallback,
}

#[test]
fn enum_default() {
    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant1,
        EnumDefault::Fallback,
        json = r#"0"#,
    );

    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant2,
        EnumDefault::Fallback,
        json = r#"1"#,
    );

    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant3,
        EnumDefault::Fallback,
        json = r#"2"#,
    );

    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant4,
        EnumDefault::Variant4,
        json = r#"3"#,
    );
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize))]
pub enum EnumPattern {
    Variant1,
    #[musli(pattern = 1..=2)]
    Fallback,
    #[musli(name = 3)]
    Variant4,
}

#[test]
fn enum_pattern() {
    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant1,
        EnumPattern::Variant1,
        json = r#"0"#,
    );

    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant2,
        EnumPattern::Fallback,
        json = r#"1"#,
    );

    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant3,
        EnumPattern::Fallback,
        json = r#"2"#,
    );

    musli::macros::assert_decode_eq!(
        upgrade_stable,
        Enum::Variant4,
        EnumPattern::Variant4,
        json = r#"3"#,
    );
}

#[derive(Debug, PartialEq, Encode)]
#[musli(tag = "type")]
enum Internal {
    #[musli(name_all = "name")]
    Known {
        a: u32,
    },
    Other {
        a: u32,
        b: Vec<u32>,
    },
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
enum InternalFallback {
    #[musli(name_all = "name")]
    Known { a: u32 },
    #[musli(default)]
    Unknown,
}

#[derive(Debug, PartialEq, Encode)]
struct Outer<T> {
    value: T,
    after: u32,
}

#[derive(Debug, PartialEq, Decode)]
struct OuterFallback<T> {
    value: T,
    after: u32,
}

#[test]
fn internally_tagged() {
    musli::macros::assert_decode_eq!(
        descriptive,
        Outer {
            value: Internal::Known { a: 1 },
            after: 42
        },
        OuterFallback {
            value: InternalFallback::Known { a: 1 },
            after: 42
        },
        json = r#"{"value":{"type":"Known","a":1},"after":42}"#
    );

    musli::macros::assert_decode_eq!(
        descriptive,
        Outer {
            value: Internal::Other {
                a: 1,
                b: vec![1, 2]
            },
            after: 42
        },
        OuterFallback {
            value: InternalFallback::Unknown,
            after: 42
        },
        json = r#"{"value":{"type":"Other","a":1,"b":[1,2]},"after":42}"#
    );

    musli::macros::assert_decode_eq!(
        descriptive,
        Outer {
            value: Internal::Empty,
            after: 42
        },
        OuterFallback {
            value: InternalFallback::Unknown,
            after: 42
        },
        json = r#"{"value":{"type":"Empty"},"after":42}"#
    );

    musli::macros::assert_roundtrip_eq!(
        descriptive,
        InternalFallback::Unknown,
        json = r#"{"type":"Unknown"}"#
    );

    // A missing tag is still an error.
    assert!(musli::json::from_str::<InternalFallback>(r#"{"a":1}"#).is_err());
}

#[derive(Debug, PartialEq, Encode)]
#[musli(tag = "type", content = "content")]
enum Adjacent {
    Known { a: u32 },
    Other { a: u32, b: Vec<u32> },
    Empty,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type", content = "content")]
enum AdjacentFallback {
    Known {
        a: u32,
    },
    #[musli(default)]
    Unknown,
}

#[test]
fn adjacently_tagged() {
    musli::macros::assert_decode_eq!(
        descriptive,
        Outer {
            value: Adjacent::Known { a: 1 },
            after: 42
        },
        OuterFallback {
            value: AdjacentFallback::Known { a: 1 },
            after: 42
        },
        json = r#"{"value":{"type":"Known","content":{"a":1}},"after":42}"#
    );

    musli::macros::assert_decode_eq!(
        descriptive,
        Outer {
            value: Adjacent::Other {
                a: 1,
                b: vec![1, 2]
            },
            after: 42
        },
        OuterFallback {
            value: AdjacentFallback::Unknown,
            after: 42
        },
        json = r#"{"value":{"type":"Other","content":{"a":1,"b":[1,2]}},"after":42}"#
    );

    musli::macros::assert_decode_eq!(
        descriptive,
        Outer {
            value: Adjacent::Empty,
            after: 42
        },
        OuterFallback {
            value: AdjacentFallback::Unknown,
            after: 42
        },
        json = r#"{"value":{"type":"Empty","content":{}},"after":42}"#
    );

    musli::macros::assert_roundtrip_eq!(
        descriptive,
        AdjacentFallback::Unknown,
        json = r#"{"type":"Unknown","content":{}}"#
    );
}

#[test]
fn adjacently_tagged_without_content() {
    for json in [
        r#"[{"type":"Other"},42]"#,
        r#"[{"type":"Unknown"},42]"#,
        r#"[{"ignored":[1],"type":"Other","more":{}},42]"#,
    ] {
        assert_eq!(
            musli::json::from_str::<(AdjacentFallback, u32)>(json).unwrap(),
            (AdjacentFallback::Unknown, 42),
            "{json}"
        );
    }

    // A known variant needs its content, and a missing tag is still an error.
    for json in [
        r#"{"type":"Known"}"#,
        r#"{}"#,
        r#"{"content":{"a":1},"type":"Other"}"#,
    ] {
        assert!(
            musli::json::from_str::<AdjacentFallback>(json).is_err(),
            "{json}"
        );
    }
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize), tag = 10)]
enum InternalNumber {
    #[musli(name = 1)]
    Known(u32),
    #[musli(name = 2, default)]
    Unknown,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = usize), tag = 10, content = 20)]
enum AdjacentNumber {
    #[musli(name = 1)]
    Known(u32),
    #[musli(name = 2, default)]
    Unknown,
}

#[test]
fn numerical_tags() {
    let json = musli::json::to_string(&InternalNumber::Known(5)).unwrap();
    assert_eq!(
        musli::json::from_str::<InternalNumber>(&json).unwrap(),
        InternalNumber::Known(5)
    );
    assert_eq!(
        musli::json::from_str::<InternalNumber>(r#"{"10":3,"0":[]}"#).unwrap(),
        InternalNumber::Unknown
    );

    let json = musli::json::to_string(&AdjacentNumber::Known(5)).unwrap();
    assert_eq!(
        musli::json::from_str::<AdjacentNumber>(&json).unwrap(),
        AdjacentNumber::Known(5)
    );

    for json in [r#"{"10":3,"20":[1]}"#, r#"{"10":3}"#, r#"{"10":2}"#] {
        assert_eq!(
            musli::json::from_str::<AdjacentNumber>(json).unwrap(),
            AdjacentNumber::Unknown,
            "{json}"
        );
    }
}

#[test]
fn missing_adjacent_tag() {
    let error = musli::json::from_str::<AdjacentFallback>(r#"{"content":{}}"#).unwrap_err();
    assert!(
        error
            .to_string()
            .contains(r#"Type AdjacentFallback is missing adjacent tag "type""#),
        "{error}"
    );

    let error = musli::json::from_str::<AdjacentNumber>(r#"{"20":{}}"#).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Type AdjacentNumber is missing adjacent tag 10"),
        "{error}"
    );
}
