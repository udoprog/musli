//! Tests for `#[musli(as = <path>)]` on a container.

use std::marker::PhantomData;
use std::net::Ipv4Addr;

use anyhow::Result;
use musli::alloc::Global;
use musli::mode::Binary;
use musli::{Decode, Encode};

enum Alt {}

/// A type which does not know of the custom mode.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
struct Foreign {
    id: u32,
    name: String,
}

/// A type which is named differently in the custom mode.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Alt, name_all = "name")]
struct Known {
    #[musli(mode = Alt, name = "alt")]
    value: u32,
}

fn foreign() -> Foreign {
    Foreign {
        id: 7,
        name: String::from("seven"),
    }
}

/// Test that a value round trips in the custom mode, and return it as JSON.
fn json<T>(value: &T) -> Result<String>
where
    T: Encode<Alt> + for<'de> Decode<'de, Alt, Global> + PartialEq + std::fmt::Debug,
{
    let encoding = musli::json::Encoding::new().with_mode::<Alt>();
    let string = encoding.to_string(value)?;
    assert_eq!(encoding.from_str::<T>(&string)?, *value);

    let encoding = musli::descriptive::Encoding::new().with_mode::<Alt>();
    let data = encoding.to_vec(value)?;
    assert_eq!(encoding.from_slice::<T>(&data)?, *value);
    Ok(string)
}

#[test]
fn structs() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, name_all = "name", as = Binary)]
    struct Struct {
        addr: Ipv4Addr,
        foreign: Vec<Foreign>,
        known: Known,
    }

    let value = Struct {
        addr: Ipv4Addr::LOCALHOST,
        foreign: vec![foreign()],
        known: Known { value: 1 },
    };

    // The names of the fields are still those of the custom mode.
    assert_eq!(
        json(&value)?,
        r#"{"addr":[127,0,0,1],"foreign":[{"0":7,"1":"seven"}],"known":{"0":1}}"#
    );

    // The default modes are not affected.
    assert_eq!(
        musli::json::to_string(&value)?,
        r#"{"addr":"127.0.0.1","foreign":[{"id":7,"name":"seven"}],"known":{"value":1}}"#
    );

    Ok(())
}

#[test]
fn tuple_structs() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, packed, as = Text)]
    struct Tuple(Ipv4Addr, Foreign);

    let value = Tuple(Ipv4Addr::LOCALHOST, foreign());
    assert_eq!(json(&value)?, r#"["127.0.0.1",{"id":7,"name":"seven"}]"#);
    Ok(())
}

#[test]
fn transparent() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, transparent, as = Text)]
    struct Transparent(Foreign);

    assert_eq!(json(&Transparent(foreign()))?, r#"{"id":7,"name":"seven"}"#);
    Ok(())
}

#[test]
fn enums() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, name_all = "name", as = Text)]
    enum Enum {
        Empty,
        #[musli(transparent)]
        Transparent(Foreign),
        #[musli(mode = Alt, packed)]
        Packed(Foreign, #[musli(mode = Alt, as = Alt)] Known),
        #[musli(mode = Alt, name_all = "name")]
        Named {
            foreign: Foreign,
        },
    }

    assert_eq!(json(&Enum::Empty)?, r#"{"Empty":{}}"#);
    assert_eq!(
        json(&Enum::Transparent(foreign()))?,
        r#"{"Transparent":{"id":7,"name":"seven"}}"#
    );
    assert_eq!(
        json(&Enum::Packed(foreign(), Known { value: 1 }))?,
        r#"{"Packed":[{"id":7,"name":"seven"},{"alt":1}]}"#
    );
    assert_eq!(
        json(&Enum::Named { foreign: foreign() })?,
        r#"{"Named":{"foreign":{"id":7,"name":"seven"}}}"#
    );
    Ok(())
}

#[test]
fn overrides() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, packed, as = Binary)]
    struct Struct {
        default: Foreign,
        #[musli(mode = Alt, as = Text)]
        text: Foreign,
        // Applies to every mode, but is still the choice of the field.
        #[musli(as = Text)]
        every: Foreign,
        #[musli(mode = Alt, as = Alt)]
        alt: Known,
    }

    let value = Struct {
        default: foreign(),
        text: foreign(),
        every: foreign(),
        alt: Known { value: 1 },
    };

    assert_eq!(
        json(&value)?,
        r#"[{"0":7,"1":"seven"},{"id":7,"name":"seven"},{"id":7,"name":"seven"},{"alt":1}]"#
    );
    Ok(())
}

