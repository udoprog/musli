use std::collections::{BTreeMap, HashMap};

use musli::compat::Bytes;
use musli::en::MapEncoder;
use musli::mode::{Binary, Text};
use musli::{Decode, Encode, Encoder};

#[test]
fn named() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(tag = "type", name_all = "snake_case")]
    pub enum Enum {
        #[musli(name_all = "snake_case")]
        OneField { string: String, number: u32 },
        #[musli(name_all = "snake_case")]
        TwoFields { string: String },
    }

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::OneField {
            string: String::from("Hello"),
            number: 42,
        },
        json = r#"{"type":"one_field","string":"Hello","number":42}"#
    };

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::TwoFields {
            string: String::from("Hello")
        },
        json = r#"{"type":"two_fields","string":"Hello"}"#
    };

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::TwoFields {
            string: String::from("\"\u{0000}")
        },
        json = r#"{"type":"two_fields","string":"\"\u0000"}"#
    };
}

#[test]
fn transparent() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(name_all = "snake_case")]
    pub struct Struct {
        string: String,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(tag = "type", name_all = "snake_case")]
    pub enum Enum {
        #[musli(transparent, name_all = "snake_case")]
        Tuple(Struct),
        #[musli(transparent, name_all = "snake_case")]
        Struct { st: Struct },
    }

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::Tuple(Struct {
            string: String::from("Hello")
        }),
        json = r#"{"type":"tuple","string":"Hello"}"#
    };

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::Tuple(Struct {
            string: String::from("\"\u{0000}")
        }),
        json = r#"{"type":"tuple","string":"\"\u0000"}"#
    };

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::Struct {
            st: Struct {
                string: String::from("Hello")
            }
        },
        json = r#"{"type":"struct","string":"Hello"}"#
    };

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::Struct {
            st: Struct {
                string: String::from("\"\u{0000}")
            }
        },
        json = r#"{"type":"struct","string":"\"\u0000"}"#
    };
}

