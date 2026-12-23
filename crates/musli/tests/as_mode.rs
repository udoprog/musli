//! Tests for `#[musli(as = <path>)]`.

use core::fmt;
use core::marker::PhantomData;
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use anyhow::Result;
use musli::alloc::Global;
use musli::mode::{Binary, Text};
use musli::{Context, Decode, Decoder, Encode, Encoder};
use serde::{Deserialize, Serialize};

enum Packed {}

/// A type which does not know of the custom mode.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
struct Foreign {
    id: u32,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Serde {
    id: u32,
    names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Inner {
    value: u32,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Peer {
    inner: Inner,
    #[musli(mode = Packed, as = Binary)]
    addr: Ipv4Addr,
    #[musli(mode = Packed, as = Binary)]
    foreign: Vec<Foreign>,
    #[musli(mode = Packed, as = Binary)]
    result: core::result::Result<Inner, String>,
    #[musli(mode = Packed, as = Binary)]
    path: PathBuf,
    #[musli(mode = Packed, as = Binary)]
    string: OsString,
    #[musli(with = musli::serde)]
    #[musli(mode = Packed, as = Binary)]
    serde: Serde,
    #[musli(mode = Packed, as = Binary, bytes)]
    bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, name_all = "name")]
struct Tagged {
    #[musli(mode = Packed, as = Text)]
    addr: IpAddr,
    #[musli(mode = Packed, as = Binary, default, skip_encoding_if = Option::is_none)]
    foreign: Option<Foreign>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, transparent)]
struct Transparent(#[musli(mode = Packed, as = Binary)] Foreign);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, name_all = "name")]
enum External {
    #[musli(transparent)]
    One(#[musli(mode = Packed, as = Text)] Foreign),
    #[musli(mode = Packed, packed)]
    Two(#[musli(mode = Packed, as = Text)] Foreign, Inner),
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
#[musli(mode = Packed, name_all = "name")]
enum Internal {
    #[musli(transparent)]
    One(#[musli(mode = Packed, as = Text)] Foreign),
    Two {
        #[musli(mode = Packed, as = Text)]
        foreign: Foreign,
    },
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(tag = "type", content = "content")]
#[musli(mode = Packed, name_all = "name")]
enum Adjacent {
    #[musli(transparent)]
    One(#[musli(mode = Packed, as = Text)] Foreign),
}

/// Decoding an untagged enum tries one variant after another.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(untagged)]
#[musli(mode = Packed, name_all = "name")]
enum Untagged {
    #[musli(transparent)]
    One(#[musli(mode = Packed, as = Text)] Foreign),
    #[musli(transparent)]
    Two(#[musli(mode = Packed, as = Text)] Ipv4Addr),
}

/// The mode is changed a second time inside of a transparent variant.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
#[musli(mode = Packed, name_all = "name")]
enum Nested {
    #[musli(transparent)]
    One(#[musli(mode = Packed, as = Binary)] Twice),
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(transparent)]
struct Twice(#[musli(Binary, as = Text)] Foreign);

/// The parameter has to support both modes.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Both<T> {
    #[musli(mode = Packed, as = Binary)]
    first: T,
    second: T,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Attributes {
    #[musli(mode = Packed, as = Binary, packed)]
    packed: (u32, u64),
    #[musli(mode = Packed, as = Binary, trace)]
    trace: std::collections::BTreeMap<String, Ipv4Addr>,
    #[musli(mode = Packed, as = Binary, default)]
    default: Option<Ipv4Addr>,
}

/// Changing back and forth between modes in a recursive type.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Node {
    addr: Foreign2,
    #[musli(mode = Packed, as = Binary)]
    #[musli(Binary, as = Packed)]
    children: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, transparent)]
struct Foreign2(#[musli(mode = Packed, as = Binary)] Ipv4Addr);

/// Only the modes which are used by fields are required of parameters.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Generic<T, U> {
    #[musli(mode = Packed, as = Binary)]
    first: Option<T>,
    second: U,
}

macro_rules! round_trip {
    ($value:expr, $ty:ty) => {{
        round_trip!(@ $value, $ty, storage, wire, descriptive, packed, json, sqlite_jsonb);

        let value: $ty = $value;
        let encoded = musli::value::Encoding::new().with_mode::<Packed>().encode(&value)?;
        let decoded = musli::value::Encoding::new().with_mode::<Packed>().decode::<$ty>(&encoded)?;
        assert_eq!(decoded, value);
    }};

    (@ $value:expr, $ty:ty, $($format:ident),*) => {{
        $(
            let value: $ty = $value;
            let encoding = musli::$format::Encoding::new().with_mode::<Packed>();
            let data = encoding.to_vec(&value)?;
            assert_eq!(encoding.from_slice::<$ty>(&data)?, value, stringify!($format));
        )*
    }};
}

fn foreign() -> Foreign {
    Foreign {
        id: 7,
        name: String::from("seven"),
    }
}

fn json<T>(value: &T) -> Result<String>
where
    T: Encode<Packed>,
{
    Ok(musli::json::Encoding::new()
        .with_mode::<Packed>()
        .to_string(value)?)
}

#[test]
fn packed_fields() -> Result<()> {
    let peer = Peer {
        inner: Inner { value: 1 },
        addr: Ipv4Addr::LOCALHOST,
        foreign: vec![foreign(), foreign()],
        result: Ok(Inner { value: 2 }),
        path: PathBuf::from("/a"),
        string: OsString::from("b"),
        serde: Serde {
            id: 3,
            names: vec![String::from("c")],
        },
        bytes: vec![1, 2, 3],
    };

    round_trip!(peer.clone(), Peer);

    let encoding = musli::storage::Encoding::new().with_mode::<Packed>();
    let error = Peer {
        result: Err(String::from("no")),
        ..peer
    };
    let data = encoding.to_vec(&error)?;
    assert_eq!(encoding.from_slice::<Peer>(&data)?, error);
    Ok(())
}

#[test]
fn tagged_fields() -> Result<()> {
    let value = Tagged {
        addr: IpAddr::V4(Ipv4Addr::LOCALHOST),
        foreign: Some(foreign()),
    };

    round_trip!(value.clone(), Tagged);
    assert_eq!(
        json(&value)?,
        r#"{"addr":{"ipv4":"127.0.0.1"},"foreign":{"0":7,"1":"seven"}}"#
    );

    let value = Tagged {
        foreign: None,
        ..value
    };

    round_trip!(value.clone(), Tagged);
    assert_eq!(json(&value)?, r#"{"addr":{"ipv4":"127.0.0.1"}}"#);
    Ok(())
}

#[test]
fn transparent() -> Result<()> {
    round_trip!(Transparent(foreign()), Transparent);
    assert_eq!(json(&Transparent(foreign()))?, r#"{"0":7,"1":"seven"}"#);
    Ok(())
}

#[test]
fn enums() -> Result<()> {
    round_trip!(External::One(foreign()), External);
    round_trip!(External::Two(foreign(), Inner { value: 1 }), External);
    round_trip!(Adjacent::One(foreign()), Adjacent);

    assert_eq!(
        json(&External::One(foreign()))?,
        r#"{"One":{"id":7,"name":"seven"}}"#
    );

    Ok(())
}

/// The fields of a transparent variant become part of the map which has the tag.
#[test]
fn internally_tagged() -> Result<()> {
    let one = Internal::One(foreign());
    let two = Internal::Two { foreign: foreign() };

    // Other formats do not support internally tagged enums.
    round_trip!(@ one.clone(), Internal, descriptive, json, sqlite_jsonb);
    round_trip!(@ two.clone(), Internal, descriptive, json, sqlite_jsonb);

    assert_eq!(json(&one)?, r#"{"type":"One","id":7,"name":"seven"}"#);
    assert_eq!(json(&two)?, r#"{"type":"Two","0":{"id":7,"name":"seven"}}"#);
    Ok(())
}

#[test]
fn recursive() -> Result<()> {
    let leaf = Node {
        addr: Foreign2(Ipv4Addr::LOCALHOST),
        children: Vec::new(),
    };

    let node = Node {
        children: vec![leaf.clone(), leaf.clone()],
        ..leaf.clone()
    };

    let root = Node {
        children: vec![node.clone(), leaf],
        ..node
    };

    round_trip!(root.clone(), Node);
    Ok(())
}

#[test]
fn generic_parameters() -> Result<()> {
    type Value = Generic<Ipv4Addr, Inner>;

    let value = Generic {
        first: Some(Ipv4Addr::LOCALHOST),
        second: Inner { value: 1 },
    };

    round_trip!(value.clone(), Value);

    let both = Both {
        first: Inner { value: 1 },
        second: Inner { value: 2 },
    };

    round_trip!(both.clone(), Both<Inner>);
    Ok(())
}

#[test]
fn field_attributes() -> Result<()> {
    let value = Attributes {
        packed: (1, 2),
        trace: [(String::from("a"), Ipv4Addr::LOCALHOST)].into(),
        default: Some(Ipv4Addr::LOCALHOST),
    };

    round_trip!(value.clone(), Attributes);
    Ok(())
}

#[test]
fn skipped() -> Result<()> {
    #[derive(Debug, Default, PartialEq, Encode, Decode)]
    #[musli(mode = Packed, packed)]
    struct Value {
        #[musli(skip)]
        #[musli(mode = Packed, as = Binary)]
        serde: Option<bool>,
        value: u32,
    }

    round_trip!(
        Value {
            serde: None,
            value: 1
        },
        Value
    );
    Ok(())
}

#[test]
fn untagged() -> Result<()> {
    let one = Untagged::One(foreign());
    let two = Untagged::Two(Ipv4Addr::LOCALHOST);

    round_trip!(@ one.clone(), Untagged, json);
    round_trip!(@ two.clone(), Untagged, json);
    assert_eq!(json(&one)?, r#"{"id":7,"name":"seven"}"#);
    assert_eq!(json(&two)?, r#""127.0.0.1""#);
    Ok(())
}

#[test]
fn changed_twice() -> Result<()> {
    let value = Nested::One(Twice(foreign()));

    round_trip!(@ value.clone(), Nested, descriptive, json, sqlite_jsonb);
    assert_eq!(json(&value)?, r#"{"type":"One","id":7,"name":"seven"}"#);
    Ok(())
}

/// Serde is told about the mode which is specified by the field.
#[test]
fn human_readable() -> Result<()> {
    #[derive(Debug, Clone, PartialEq, Encode, Decode)]
    #[musli(mode = Packed, packed)]
    struct Value {
        #[musli(with = musli::serde)]
        #[musli(mode = Packed, as = Text)]
        text: Ipv4Addr,
        #[musli(with = musli::serde)]
        #[musli(mode = Packed, as = Binary)]
        binary: Ipv4Addr,
    }

    let value = Value {
        text: Ipv4Addr::LOCALHOST,
        binary: Ipv4Addr::LOCALHOST,
    };

    round_trip!(value.clone(), Value);
    assert_eq!(json(&value)?, r#"["127.0.0.1",[127,0,0,1]]"#);
    Ok(())
}

/// Without a mode, the attribute applies to all of them.
#[test]
fn every_mode() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Value {
        #[musli(as = Text)]
        addr: Ipv4Addr,
    }

    let value = Value {
        addr: Ipv4Addr::LOCALHOST,
    };

    let data = musli::storage::to_vec(&value)?;
    assert_eq!(data, b"\x09127.0.0.1");
    assert_eq!(musli::storage::from_slice::<Value>(&data)?, value);
    Ok(())
}

#[test]
fn one_direction() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(packed)]
    struct Value {
        #[musli(Binary, encode_only, as = Text)]
        addr: Ipv4Addr,
    }

    let data = musli::storage::to_vec(&Value {
        addr: Ipv4Addr::LOCALHOST,
    })?;

    assert_eq!(data, b"\x09127.0.0.1");
    assert!(musli::storage::from_slice::<Value>(&data).is_err());
    Ok(())
}

/// Bitwise encoding depends on the mode used by the field.
#[test]
fn bitwise() -> Result<()> {
    /// Can be copied in `Binary`, but not in the custom mode.
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[repr(C)]
    #[musli(Binary, packed)]
    #[musli(mode = Packed, name_all = "index")]
    struct Pair {
        a: u32,
        b: u32,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[repr(C)]
    #[musli(mode = Packed, packed)]
    struct Copied {
        #[musli(mode = Packed, as = Binary)]
        pair: Pair,
        c: u32,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[repr(C)]
    #[musli(mode = Packed, packed)]
    struct NotCopied {
        pair: Pair,
        c: u32,
    }

    const {
        assert!(<Copied as Encode<Packed>>::IS_BITWISE_ENCODE);
        assert!(<Copied as Decode<Packed, Global>>::IS_BITWISE_DECODE);
        assert!(!<NotCopied as Encode<Packed>>::IS_BITWISE_ENCODE);
        assert!(!<NotCopied as Decode<Packed, Global>>::IS_BITWISE_DECODE);
    }

    round_trip!(
        Copied {
            pair: Pair { a: 1, b: 2 },
            c: 3
        },
        Copied
    );
    round_trip!(
        NotCopied {
            pair: Pair { a: 1, b: 2 },
            c: 3
        },
        NotCopied
    );

    // The same bytes are written with and without the optimization.
    let encoding = musli::packed::Encoding::new().with_mode::<Packed>();
    let data = encoding.to_vec(&Copied {
        pair: Pair { a: 1, b: 2 },
        c: 3,
    })?;
    let expected = [1u32, 2, 3].map(u32::to_ne_bytes).concat();
    assert_eq!(data, expected);
    Ok(())
}

/// The header row is written by encoding the first record a second time, which
/// has to change the mode in the same place.
#[test]
fn csv_header() -> Result<()> {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Packed, transparent)]
    struct Record(#[musli(mode = Packed, as = Text)] Foreign);

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(mode = Packed, transparent)]
    struct Records(#[musli(mode = Packed, as = Text)] Vec<Foreign>);

    let encoding = musli::csv::Encoding::new().with_mode::<Packed>();

    let string = encoding.to_string(&vec![Record(foreign())])?;
    assert_eq!(string.lines().next(), Some("id,name"));
    assert_eq!(
        encoding.from_str::<Vec<Record>>(&string)?,
        [Record(foreign())]
    );

    let string = encoding.to_string(&Records(vec![foreign()]))?;
    assert_eq!(string.lines().next(), Some("id,name"));
    assert_eq!(
        encoding.from_str::<Records>(&string)?,
        Records(vec![foreign()])
    );

    let string = encoding.to_string(&Record(foreign()))?;
    assert_eq!(string.lines().next(), Some("id,name"));
    Ok(())
}

/// Encoders and decoders which use `trait_defaults` do not have to support it.
#[test]
fn unsupported_by_default() {
    struct Empty<C, M> {
        cx: C,
        _marker: PhantomData<M>,
    }

    #[musli::trait_defaults]
    impl<'de, C, M> Decoder<'de> for Empty<C, M>
    where
        C: Context,
        M: 'static,
    {
        #[inline]
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "nothing")
        }
    }

    #[musli::trait_defaults]
    impl<C, M> Encoder for Empty<C, M>
    where
        C: Context,
        M: 'static,
    {
        #[inline]
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "nothing")
        }

        #[inline]
        fn encode_u32(self, _: u32) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[derive(Encode)]
    #[musli(transparent)]
    struct Value(#[musli(as = Text)] u32);

    fn empty<C>(cx: C) -> Empty<C, Text> {
        Empty {
            cx,
            _marker: PhantomData,
        }
    }

    let cx = &musli::context::new_in(Global::new());
    assert!(Decoder::with_mode::<Binary>(empty(cx)).is_err());
    assert!(Encoder::with_mode::<Binary>(empty(cx)).is_err());

    // The mode is already the one which is specified.
    assert!(Encode::<Text>::encode(&Value(42), empty(cx)).is_ok());
}