/// The parameters have to support the modes which are used by their fields.
#[test]
fn generics() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, packed, as = Binary)]
    struct Generic<T, U, V> {
        first: Vec<T>,
        #[musli(mode = Alt, as = Alt)]
        second: U,
        #[musli(skip)]
        skipped: PhantomData<V>,
    }

    let value = Generic {
        first: vec![foreign()],
        second: Known { value: 1 },
        skipped: PhantomData::<Foreign>,
    };

    assert_eq!(json(&value)?, r#"[[{"0":7,"1":"seven"}],{"alt":1}]"#);
    Ok(())
}

/// Functions used through `with` are also called in the mode.
#[test]
fn with() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Alt, packed, as = Binary)]
    struct With {
        #[musli(with = musli::serde)]
        binary: Ipv4Addr,
        #[musli(with = musli::serde)]
        #[musli(mode = Alt, as = Text)]
        text: Ipv4Addr,
    }

    let value = With {
        binary: Ipv4Addr::LOCALHOST,
        text: Ipv4Addr::LOCALHOST,
    };

    assert_eq!(json(&value)?, r#"[[127,0,0,1],"127.0.0.1"]"#);
    Ok(())
}

#[test]
fn default_modes() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(Binary, packed, as = Text)]
    struct OnlyBinary {
        addr: Ipv4Addr,
    }

    let value = OnlyBinary {
        addr: Ipv4Addr::LOCALHOST,
    };

    let data = musli::storage::to_vec(&value)?;
    assert_eq!(data, b"\x09127.0.0.1");
    assert_eq!(musli::storage::from_slice::<OnlyBinary>(&data)?, value);

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed, as = Text)]
    #[musli(mode = Alt, as = Alt)]
    struct EveryMode {
        known: Known,
    }

    let value = EveryMode {
        known: Known { value: 1 },
    };

    let binary = musli::json::Encoding::new().with_mode::<Binary>();
    assert_eq!(binary.to_string(&value)?, r#"[{"value":1}]"#);
    assert_eq!(musli::json::to_string(&value)?, r#"[{"value":1}]"#);
    assert_eq!(json(&value)?, r#"[{"alt":1}]"#);
    Ok(())
}

/// A field can specify the direction which its container does not.
#[test]
fn both_directions() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    #[musli(Binary, encode_only, as = Text)]
    struct Struct {
        #[musli(Binary, decode_only, as = Text)]
        addr: Ipv4Addr,
        #[musli(skip)]
        skipped: u32,
    }

    let value = Struct {
        addr: Ipv4Addr::LOCALHOST,
        skipped: 0,
    };

    let data = musli::storage::to_vec(&value)?;
    assert_eq!(data, b"\x09127.0.0.1");
    assert_eq!(musli::storage::from_slice::<Struct>(&data)?, value);
    Ok(())
}

/// Bitwise encoding depends on the mode used by the fields.
#[test]
fn bitwise() {
    /// Can be copied in `Binary`, but not in the custom mode.
    #[derive(Encode, Decode)]
    #[repr(C)]
    #[musli(Binary, packed)]
    #[musli(mode = Alt, name_all = "index")]
    struct Pair {
        a: u32,
        b: u32,
    }

    #[derive(Encode, Decode)]
    #[repr(C)]
    #[musli(mode = Alt, packed, as = Binary)]
    struct Copied {
        pair: Pair,
        c: u32,
    }

    #[derive(Encode, Decode)]
    #[repr(C)]
    #[musli(mode = Alt, packed, as = Binary)]
    struct NotCopied {
        #[musli(mode = Alt, as = Alt)]
        pair: Pair,
        c: u32,
    }

    const {
        assert!(<Copied as Encode<Alt>>::IS_BITWISE_ENCODE);
        assert!(<Copied as Decode<Alt, Global>>::IS_BITWISE_DECODE);
        assert!(!<NotCopied as Encode<Alt>>::IS_BITWISE_ENCODE);
        assert!(!<NotCopied as Decode<Alt, Global>>::IS_BITWISE_DECODE);
    }
}
