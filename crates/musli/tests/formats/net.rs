//! Tests for encoding and decoding network addresses.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};

use anyhow::Result;
use musli::mode::{Binary, Text};

const IP4: IpAddr = IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4));
const IP6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);

fn socket4() -> SocketAddr {
    SocketAddr::new(IP4, 80)
}

fn socket6() -> SocketAddr {
    SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 80, 0, 7))
}

/// In text modes an address is the same string regardless of whether its family
/// is known by its type.
#[test]
fn text_format() -> Result<()> {
    macro_rules! test {
        ($ty:ty, $value:expr, $expected:literal) => {{
            let value: $ty = $value;
            let encoding = musli::json::Encoding::new().with_mode::<Text>();
            assert_eq!(encoding.to_string(&value)?, $expected);
            assert_eq!(encoding.from_str::<$ty>($expected)?, value);

            let encoding = musli::storage::Encoding::new().with_mode::<Text>();
            let data = encoding.to_vec(&value)?;
            assert_eq!(data, encoding.to_vec(&value.to_string())?);
            assert_eq!(encoding.from_slice::<$ty>(&data)?, value);
        }};
    }

    test!(Ipv4Addr, Ipv4Addr::new(1, 2, 3, 4), r#""1.2.3.4""#);
    test!(IpAddr, IP4, r#""1.2.3.4""#);
    test!(IpAddr, IP6, r#""::1""#);
    test!(SocketAddr, socket4(), r#""1.2.3.4:80""#);
    test!(SocketAddr, socket6(), r#""[::1%7]:80""#);

    let encoding = musli::json::Encoding::new().with_mode::<Text>();
    assert!(encoding.from_str::<IpAddr>(r#""1.2.3""#).is_err());
    assert!(encoding.from_str::<SocketAddr>(r#""1.2.3.4""#).is_err());
    Ok(())
}

/// What is written has to stay the same, so that data which is already stored
/// can be read.
#[test]
fn binary_format() -> Result<()> {
    macro_rules! test {
        ($ty:ty, $value:expr, $expected:expr) => {{
            let value: $ty = $value;
            let encoding = musli::storage::Encoding::new().with_mode::<Binary>();
            assert_eq!(encoding.to_vec(&value)?, $expected);
            assert_eq!(encoding.from_slice::<$ty>(&$expected)?, value);
        }};
    }

    test!(IpAddr, IP4, [0, 1, 2, 3, 4]);
    test!(
        IpAddr,
        IP6,
        [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
    );
    test!(SocketAddr, socket4(), [0, 1, 2, 3, 4, 80]);
    test!(
        SocketAddr,
        socket6(),
        [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 80, 0, 7]
    );
    Ok(())
}
