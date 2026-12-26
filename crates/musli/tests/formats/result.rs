//! Tests for encoding and decoding `Result`.

use anyhow::Result;
use musli::mode::{Binary, Text};

type Value = core::result::Result<u32, String>;

fn ok() -> Value {
    Ok(42)
}

fn err() -> Value {
    Err(String::from("no"))
}

/// What is written has to stay the same, so that data which is already stored
/// can be read.
#[test]
fn stored_format() -> Result<()> {
    macro_rules! test {
        ($format:ident, $mode:ty, $ok:expr, $err:expr) => {{
            let encoding = musli::$format::Encoding::new().with_mode::<$mode>();

            for (value, expected) in [(ok(), &$ok[..]), (err(), &$err[..])] {
                assert_eq!(encoding.to_vec(&value)?, expected);
                assert_eq!(encoding.from_slice::<Value>(expected)?, value);
            }
        }};
    }

    test!(storage, Binary, [0, 42], [1, 2, b'n', b'o']);
    test!(
        storage,
        Text,
        [2, b'O', b'k', 42],
        [3, b'E', b'r', b'r', 2, b'n', b'o']
    );
    test!(wire, Binary, [130, 192, 234], [130, 193, 66, b'n', b'o']);
    test!(json, Text, br#"{"Ok":42}"#, br#"{"Err":"no"}"#);
    test!(json, Binary, br#"{"0":42}"#, br#"{"1":"no"}"#);
    test!(
        sqlite_jsonb,
        Text,
        b"\x6c\x27Ok\x2342",
        b"\x7c\x37Err\x27no"
    );

    #[cfg(target_pointer_width = "64")]
    test!(
        descriptive,
        Binary,
        [228, 89, 0, 85, 42],
        [228, 89, 1, 194, b'n', b'o']
    );

    // The tag has the width and byte order of a `usize`.
    let data = musli::packed::to_vec(&ok())?;
    assert_eq!(data[..size_of::<usize>()], 0usize.to_ne_bytes());
    assert_eq!(data[size_of::<usize>()..], 42u32.to_ne_bytes());
    assert_eq!(musli::packed::from_slice::<Value>(&data)?, ok());

    let data = musli::packed::to_vec(&err())?;
    assert_eq!(data[..size_of::<usize>()], 1usize.to_ne_bytes());
    assert_eq!(musli::packed::from_slice::<Value>(&data)?, err());
    Ok(())
}

#[test]
fn unknown_variant() {
    assert!(musli::storage::from_slice::<Value>(&[2, 42]).is_err());
    assert!(musli::json::from_str::<Value>(r#"{"Other":42}"#).is_err());
}