#[test]
fn indexed() {
    macro_rules! test_case {
        ($ty:ty) => {{
            #[derive(Debug, PartialEq, Encode, Decode)]
            #[musli(name(type = $ty), tag(value = 11, type = $ty))]
            pub enum Indexed {
                #[musli(name = 22)]
                Variant1 { variant1: u32 },
                #[musli(name = 33)]
                Variant2 { variant2: u32 },
            }

            musli::macros::assert_roundtrip_eq! {
                descriptive,
                Indexed::Variant1 { variant1: 10 },
                json = r#"{"11":22,"variant1":10}"#
            };

            musli::macros::assert_roundtrip_eq! {
                descriptive,
                Indexed::Variant2 { variant2: 20 },
                json = r#"{"11":33,"variant2":20}"#
            };

            #[derive(Debug, PartialEq, Encode, Decode)]
            #[musli(name(type = $ty), tag(value = 11, type = $ty))]
            pub enum IndexedBounds {
                #[musli(name = <$ty>::MAX)]
                Variant1 { variant1: u32 },
                #[musli(name = <$ty>::MIN)]
                Variant2 { variant2: u32 },
            }

            musli::macros::assert_roundtrip_eq! {
                descriptive,
                IndexedBounds::Variant1 { variant1: 10 },
                json = format!(r#"{{"11":{},"variant1":10}}"#, <$ty>::MAX)
            };

            musli::macros::assert_roundtrip_eq! {
                descriptive,
                IndexedBounds::Variant2 { variant2: 20 },
                json = format!(r#"{{"11":{},"variant2":20}}"#, <$ty>::MIN)
            };
        }};
    }

    test_case!(u8);
    test_case!(u16);
    test_case!(u32);
    test_case!(u64);
    test_case!(u128);
    test_case!(i8);
    test_case!(i16);
    test_case!(i32);
    test_case!(i64);
    test_case!(i128);
    test_case!(usize);
    test_case!(isize);
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(Text, tag = "type")]
enum JsonTarget {
    #[musli(Text, name = "port")]
    Port { id: u32 },
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(Text, tag = "type")]
enum JsonRealtime {
    #[musli(Text, name = "rtkit")]
    Rtkit,
}

#[test]
fn json_internally_tagged_enums_decode_from_immutable_input() {
    let target = JsonTarget::Port { id: 1 };

    assert_eq!(
        musli::json::from_slice::<JsonTarget>(br#"{"type":"port","id":1}"#).unwrap(),
        target
    );
    assert_eq!(
        musli::json::from_str::<JsonTarget>(r#"{"type":"port","id":1}"#).unwrap(),
        target
    );
    assert_eq!(
        musli::json::from_slice::<JsonTarget>(br#"{"id":1,"type":"port"}"#).unwrap(),
        target
    );
    assert_eq!(
        musli::json::from_str::<JsonTarget>(r#"{"id":1,"type":"port"}"#).unwrap(),
        target
    );
    assert_eq!(
        musli::json::from_slice::<JsonRealtime>(br#"{"type":"rtkit"}"#).unwrap(),
        JsonRealtime::Rtkit
    );
    assert_eq!(
        musli::json::from_str::<JsonRealtime>(r#"{"type":"rtkit"}"#).unwrap(),
        JsonRealtime::Rtkit
    );
}

// NB: the mutable reference is load-bearing: `&[u8]` is `Copy`, so decoding a
// copied cursor would not exercise advancing the caller's cursor.
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn json_mutable_byte_cursor_decodes_tag_first_data_and_advances() {
    let mut bytes = &br#"{"type":"port","id":1}{"type":"port","id":2} suffix"#[..];
    let first: JsonTarget = musli::json::decode(&mut bytes).unwrap();
    assert_eq!(bytes, br#"{"type":"port","id":2} suffix"#);
    let second: JsonTarget = musli::json::decode(&mut bytes).unwrap();
    assert_eq!(first, JsonTarget::Port { id: 1 });
    assert_eq!(second, JsonTarget::Port { id: 2 });
    assert_eq!(bytes, b" suffix");
}

// NB: the mutable reference is load-bearing; see the byte-cursor test above.
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn json_mutable_byte_cursor_decodes_tag_last_data() {
    let mut bytes = &br#"{"id":1,"type":"port"} suffix"#[..];
    let target: JsonTarget = musli::json::decode(&mut bytes).unwrap();
    assert_eq!(target, JsonTarget::Port { id: 1 });
    assert_eq!(bytes, b" suffix");
}

// NB: the mutable reference is load-bearing; see the byte-cursor test above.
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn json_mutable_byte_cursor_decodes_unit() {
    let mut bytes = &br#"{"type":"rtkit"} suffix"#[..];
    let realtime: JsonRealtime = musli::json::decode(&mut bytes).unwrap();
    assert_eq!(realtime, JsonRealtime::Rtkit);
    assert_eq!(bytes, b" suffix");
}

// NB: the mutable reference is load-bearing: `&str` is `Copy`, so decoding a
// copied cursor would not exercise advancing the caller's cursor.
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn json_mutable_string_cursor_decodes_tag_first_data_and_advances() {
    let mut string = r#"{"type":"port","id":1}{"type":"port","id":2} suffix"#;
    let first: JsonTarget = musli::json::decode(&mut string).unwrap();
    assert_eq!(string, r#"{"type":"port","id":2} suffix"#);
    let second: JsonTarget = musli::json::decode(&mut string).unwrap();
    assert_eq!(first, JsonTarget::Port { id: 1 });
    assert_eq!(second, JsonTarget::Port { id: 2 });
    assert_eq!(string, " suffix");
}

// NB: the mutable reference is load-bearing; see the string-cursor test above.
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn json_mutable_string_cursor_decodes_tag_last_data() {
    let mut string = r#"{"id":1,"type":"port"} suffix"#;
    let target: JsonTarget = musli::json::decode(&mut string).unwrap();
    assert_eq!(target, JsonTarget::Port { id: 1 });
    assert_eq!(string, " suffix");
}

// NB: the mutable reference is load-bearing; see the string-cursor test above.
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn json_mutable_string_cursor_decodes_unit() {
    let mut string = r#"{"type":"rtkit"} suffix"#;
    let realtime: JsonRealtime = musli::json::decode(&mut string).unwrap();
    assert_eq!(realtime, JsonRealtime::Rtkit);
    assert_eq!(string, " suffix");
}

/// The number of entries of a map is known, even if it's behind a pointer.
#[test]
fn transparent_map() {
    #[allow(clippy::box_collection)]
    #[derive(Debug, PartialEq, Encode)]
    #[musli(tag = "type")]
    enum Enum {
        #[musli(transparent)]
        BTree(BTreeMap<String, String>),
        #[musli(transparent)]
        Hash(HashMap<String, String>),
        #[musli(transparent)]
        Boxed(Box<BTreeMap<String, String>>),
    }

    macro_rules! test {
        ($variant:ident, $map:expr) => {{
            let value = Enum::$variant($map);

            let expected = BTreeMap::from([
                (String::from("type"), String::from(stringify!($variant))),
                (String::from("a"), String::from("b")),
            ]);

            let json = musli::json::to_string(&value).unwrap();
            assert_eq!(
                json,
                format!(r#"{{"type":"{}","a":"b"}}"#, stringify!($variant))
            );

            // The name of a variant is a string in text mode.
            macro_rules! format {
                ($format:ident) => {{
                    let encoding = musli::$format::Encoding::new().with_mode::<Text>();
                    let bytes = encoding.to_vec(&value).unwrap();
                    let actual: BTreeMap<String, String> = encoding.from_slice(&bytes).unwrap();
                    assert_eq!(actual, expected);
                }};
            }

            format!(storage);
            format!(wire);
            format!(descriptive);
        }};
    }

    let entries = [(String::from("a"), String::from("b"))];

    test!(BTree, BTreeMap::from(entries.clone()));
    test!(Hash, HashMap::from(entries.clone()));
    test!(Boxed, Box::new(BTreeMap::from(entries.clone())));
}

/// In binary mode fields are named by index, while the tag is still a string.
#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
enum StringTag {
    Empty,
    Named { a: u32, b: String },
    Unnamed(u32, u32),
}

#[test]
fn string_tag_with_indexed_fields() {
    macro_rules! test {
        ($value:expr, $text:expr, $binary:expr) => {{
            musli::macros::assert_roundtrip_eq! {
                descriptive,
                $value,
                json = $text,
                json_binary = $binary
            };

            musli::json::test::rt::<_, Binary>($value);
            musli::sqlite_jsonb::test::rt::<_, Binary>($value);
            musli::descriptive::test::rt::<_, Text>($value);
        }};
    }

    test!(StringTag::Empty, r#"{"type":"Empty"}"#, r#"{"type":0}"#);

    test!(
        StringTag::Named {
            a: 1,
            b: String::from("b")
        },
        r#"{"type":"Named","a":1,"b":"b"}"#,
        r#"{"type":1,"0":1,"1":"b"}"#
    );

    test!(
        StringTag::Unnamed(1, 2),
        r#"{"type":"Unnamed","0":1,"1":2}"#,
        r#"{"type":2,"0":1,"1":2}"#
    );
}

/// Only the entry which holds the tag is stepped over.
#[test]
fn string_tag_with_indexed_fields_entries() {
    const ENCODING: musli::json::Encoding<Binary> = musli::json::Encoding::new().with_mode();

    fn named(input: &str) -> Result<StringTag, String> {
        ENCODING
            .from_str::<StringTag>(input)
            .map_err(|error| error.to_string())
    }

    let expected = StringTag::Named {
        a: 1,
        b: String::from("b"),
    };

    for input in [
        r#"{"type":1,"0":1,"1":"b"}"#,
        r#"{"0":1,"type":1,"1":"b"}"#,
        r#"{"0":1,"1":"b","type":1}"#,
        // Fields which are unknown are skipped as long as they are indexes.
        r#"{"0":1,"1":"b","2":true,"type":1,"3":true}"#,
    ] {
        assert_eq!(named(input).as_ref(), Ok(&expected), "{input}");
    }

    for input in [
        r#"{"other":1,"type":1,"0":1,"1":"b"}"#,
        r#"{"type":1,"other":1,"0":1,"1":"b"}"#,
        r#"{"type":1,"0":1,"1":"b","type":1}"#,
        r#"{"0":1,"1":"b"}"#,
    ] {
        assert!(named(input).is_err(), "{input}");
    }
}

/// A numerical tag can be stored just like the index of a field.
#[test]
fn numerical_tag_with_indexed_fields() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(tag(value = 10, type = u32))]
    enum Enum {
        Variant { a: u32, b: u32 },
    }

    musli::macros::assert_roundtrip_eq! {
        descriptive,
        Enum::Variant { a: 1, b: 2 },
        json = r#"{"10":"Variant","a":1,"b":2}"#,
        json_binary = r#"{"10":0,"0":1,"1":2}"#
    };
}

/// The tag is stepped over by decoding it as bytes.
#[test]
fn bytes_tag_with_indexed_fields() {
    #[derive(Debug, PartialEq, Decode)]
    #[musli(Binary, tag(value = b"type", format_with = bstr::BStr::new))]
    enum Enum {
        Variant { a: u32, b: u32 },
    }

    struct Entries;

    impl Encode<Binary> for Entries {
        type Encode = Self;

        fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder<Mode = Binary>,
        {
            encoder.encode_map_fn(3, |map| {
                map.insert_entry(Bytes(*b"type"), 0usize)?;
                map.insert_entry(0usize, 1u32)?;
                map.insert_entry(1usize, 2u32)?;
                Ok(())
            })
        }

        fn as_encode(&self) -> &Self::Encode {
            self
        }
    }

    let bytes = musli::descriptive::to_vec(&Entries).unwrap();
    let actual: Enum = musli::descriptive::from_slice(&bytes).unwrap();
    assert_eq!(actual, Enum::Variant { a: 1, b: 2 });
}

/// Internally tagged enums can borrow from the input (see issue #329).
#[allow(clippy::needless_borrows_for_generic_args)]
#[test]
fn borrowed_variants() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(Text, tag = "type")]
    pub enum TextTagged<'de> {
        Variant {
            field: &'de str,
        },
        Bytes {
            #[musli(bytes)]
            bytes: &'de [u8],
            field: &'de str,
        },
        Empty,
    }

    musli::macros::assert_roundtrip_borrowed_eq! {
        descriptive,
        TextTagged::Variant { field: "Hello" },
    };

    // Tag appearing after borrowed fields in JSON.
    let decoded: TextTagged<'_> =
        musli::json::from_str(r#"{"field":"Hello","type":"Variant"}"#).unwrap();
    assert_eq!(decoded, TextTagged::Variant { field: "Hello" });

    // Mutable string cursor advances past the value while returning borrowed data.
    let mut string = r#"{"field":"Hello","type":"Variant"} rest"#;
    let decoded: TextTagged<'_> = musli::json::decode(&mut string).unwrap();
    assert_eq!(decoded, TextTagged::Variant { field: "Hello" });
    assert_eq!(string, " rest");

    // Mutable byte cursor advances past the value while returning borrowed data.
    let mut bytes = &br#"{"field":"Hello","type":"Variant"} rest"#[..];
    let decoded: TextTagged<'_> = musli::json::decode(&mut bytes).unwrap();
    assert_eq!(decoded, TextTagged::Variant { field: "Hello" });
    assert_eq!(bytes, b" rest");

    // Decoding from a buffered Value borrows from the Value.
    let value: musli::value::Value =
        musli::json::from_str(r#"{"field":"Hello","type":"Variant"}"#).unwrap();
    let decoded: TextTagged<'_> = musli::value::decode_text(&value).unwrap();
    assert_eq!(decoded, TextTagged::Variant { field: "Hello" });

    // In Binary mode `TextTagged` is externally tagged and supports borrowing bytes too.
    musli::macros::assert_roundtrip_borrowed_eq! {
        no_json,
        TextTagged::Bytes {
            bytes: b"hello",
            field: "world",
        },
    };

    // Internally tagged in all modes.
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(tag = "type")]
    pub enum AllModes<'de> {
        Variant {
            field: &'de str,
        },
        #[musli(default)]
        Unknown,
    }

    musli::macros::assert_roundtrip_borrowed_eq! {
        descriptive,
        AllModes::Variant { field: "Hello" },
    };

    let decoded: AllModes<'_> =
        musli::json::from_str(r#"{"field":"ignored","type":"Other"}"#).unwrap();
    assert_eq!(decoded, AllModes::Unknown);

    // Transparent variant with borrowed fields.
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(name_all = "name")]
    pub struct Inner<'de> {
        field: &'de str,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(tag = "type")]
    pub enum Transparent<'de> {
        #[musli(transparent)]
        Tuple(Inner<'de>),
    }

    let decoded: Transparent<'_> =
        musli::json::from_str(r#"{"field":"Hello","type":"Tuple"}"#).unwrap();
    assert_eq!(decoded, Transparent::Tuple(Inner { field: "Hello" }));

    // Flattened borrowed struct inside an internally tagged variant.
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(tag = "type")]
    pub enum Flattened<'de> {
        #[musli(name_all = "name")]
        Variant {
            a: &'de str,
            #[musli(flatten)]
            inner: Inner<'de>,
        },
    }

    musli::macros::assert_roundtrip_borrowed_eq! {
        descriptive,
        Flattened::Variant {
            a: "first",
            inner: Inner { field: "second" },
        },
    };

    let decoded: Flattened<'_> =
        musli::json::from_str(r#"{"field":"second","a":"first","type":"Variant"}"#).unwrap();
    assert_eq!(
        decoded,
        Flattened::Variant {
            a: "first",
            inner: Inner { field: "second" },
        }
    );
}
