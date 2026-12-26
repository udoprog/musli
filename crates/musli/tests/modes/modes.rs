use musli::json::Encoding;
use musli::{Decode, Encode};

enum Alt {}

#[derive(Decode, Encode)]
#[musli(mode = Alt, packed)]
struct Word<'a> {
    text: &'a str,
    teineigo: bool,
}

const CONFIG: Encoding = Encoding::new();
const ALT_CONFIG: Encoding<Alt> = Encoding::new().with_mode();

#[test]
fn alt_serialization() {
    let word = Word {
        text: "あります",
        teineigo: true,
    };

    let out = CONFIG.to_string(&word).unwrap();
    assert_eq!(out, r#"{"text":"あります","teineigo":true}"#);

    let out = ALT_CONFIG.to_string(&word).unwrap();
    assert_eq!(out, r#"["あります",true]"#);
}

enum One {}
enum Two {}

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(mode = One, name_all = "name")]
#[musli(mode = Two, name_all = "PascalCase")]
struct TwoModes {
    first_field: u32,
    #[musli(mode = One, name = "one")]
    #[musli(mode = Two, name = "two")]
    second_field: u32,
}

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(mode = One, name_all = "snake_case")]
#[musli(mode = Two, name_all = "kebab-case", tag = "type")]
enum TwoModesEnum {
    #[musli(mode = One, name_all = "name")]
    #[musli(mode = Two, name_all = "SCREAMING_SNAKE_CASE")]
    FirstVariant { first_field: u32 },
    #[musli(mode = One, name = "one", packed)]
    #[musli(mode = Two, name = "two", name_all = "name")]
    SecondVariant {
        a: u32,
        #[musli(mode = Two, skip)]
        b: u32,
    },
}

const ONE: Encoding<One> = Encoding::new().with_mode();
const TWO: Encoding<Two> = Encoding::new().with_mode();

#[track_caller]
fn check<T>(value: T, one: &str, two: &str, text: &str)
where
    T: core::fmt::Debug + PartialEq,
    T: Encode<One> + Encode<Two> + Encode<musli::mode::Text>,
    T: for<'de> Decode<'de, One, musli::alloc::Global>,
    T: for<'de> Decode<'de, Two, musli::alloc::Global>,
    T: for<'de> Decode<'de, musli::mode::Text, musli::alloc::Global>,
{
    assert_eq!(ONE.to_string(&value).unwrap(), one);
    assert_eq!(ONE.from_str::<T>(one).unwrap(), value);
    assert_eq!(TWO.to_string(&value).unwrap(), two);
    assert_eq!(TWO.from_str::<T>(two).unwrap(), value);
    assert_eq!(CONFIG.to_string(&value).unwrap(), text);
    assert_eq!(CONFIG.from_str::<T>(text).unwrap(), value);
}

#[test]
fn two_custom_modes() {
    check(
        TwoModes {
            first_field: 1,
            second_field: 2,
        },
        r#"{"first_field":1,"one":2}"#,
        r#"{"FirstField":1,"two":2}"#,
        r#"{"first_field":1,"second_field":2}"#,
    );

    check(
        TwoModesEnum::FirstVariant { first_field: 1 },
        r#"{"first_variant":{"first_field":1}}"#,
        r#"{"type":"first-variant","FIRST_FIELD":1}"#,
        r#"{"FirstVariant":{"first_field":1}}"#,
    );

    check(
        TwoModesEnum::SecondVariant { a: 1, b: 0 },
        r#"{"one":[1,0]}"#,
        r#"{"type":"two","a":1}"#,
        r#"{"SecondVariant":{"a":1,"b":0}}"#,
    );
}

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(mode = musli::mode::Text, name_all = "PascalCase")]
struct QualifiedMode {
    first_field: u32,
    #[musli(Text, name = "second")]
    second_field: u32,
}

#[test]
fn qualified_default_mode() {
    let value = QualifiedMode {
        first_field: 1,
        second_field: 2,
    };

    let json = r#"{"FirstField":1,"second":2}"#;
    assert_eq!(CONFIG.to_string(&value).unwrap(), json);
    assert_eq!(CONFIG.from_str::<QualifiedMode>(json).unwrap(), value);

    // The binary mode is unaffected.
    let bytes = musli::storage::to_vec(&value).unwrap();
    assert_eq!(
        musli::storage::from_slice::<QualifiedMode>(&bytes).unwrap(),
        value
    );
    assert_eq!(bytes, [2, 0, 1, 1, 2]);
}
