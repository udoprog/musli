//! Tests for encoding and decoding paths and OS strings.

#![cfg(unix)]

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::Result;
use musli::mode::{Binary, Text};

/// What is written has to stay the same, so that data which is already stored
/// can be read.
#[test]
fn stored_format() -> Result<()> {
    macro_rules! test {
        ($format:ident, $mode:ty, $expected:expr) => {{
            let encoding = musli::$format::Encoding::new().with_mode::<$mode>();
            let expected = &$expected[..];

            let path = PathBuf::from("/a");
            assert_eq!(encoding.to_vec(&path)?, expected);
            assert_eq!(encoding.from_slice::<PathBuf>(expected)?, path);

            let string = OsString::from("/a");
            assert_eq!(encoding.to_vec(&string)?, expected);
            assert_eq!(encoding.from_slice::<OsString>(expected)?, string);
        }};
    }

    test!(storage, Binary, [0, 2, b'/', b'a']);
    test!(storage, Text, b"\x04unix\x02/a");
    test!(json, Text, br#"{"unix":[47,97]}"#);
    test!(json, Binary, br#"{"0":[47,97]}"#);
    Ok(())
}
