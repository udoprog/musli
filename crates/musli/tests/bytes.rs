use std::collections::VecDeque;

use musli::compat::Bytes;
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Decode, Encode)]
struct Container {
    #[musli(bytes)]
    vec: Vec<u8>,
    #[musli(bytes)]
    vec_deque: VecDeque<u8>,
    #[musli(bytes)]
    boxed: Box<[u8]>,
}

#[test]
fn container() {
    musli::macros::assert_roundtrip_eq!(
        full,
        Container {
            vec: vec![0, 1, 2, 3],
            vec_deque: VecDeque::from([0, 1, 2, 3]),
            boxed: Box::from([0, 1, 2, 3]),
        },
        json = r#"{"vec":[0,1,2,3],"vec_deque":[0,1,2,3],"boxed":[0,1,2,3]}"#
    );
}

#[derive(Debug, PartialEq, Decode, Encode)]
#[allow(dead_code)]
struct ContainerBorrowed<'de> {
    #[musli(bytes)]
    bytes: &'de [u8],
}

#[derive(Debug, PartialEq, Encode, Decode)]
pub struct BytesCompat {
    pub empty_bytes: Bytes<[u8; 0]>,
}

#[test]
fn bytes_compat() {
    musli::macros::assert_roundtrip_eq!(
        full,
        BytesCompat {
            empty_bytes: Bytes([]),
        }
    );
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Array {
    #[musli(bytes)]
    array: [u8; 4],
}

/// The number of items in a JSON array is up to whoever wrote the document, so
/// any other length than the expected one has to be an error.
#[test]
fn json_array_length() {
    use musli::json;

    assert_eq!(
        json::from_str::<Array>(r#"{"array":[1,2,3,4]}"#).unwrap(),
        Array {
            array: [1, 2, 3, 4]
        }
    );

    for (items, len) in [
        ("", 0),
        ("1,2,3", 3),
        ("1,2,3,4,5", 5),
        ("1,2,3,4,5,6", 6),
        // What is left over does not have to be a byte.
        (r#"1,2,3,4,{"a":[5]},"b""#, 6),
    ] {
        let error = json::from_str::<Array>(&format!(r#"{{"array":[{items}]}}"#)).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("Array with length {len} does not have the expected 4 number of elements"),
        );
    }
}

/// In binary mode, IP addresses are arrays of bytes.
#[test]
fn json_ip_addr_length() {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use musli::json::Encoding;
    use musli::mode::Binary;

    const ENCODING: Encoding<Binary> = Encoding::new().with_mode();

    let v4 = Ipv4Addr::new(1, 2, 3, 4);
    assert_eq!(ENCODING.from_str::<Ipv4Addr>("[1,2,3,4]").unwrap(), v4);
    assert!(ENCODING.from_str::<Ipv4Addr>("[1,2,3]").is_err());
    assert!(ENCODING.from_str::<Ipv4Addr>("[1,2,3,4,5]").is_err());
    assert!(ENCODING.from_str::<Ipv4Addr>("[1,2,3,4,5,6]").is_err());

    let v6 = Ipv6Addr::LOCALHOST;
    let string = ENCODING.to_string(&v6).unwrap();
    assert_eq!(ENCODING.from_str::<Ipv6Addr>(&string).unwrap(), v6);

    let long = string.replace(']', ",2]");
    assert!(ENCODING.from_str::<Ipv6Addr>(&long).is_err());
}
