#![cfg(feature = "test")]

//! Which documents are valid JSON does not depend on what they are decoded into,
//! so the same documents are decoded into types, into a [`Value`], and skipped
//! over.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;

use musli::alloc::Global;
use musli::mode::Text;
use musli::value::Value;
use musli::{Allocator, Decode, Decoder, Encode, json};

/// Skips over whatever it is decoded from.
#[derive(Debug)]
struct Skipped;

impl<'de, M, A> Decode<'de, M, A> for Skipped
where
    A: Allocator,
{
    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de>,
    {
        decoder.skip()?;
        Ok(Skipped)
    }
}

/// Decodes from an object where other fields are skipped over.
#[derive(Debug, PartialEq, Encode, Decode)]
struct Known {
    known: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Pair {
    a: u32,
    b: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
enum Variant {
    Tuple(u32),
    Struct { a: u32 },
}

const VALID: &[&str] = &[
    "null",
    "true",
    "false",
    "0",
    "-0",
    "10",
    "-10",
    "1.5",
    "-0.5",
    "0.0",
    "1e3",
    "1E+3",
    "1.5e-3",
    "0e50",
    // Not valid according to the specification, but accepted.
    "1.",
    r#""""#,
    r#""a""#,
    r#""\"\\\/\b\f\n\r\t\u00e4\ud83d\ude00""#,
    "\"\u{7f}\u{e4}\"",
    "[]",
    "[ ]",
    "[1]",
    "[1,2]",
    " [ 1 , 2 ] ",
    "\t[\r\n1\t,\r\n2]\n",
    "[[],[[]],{}]",
    r#"[1,"a",null,true,{"a":[]}]"#,
    "{}",
    "{ }",
    r#"{"a":1}"#,
    r#"{"a":1,"b":2}"#,
    r#" { "a" : 1 , "b" : 2 } "#,
    r#"{"a":{"b":{}},"c":[{"d":1},{"e":2}]}"#,
    r#"{"":0}"#,
];

const INVALID: &[&str] = &[
    "",
    " ",
    // Commas.
    ",",
    "[,]",
    "[1 2]",
    "[1,,2]",
    "[1,]",
    "[1,,]",
    "[,1]",
    "[1,2,]",
    "[[1] [2]]",
    "[[1,],2]",
    r#"["a""b"]"#,
    "[truefalse]",
    "{,}",
    r#"{"a":1 "b":2}"#,
    r#"{"a":1"b":2}"#,
    r#"{"a":1,}"#,
    r#"{"a":1,,"b":2}"#,
    r#"{,"a":1}"#,
    r#"{"a":{} "b":2}"#,
    r#"{"a":[1,],"b":2}"#,
    r#"[{"a":1,}]"#,
    r#"[{"a":1}{"b":1}]"#,
    // Other structure.
    "[",
    "]",
    "[1",
    "[1,",
    "[1}",
    "{",
    "}",
    r#"{"a""#,
    r#"{"a"}"#,
    r#"{"a":}"#,
    r#"{"a":1"#,
    r#"{"a":1]"#,
    r#"{"a" 1}"#,
    r#"{"a"::1}"#,
    r#"{"a","b"}"#,
    "{1:1}",
    "{a:1}",
    r#"["a":1]"#,
    "1 2",
    "[1] [2]",
    "1,",
    // Literals.
    "nul",
    "nulll",
    "True",
    "undefined",
    // Numbers.
    "-",
    "+1",
    "007",
    "-007",
    "00",
    ".5",
    "-.5",
    ".",
    "0x1f",
    "1e",
    "1e+",
    "1.5.2",
    "1a",
    "--1",
    "NaN",
    "-NaN",
    "inf",
    "-inf",
    "Infinity",
    "-Infinity",
    // Strings.
    r#"""#,
    r#""a"#,
    "'a'",
    r#""\x41""#,
    r#""\u12""#,
    r#""\u12g4""#,
    r#""\ud83d""#,
    r#""\ude00""#,
    "\"\n\"",
    "\"\u{1}\"",
    // Comments.
    "/**/1",
    "1//",
    // A byte order mark.
    "\u{feff}1",
];

#[track_caller]
fn assert_valid<T>(string: &str)
where
    T: for<'de> Decode<'de, Text, Global>,
{
    if let Err(error) = json::from_str::<T>(string) {
        panic!("{string:?} is valid: {error}");
    }

    if let Err(error) = json::from_slice::<T>(string.as_bytes()) {
        panic!("{string:?} is valid as bytes: {error}");
    }
}

#[track_caller]
fn assert_invalid<T>(string: &str)
where
    T: Debug + for<'de> Decode<'de, Text, Global>,
{
    if let Ok(value) = json::from_str::<T>(string) {
        panic!("{string:?} is not valid, but decoded to {value:?}");
    }

    if let Ok(value) = json::from_slice::<T>(string.as_bytes()) {
        panic!("{string:?} is not valid as bytes, but decoded to {value:?}");
    }
}

#[test]
fn valid_documents() {
    for string in VALID {
        assert_valid::<Value<Global>>(string);
        assert_valid::<Skipped>(string);
        assert_valid::<Known>(&format!(r#"{{"skipped":{string},"known":1}}"#));
        assert_valid::<Known>(&format!(r#"{{"known":1,"skipped":{string}}}"#));
        assert_valid::<Vec<Value<Global>>>(&format!("[{string},{string}]"));
    }
}

#[test]
fn invalid_documents() {
    for string in INVALID {
        assert_invalid::<Value<Global>>(string);
        assert_invalid::<Skipped>(string);
        assert_invalid::<Known>(&format!(r#"{{"skipped":{string},"known":1}}"#));
        assert_invalid::<Known>(&format!(r#"{{"known":1,"skipped":{string}}}"#));
    }
}

/// Every short sequence of tokens, compared with a straightforward
/// implementation of the grammar.
#[test]
fn every_short_document() {
    const TOKENS: [&str; 8] = ["[", "]", "{", "}", ",", ":", "1", "\"a\""];
    const LEN: u32 = if cfg!(miri) { 2 } else { 6 };

    fn value<'a, 'b>(tokens: &'a [&'b str]) -> Option<&'a [&'b str]> {
        let (&first, mut rest) = tokens.split_first()?;

        let close = match first {
            "1" | "\"a\"" => return Some(rest),
            "[" => "]",
            "{" => "}",
            _ => return None,
        };

        if rest.first() == Some(&close) {
            return Some(&rest[1..]);
        }

        loop {
            if first == "{" {
                rest = rest.strip_prefix(&["\"a\"", ":"])?;
            }

            rest = value(rest)?;

            let (&next, tail) = rest.split_first()?;
            rest = tail;

            if next == close {
                return Some(rest);
            }

            if next != "," {
                return None;
            }
        }
    }

    for len in 1..=LEN {
        for mut n in 0..TOKENS.len().pow(len) {
            let mut tokens = Vec::new();

            for _ in 0..len {
                tokens.push(TOKENS[n % TOKENS.len()]);
                n /= TOKENS.len();
            }

            let string = tokens.join(" ");
            let expected = matches!(value(&tokens), Some([]));

            let actual = json::from_str::<Value<Global>>(&string).is_ok();
            assert_eq!(actual, expected, "{string} as a value");

            let actual = json::from_str::<Skipped>(&string).is_ok();
            assert_eq!(actual, expected, "{string} when skipped");
        }
    }
}

#[test]
fn typed_commas() {
    assert_valid::<Vec<u32>>("[]");
    assert_valid::<Vec<u32>>("[1, 2]");
    assert_valid::<(u32, u32)>("[1, 2]");
    assert_valid::<Vec<Vec<u32>>>("[[1, 2], [], [3]]");

    for string in ["[1 2]", "[1,,2]", "[1,2,]", "[,1,2]", "[1,2,,]"] {
        assert_invalid::<Vec<u32>>(string);
        assert_invalid::<(u32, u32)>(string);
        assert_invalid::<Vec<Vec<u32>>>(&format!("[{string}]"));
        // The rest of the items are skipped over.
        assert_invalid::<(u32,)>(string);
    }

    assert_invalid::<Vec<String>>(r#"["a""b"]"#);
    assert_invalid::<Vec<bool>>("[truefalse]");

    let string = r#"{"a":1, "b":2}"#;
    assert_valid::<Pair>(string);
    assert_valid::<HashMap<String, u32>>(string);

    for string in [
        r#"{"a":1 "b":2}"#,
        r#"{"a":1"b":2}"#,
        r#"{"a":1,,"b":2}"#,
        r#"{"a":1,"b":2,}"#,
        r#"{,"a":1,"b":2}"#,
    ] {
        assert_invalid::<Pair>(string);
        assert_invalid::<HashMap<String, u32>>(string);
    }

    assert_valid::<Variant>(r#"{"Tuple":{"0":1}}"#);
    assert_valid::<Variant>(r#"{"Struct":{"a":1}}"#);

    for string in [
        r#"{"Tuple":{"0":1,}}"#,
        r#"{"Tuple":{"0":1},}"#,
        r#"{"Struct":{"a":1,}}"#,
        r#"{"Struct":{"a":1},}"#,
    ] {
        assert_invalid::<Variant>(string);
    }
}

#[test]
fn comma_errors() {
    #[track_caller]
    fn test<T>(string: &str, expected: &str)
    where
        T: Debug + for<'de> Decode<'de, Text, Global>,
    {
        let error = json::from_str::<T>(string).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }

    let expected = "Expected `,` or closing bracket `]`, but found <number>";
    test::<Vec<u32>>("[1 2]", expected);
    let expected = "Expected value, but found `]`";
    test::<Vec<u32>>("[1,]", expected);
    let expected = "Expected `,` or closing brace `}`, but found `\"`";
    test::<Pair>(r#"{"a":1 "b":2}"#, expected);
    let expected = "Expected object key, but found `}`";
    test::<Pair>(r#"{"a":1,"b":2,}"#, expected);
}

/// The grammar of a number is the same wherever it is.
#[test]
fn typed_floats() {
    #[derive(Debug, Decode)]
    #[allow(dead_code)]
    struct Field {
        f32: f32,
        f64: f64,
    }

    fn positions(number: &str) -> [String; 3] {
        [
            format!("[{number},{number}]"),
            format!(r#"{{"f32":{number},"f64":{number}}}"#),
            format!(r#"{{"f64" : {number} , "f32" : {number} }}"#),
        ]
    }

    for number in ["0", "-0", "1", "1.", "-1.5", "0.5", "1e3", "1.5E-3"] {
        assert_valid::<f32>(number);
        assert_valid::<f64>(number);
        assert_valid::<Option<f64>>(number);

        let [array, a, b] = positions(number);
        assert_valid::<Vec<f32>>(&array);
        assert_valid::<(f64, f64)>(&array);
        assert_valid::<Field>(&a);
        assert_valid::<Field>(&b);
    }

    for number in [
        "007",
        "-007",
        "00.5",
        "+1",
        "+.5",
        ".5",
        "-.5",
        ".",
        "-",
        "Infinity",
        "-Infinity",
        "infinity",
        "NaN",
        "nan",
        "inf",
        "-inf",
        "0x10",
        "1e",
    ] {
        assert_invalid::<f32>(number);
        assert_invalid::<f64>(number);
        assert_invalid::<Option<f64>>(number);

        let [array, a, b] = positions(number);
        assert_invalid::<Vec<f32>>(&array);
        assert_invalid::<(f64, f64)>(&array);
        assert_invalid::<Field>(&a);
        assert_invalid::<Field>(&b);
    }
}

/// Only the value of a number has to fit, not how it is written.
#[test]
fn typed_integers() {
    for number in ["0e50", "0.0e400", "0e-50", "0e99999999999"] {
        assert_eq!(json::from_str::<u8>(number).unwrap(), 0, "{number}");
        assert_eq!(json::from_str::<i32>(number).unwrap(), 0, "{number}");
    }

    assert_eq!(json::from_str::<u8>("1000e-2").unwrap(), 10);
    assert_invalid::<u8>("1001e-2");
    assert_invalid::<u8>("2560e-1");
}

#[test]
fn integer_keys() {
    let expected = HashMap::from([(12u32, 1u32)]);
    assert_eq!(
        json::from_str::<HashMap<u32, u32>>(r#"{"12":1}"#).unwrap(),
        expected
    );
    assert_eq!(
        json::from_str::<HashMap<u32, u32>>(r#"{ "\u0031\u0032" : 1 }"#).unwrap(),
        expected
    );
    assert_eq!(
        json::from_str::<HashMap<i64, u32>>(r#"{"-12":1}"#).unwrap(),
        HashMap::from([(-12, 1)])
    );

    for key in [
        "",
        " ",
        "12abc",
        "12 ",
        " 12",
        "\\n12",
        "0x1f",
        "012",
        "+12",
        "1.5",
        "12,",
        "a",
        "12\\u0000",
    ] {
        let string = format!(r#"{{"{key}":1}}"#);
        assert_invalid::<HashMap<u32, u32>>(&string);
        assert_invalid::<HashMap<i64, u32>>(&string);
        assert_invalid::<HashMap<u128, u32>>(&string);
    }

    assert_invalid::<HashMap<u8, u32>>(r#"{"256":1}"#);
    assert_invalid::<HashMap<u8, u32>>(r#"{"-1":1}"#);
}

/// The position of an error after an integer key is not affected by the key.
#[test]
fn integer_key_position() {
    let cx = musli::context::new().with_trace();

    let result: Result<HashMap<u32, u32>, _> =
        json::Encoding::new().from_str_with(&cx, r#"{"1234":x}"#);

    assert!(result.is_err());
    let report = cx.report().to_string();
    assert!(
        report.contains("(at byte 8)") || report.contains("(at bytes 8-9)"),
        "{report}"
    );
}

#[test]
fn char_keys() {
    let map = BTreeMap::from([('\n', 1u32), ('"', 2), ('a', 3), ('ä', 4), ('😀', 5)]);
    let string = json::to_string(&map).unwrap();
    assert_eq!(string, r#"{"\n":1,"\"":2,"a":3,"ä":4,"😀":5}"#);
    assert_eq!(json::from_str::<BTreeMap<char, u32>>(&string).unwrap(), map);

    assert_invalid::<BTreeMap<char, u32>>(r#"{"":1}"#);
    assert_invalid::<BTreeMap<char, u32>>(r#"{"ab":1}"#);
}

#[test]
fn bool_keys_are_not_supported() {
    assert!(json::to_string(&BTreeMap::from([(true, 1u32)])).is_err());
    assert_invalid::<BTreeMap<bool, u32>>(r#"{"true":1}"#);
}

#[test]
fn unit_is_null() {
    assert_valid::<()>("null");
    assert_valid::<Vec<()>>("[null,null]");

    for string in ["5", "true", "\"\"", "[]", "{}", "nul", ""] {
        assert_invalid::<()>(string);
    }
}

#[test]
fn negative_zero() {
    let value = json::from_str::<Value<Global>>("-0").unwrap();
    assert_eq!(value.as_f64().map(f64::to_bits), Some((-0.0f64).to_bits()));
    assert_eq!(json::to_string(&value).unwrap(), "-0.0");
    // It is still zero when an integer is asked for.
    assert_eq!(
        musli::value::decode::<i32>(&value).unwrap(),
        json::from_str::<i32>("-0").unwrap()
    );

    let value = json::from_str::<f64>("-0").unwrap();
    assert_eq!(value.to_bits(), (-0.0f64).to_bits());
}

#[test]
fn non_finite_floats_are_not_encoded() {
    #[derive(Encode)]
    struct Field {
        x: f64,
    }

    for (value, name) in [
        (f64::NAN, "NaN"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
    ] {
        let expected =
            format!("Cannot encode the float `{name}` since JSON has no representation for it");

        let error = json::to_string(&value).unwrap_err();
        assert_eq!(error.to_string(), expected);
        let error = json::to_string(&(value as f32)).unwrap_err();
        assert_eq!(error.to_string(), expected);

        assert!(json::to_string(&Field { x: value }).is_err());
        assert!(json::to_string_pretty(&vec![Some(value)]).is_err());
        assert!(json::to_string(&Value::<Global>::from(value)).is_err());
    }

    assert_eq!(
        json::to_string(&Field { x: f64::MAX }).unwrap(),
        "{\"x\":1.7976931348623157e308}"
    );
}
