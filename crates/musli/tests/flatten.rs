#![cfg(feature = "test")]

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use musli::alloc::Disabled;
use musli::context;
use musli::mode::{Binary, Text};
use musli::value::Value;
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
struct Base {
    val: String,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithLanguage {
    language: String,
    #[musli(flatten)]
    base: Base,
}

#[test]
fn basic_struct_flatten() {
    let value = WithLanguage {
        language: String::from("en"),
        base: Base {
            val: String::from("hello"),
        },
    };

    let json = musli::json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"language":"en","val":"hello"}"#);
    assert_eq!(musli::json::from_str::<WithLanguage>(&json).unwrap(), value);

    // Reordered keys.
    assert_eq!(
        musli::json::from_str::<WithLanguage>(r#"{"val":"hello","language":"en"}"#).unwrap(),
        value
    );

    // Unknown extra fields are skipped as usual.
    assert_eq!(
        musli::json::from_str::<WithLanguage>(
            r#"{"extra":123,"val":"hello","nested":{"a":[1,2]},"language":"en"}"#
        )
        .unwrap(),
        value
    );

    // Roundtrip across text-mode formats.
    musli::json::test::rt::<_, Text>(WithLanguage {
        language: String::from("sv"),
        base: Base {
            val: String::from("hej"),
        },
    });
    musli::sqlite_jsonb::test::rt::<_, Text>(WithLanguage {
        language: String::from("sv"),
        base: Base {
            val: String::from("hej"),
        },
    });
    musli::wire::test::rt::<_, Text>(WithLanguage {
        language: String::from("sv"),
        base: Base {
            val: String::from("hej"),
        },
    });
    musli::descriptive::test::rt::<_, Text>(WithLanguage {
        language: String::from("sv"),
        base: Base {
            val: String::from("hej"),
        },
    });
    let val: Value = musli::value::Encoding::new()
        .with_mode::<Text>()
        .encode(&value)
        .unwrap();
    let decoded: WithLanguage = musli::value::Encoding::new()
        .with_mode::<Text>()
        .decode(&val)
        .unwrap();
    assert_eq!(decoded, value);
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct PartA {
    a1: u32,
    a2: String,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct PartB {
    b1: bool,
    #[musli(default)]
    b2: Option<u32>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Combined {
    id: u32,
    #[musli(flatten)]
    a: PartA,
    #[musli(flatten)]
    b: PartB,
}

#[test]
fn multiple_flattened_structs_interleaved() {
    let expected = Combined {
        id: 7,
        a: PartA {
            a1: 10,
            a2: String::from("ten"),
        },
        b: PartB {
            b1: true,
            b2: Some(20),
        },
    };

    let json = musli::json::to_string(&expected).unwrap();
    assert_eq!(json, r#"{"id":7,"a1":10,"a2":"ten","b1":true,"b2":20}"#);

    // Interleaved keys in arbitrary order.
    let interleaved = r#"{"b2":20,"a1":10,"id":7,"b1":true,"a2":"ten"}"#;
    assert_eq!(
        musli::json::from_str::<Combined>(interleaved).unwrap(),
        expected
    );

    // Defaulted field omitted inside flattened struct.
    let omitted = r#"{"a2":"ten","b1":false,"id":1,"a1":2}"#;
    assert_eq!(
        musli::json::from_str::<Combined>(omitted).unwrap(),
        Combined {
            id: 1,
            a: PartA {
                a1: 2,
                a2: String::from("ten"),
            },
            b: PartB {
                b1: false,
                b2: None,
            },
        }
    );

    musli::wire::test::rt::<_, Text>(expected);
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Level3 {
    c: String,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Level2 {
    b: u32,
    #[musli(flatten)]
    inner: Level3,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Level1 {
    a: bool,
    #[musli(flatten)]
    mid: Level2,
    #[musli(flatten)]
    extra: BTreeMap<String, u32>,
}

#[test]
fn nested_flatten_with_catch_all_map() {
    let expected = Level1 {
        a: true,
        mid: Level2 {
            b: 42,
            inner: Level3 {
                c: String::from("deep"),
            },
        },
        extra: BTreeMap::from([(String::from("x"), 1), (String::from("y"), 2)]),
    };

    let json = musli::json::to_string(&expected).unwrap();
    assert_eq!(json, r#"{"a":true,"b":42,"c":"deep","x":1,"y":2}"#);

    // Decode with interleaved order: claims from Level1, Level2, and Level3
    // must all be excluded from `extra`.
    let input = r#"{"x":1,"c":"deep","b":42,"y":2,"a":true}"#;
    assert_eq!(musli::json::from_str::<Level1>(input).unwrap(), expected);

    musli::json::test::rt::<_, Text>(Level1 {
        a: false,
        mid: Level2 {
            b: 9,
            inner: Level3 {
                c: String::from("ok"),
            },
        },
        extra: BTreeMap::from([(String::from("k"), 99)]),
    });
    musli::sqlite_jsonb::test::rt::<_, Text>(Level1 {
        a: false,
        mid: Level2 {
            b: 9,
            inner: Level3 {
                c: String::from("ok"),
            },
        },
        extra: BTreeMap::from([(String::from("k"), 99)]),
    });
    musli::wire::test::rt::<_, Text>(Level1 {
        a: false,
        mid: Level2 {
            b: 9,
            inner: Level3 {
                c: String::from("ok"),
            },
        },
        extra: BTreeMap::from([(String::from("k"), 99)]),
    });
    musli::descriptive::test::rt::<_, Text>(Level1 {
        a: false,
        mid: Level2 {
            b: 9,
            inner: Level3 {
                c: String::from("ok"),
            },
        },
        extra: BTreeMap::from([(String::from("k"), 99)]),
    });
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithHashMap {
    known: String,
    #[musli(flatten, trace)]
    extra: HashMap<String, i32>,
}

#[test]
fn flatten_hashmap_and_trace() {
    let expected = WithHashMap {
        known: String::from("id"),
        extra: HashMap::from([(String::from("one"), 1), (String::from("two"), -2)]),
    };

    let json = musli::json::to_string(&expected).unwrap();
    let decoded: WithHashMap = musli::json::from_str(&json).unwrap();
    assert_eq!(decoded, expected);

    musli::descriptive::test::rt::<_, Text>(expected);
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithExtraValue {
    known: String,
    #[musli(flatten)]
    extra: Value,
}

#[test]
fn flatten_value_catch_all() {
    let input = r#"{"known":"ok","num":42,"flag":true}"#;
    let decoded: WithExtraValue = musli::json::from_str(input).unwrap();
    assert_eq!(decoded.known, "ok");

    let map = decoded.extra.as_map().unwrap();
    assert_eq!(map.len(), 2);
    assert_eq!(map[0].0.as_str(), Some("num"));
    assert_eq!(map[0].1.as_u64(), Some(42));
    assert_eq!(map[1].0.as_str(), Some("flag"));
    assert_eq!(map[1].1.as_bool(), Some(true));

    let reencoded = musli::json::to_string(&decoded).unwrap();
    assert_eq!(reencoded, input);

    // Works in descriptive text mode too because Value::size_hint returns Some(len).
    let encoding = musli::descriptive::Encoding::new().with_mode::<Text>();
    let bytes = encoding.to_vec(&decoded).unwrap();
    let roundtrip: WithExtraValue = encoding.from_slice(&bytes).unwrap();
    assert_eq!(roundtrip, decoded);
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithOptional {
    id: u32,
    #[musli(flatten)]
    base: Option<Base>,
}

#[test]
fn flatten_option() {
    let some = WithOptional {
        id: 1,
        base: Some(Base {
            val: String::from("present"),
        }),
    };
    let none = WithOptional { id: 2, base: None };

    assert_eq!(
        musli::json::to_string(&some).unwrap(),
        r#"{"id":1,"val":"present"}"#
    );
    assert_eq!(musli::json::to_string(&none).unwrap(), r#"{"id":2}"#);

    musli::json::test::rt::<_, Text>(some);
    musli::json::test::rt::<_, Text>(none);

    musli::wire::test::rt::<_, Text>(WithOptional {
        id: 3,
        base: Some(Base {
            val: String::from("w"),
        }),
    });
    musli::wire::test::rt::<_, Text>(WithOptional { id: 4, base: None });
    musli::descriptive::test::rt::<_, Text>(WithOptional { id: 5, base: None });
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(transparent)]
struct TransparentBase {
    inner: Base,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithWrappers {
    id: u32,
    #[musli(flatten)]
    boxed: Box<PartA>,
    #[musli(flatten)]
    wrapped: TransparentBase,
}

#[test]
fn flatten_box_and_transparent() {
    let value = WithWrappers {
        id: 5,
        boxed: Box::new(PartA {
            a1: 1,
            a2: String::from("two"),
        }),
        wrapped: TransparentBase {
            inner: Base {
                val: String::from("three"),
            },
        },
    };

    let json = musli::json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"id":5,"a1":1,"a2":"two","val":"three"}"#);
    assert_eq!(musli::json::from_str::<WithWrappers>(&json).unwrap(), value);
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "kind")]
enum InternalShape {
    Circle { radius: u32 },
    Rect { w: u32, h: u32 },
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Drawn {
    color: String,
    #[musli(flatten)]
    shape: InternalShape,
    #[musli(flatten)]
    extra: BTreeMap<String, u32>,
}

#[test]
fn flatten_internally_tagged_enum() {
    let value = Drawn {
        color: String::from("red"),
        shape: InternalShape::Rect { w: 10, h: 20 },
        extra: BTreeMap::from([(String::from("z"), 3)]),
    };

    let json = musli::json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"color":"red","kind":"Rect","w":10,"h":20,"z":3}"#);

    // Neither `kind`, `w`, `h`, nor `color` should leak into `extra`.
    let decoded: Drawn =
        musli::json::from_str(r#"{"z":3,"h":20,"color":"red","kind":"Rect","w":10}"#).unwrap();
    assert_eq!(decoded, value);

    musli::descriptive::test::rt::<_, Text>(value);
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(untagged)]
enum UntaggedExtra {
    First { shared: u32, only_first: u32 },
    Second { a: u32, only_second: u32 },
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithUntaggedAndMap {
    id: u32,
    #[musli(flatten)]
    variant: UntaggedExtra,
    #[musli(flatten)]
    rest: BTreeMap<String, u32>,
}

#[test]
fn flatten_untagged_enum_failed_probe_does_not_claim() {
    // Variant `First` matches `shared` during its probe, then fails because
    // `only_first` is missing. `Second` succeeds on `a` and `only_second`.
    // `shared` must NOT be lost from `rest`.
    let input = r#"{"id":1,"shared":99,"a":10,"only_second":20}"#;
    let decoded: WithUntaggedAndMap = musli::json::from_str(input).unwrap();
    assert_eq!(
        decoded,
        WithUntaggedAndMap {
            id: 1,
            variant: UntaggedExtra::Second {
                a: 10,
                only_second: 20,
            },
            rest: BTreeMap::from([(String::from("shared"), 99)]),
        }
    );
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
enum InternalEnumWithFlatten {
    Click {
        x: i32,
        #[musli(flatten)]
        base: Base,
    },
    Dynamic {
        #[musli(flatten)]
        fields: BTreeMap<String, u32>,
    },
}

#[test]
fn internally_tagged_enum_variant_with_flatten() {
    let click = InternalEnumWithFlatten::Click {
        x: 5,
        base: Base {
            val: String::from("btn"),
        },
    };
    assert_eq!(
        musli::json::to_string(&click).unwrap(),
        r#"{"type":"Click","x":5,"val":"btn"}"#
    );
    musli::json::test::rt::<_, Text>(click);
    musli::descriptive::test::rt::<_, Text>(InternalEnumWithFlatten::Click {
        x: -1,
        base: Base {
            val: String::from("ok"),
        },
    });

    // The enum's `type` tag must be claimed and excluded from `fields`.
    let dynamic = InternalEnumWithFlatten::Dynamic {
        fields: BTreeMap::from([(String::from("a"), 1), (String::from("b"), 2)]),
    };
    assert_eq!(
        musli::json::to_string(&dynamic).unwrap(),
        r#"{"type":"Dynamic","a":1,"b":2}"#
    );
    assert_eq!(
        musli::json::from_str::<InternalEnumWithFlatten>(r#"{"a":1,"type":"Dynamic","b":2}"#)
            .unwrap(),
        dynamic
    );
    musli::descriptive::test::rt::<_, Text>(dynamic);
}

#[derive(Debug, PartialEq, Encode, Decode)]
enum ExternalEnumWithFlatten {
    One {
        a: u32,
        #[musli(flatten)]
        base: Base,
    },
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "t", content = "c")]
enum AdjacentEnumWithFlatten {
    One {
        a: u32,
        #[musli(flatten)]
        base: Base,
    },
}

#[test]
fn external_and_adjacent_enum_variants_with_flatten() {
    let ext = ExternalEnumWithFlatten::One {
        a: 1,
        base: Base {
            val: String::from("x"),
        },
    };
    musli::json::test::rt::<_, Text>(ext);

    let adj = AdjacentEnumWithFlatten::One {
        a: 2,
        base: Base {
            val: String::from("y"),
        },
    };
    assert_eq!(
        musli::json::to_string(&adj).unwrap(),
        r#"{"t":"One","c":{"a":2,"val":"y"}}"#
    );
    musli::json::test::rt::<_, Text>(adj);
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct BorrowedInner<'de> {
    text: &'de str,
    cow: Cow<'de, str>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct BorrowedOuter<'de> {
    head: &'de str,
    #[musli(flatten)]
    inner: BorrowedInner<'de>,
}

#[test]
fn zero_copy_borrowed_flatten() {
    let input = r#"{"text":"hello","head":"world","cow":"borrowed"}"#;
    let decoded: BorrowedOuter<'_> = musli::json::from_str(input).unwrap();
    assert_eq!(decoded.head, "world");
    assert_eq!(decoded.inner.text, "hello");
    assert!(matches!(decoded.inner.cow, Cow::Borrowed("borrowed")));

    let wire_enc = musli::wire::Encoding::new().with_mode::<Text>();
    let bytes = wire_enc.to_vec(&decoded).unwrap();
    let from_wire: BorrowedOuter<'_> = wire_enc.from_slice(&bytes).unwrap();
    assert_eq!(from_wire, decoded);
    assert!(matches!(from_wire.inner.cow, Cow::Borrowed("borrowed")));
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct BinaryInner {
    #[musli(Binary, name = 10)]
    val: String,
    #[musli(Binary, name = 11)]
    count: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct BinaryOuter {
    #[musli(Binary, name = 0)]
    id: u32,
    #[musli(flatten)]
    inner: BinaryInner,
}

#[test]
fn binary_mode_explicit_numeric_names() {
    let value = BinaryOuter {
        id: 1,
        inner: BinaryInner {
            val: String::from("bin"),
            count: 99,
        },
    };

    musli::wire::test::rt::<_, Binary>(BinaryOuter {
        id: 1,
        inner: BinaryInner {
            val: String::from("bin"),
            count: 99,
        },
    });
    musli::descriptive::test::rt::<_, Binary>(BinaryOuter {
        id: 1,
        inner: BinaryInner {
            val: String::from("bin"),
            count: 99,
        },
    });
    musli::json::test::rt::<_, Binary>(value);
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct MixedKeyTypes {
    id: u32,
    #[musli(flatten)]
    extra: BTreeMap<String, u32>,
}

#[test]
fn binary_mode_mixed_key_types_and_clean_capture() {
    let value = MixedKeyTypes {
        id: 7,
        extra: BTreeMap::from([(String::from("alpha"), 1), (String::from("beta"), 2)]),
    };

    // In Binary mode `id` uses usize key 0 while `extra` uses String keys.
    // Capture context must remain clean (no leaked probe errors) after Ok.
    let cx = context::new()
        .with_trace()
        .with_capture::<musli::wire::Error>();
    let bytes = musli::wire::Encoding::new()
        .to_vec_with(&cx, &value)
        .unwrap();
    let decoded: MixedKeyTypes = musli::wire::Encoding::new()
        .from_slice_with(&cx, &bytes)
        .unwrap();
    assert_eq!(decoded, value);
    assert!(cx.result().is_ok());

    musli::descriptive::test::rt::<_, Binary>(MixedKeyTypes {
        id: 7,
        extra: BTreeMap::from([(String::from("alpha"), 1), (String::from("beta"), 2)]),
    });
    musli::json::test::rt::<_, Binary>(value);
}

fn is_base_empty(base: &Base) -> bool {
    base.val.is_empty()
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct SkipEncodingIfFlatten {
    id: u32,
    #[musli(flatten, skip_encoding_if = is_base_empty)]
    base: Base,
    #[musli(skip)]
    skipped: u32,
}

#[test]
fn flatten_with_skip_encoding_if_and_skipped_field() {
    let skipped = SkipEncodingIfFlatten {
        id: 1,
        base: Base { val: String::new() },
        skipped: 99,
    };
    assert_eq!(musli::json::to_string(&skipped).unwrap(), r#"{"id":1}"#);

    let present = SkipEncodingIfFlatten {
        id: 2,
        base: Base {
            val: String::from("hi"),
        },
        skipped: 0,
    };
    let json = musli::json::to_string(&present).unwrap();
    assert_eq!(json, r#"{"id":2,"val":"hi"}"#);
    assert_eq!(
        musli::json::from_str::<SkipEncodingIfFlatten>(&json).unwrap(),
        present
    );
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct OnlyFlattened {
    #[musli(flatten)]
    a: PartA,
    #[musli(flatten)]
    b: PartB,
}

#[test]
fn struct_with_only_flattened_fields() {
    let value = OnlyFlattened {
        a: PartA {
            a1: 1,
            a2: String::from("a"),
        },
        b: PartB { b1: true, b2: None },
    };

    let json = musli::json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"a1":1,"a2":"a","b1":true,"b2":null}"#);
    assert_eq!(
        musli::json::from_str::<OnlyFlattened>(&json).unwrap(),
        value
    );
    musli::wire::test::rt::<_, Text>(value);
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name_all = "name")]
struct AsModeFlatten {
    id: u32,
    #[musli(flatten, as = Text)]
    base: Base,
}

#[test]
fn flatten_with_as_mode() {
    let value = AsModeFlatten {
        id: 42,
        base: Base {
            val: String::from("text_in_binary"),
        },
    };

    musli::wire::test::rt::<_, Binary>(AsModeFlatten {
        id: 42,
        base: Base {
            val: String::from("text_in_binary"),
        },
    });
    musli::descriptive::test::rt::<_, Binary>(value);
}

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct SerdeSub {
    s1: String,
    s2: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithSerdeFlatten {
    id: u32,
    #[musli(flatten, with = musli::serde)]
    sub: SerdeSub,
}

#[test]
fn flatten_with_musli_serde() {
    let value = WithSerdeFlatten {
        id: 3,
        sub: SerdeSub {
            s1: String::from("serde"),
            s2: 4,
        },
    };

    let json = musli::json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"id":3,"s1":"serde","s2":4}"#);
    assert_eq!(
        musli::json::from_str::<WithSerdeFlatten>(&json).unwrap(),
        value
    );

    // SQLite JSONB also supports unknown-length maps on encode.
    let bytes = musli::sqlite_jsonb::to_vec(&value).unwrap();
    assert_eq!(
        musli::sqlite_jsonb::from_slice::<WithSerdeFlatten>(&bytes).unwrap(),
        value
    );
}

#[test]
fn overflow_claimed_bitset_over_128_entries() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Big {
        first: u32,
        last: u32,
        #[musli(flatten)]
        extra: BTreeMap<String, u32>,
    }

    let mut extra = BTreeMap::new();
    for i in 0..160u32 {
        extra.insert(format!("k{i:03}"), i);
    }

    let expected = Big {
        first: 1000,
        last: 2000,
        extra,
    };

    // Build JSON with `first` at index 0, 160 extra keys, and `last` at index 161 (> 128).
    let mut json = String::from(r#"{"first":1000"#);
    for i in 0..160u32 {
        json.push_str(&format!(r#","k{i:03}":{i}"#));
    }
    json.push_str(r#","last":2000}"#);

    let decoded: Big = musli::json::from_str(&json).unwrap();
    assert_eq!(decoded, expected);
}

#[test]
fn no_alloc_disabled_allocator_flatten() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct SmallInner<'de> {
        b: &'de str,
        c: u32,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct SmallOuter<'de> {
        a: u32,
        #[musli(flatten)]
        inner: SmallInner<'de>,
    }

    let input = r#"{"c":3,"a":1,"b":"zero-alloc"}"#;
    let cx = context::new_in(Disabled::new());
    let decoded: SmallOuter<'_> = musli::json::Encoding::new()
        .from_str_with(&cx, input)
        .unwrap();

    assert_eq!(
        decoded,
        SmallOuter {
            a: 1,
            inner: SmallInner {
                b: "zero-alloc",
                c: 3,
            },
        }
    );
}

#[test]
fn csv_flatten_records() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Timestamps {
        created_at: u64,
        updated_at: u64,
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Row {
        id: u32,
        #[musli(flatten)]
        ts: Timestamps,
    }

    let rows = vec![
        Row {
            id: 1,
            ts: Timestamps {
                created_at: 100,
                updated_at: 200,
            },
        },
        Row {
            id: 2,
            ts: Timestamps {
                created_at: 300,
                updated_at: 400,
            },
        },
    ];

    let csv = musli::csv::to_string(&rows).unwrap();
    assert_eq!(csv, "id,created_at,updated_at\n1,100,200\n2,300,400\n");

    let decoded: Vec<Row> = musli::csv::from_str(&csv).unwrap();
    assert_eq!(decoded, rows);

    // Reordered CSV columns.
    let reordered = "updated_at,id,created_at\n200,1,100\n400,2,300\n";
    let decoded: Vec<Row> = musli::csv::from_str(reordered).unwrap();
    assert_eq!(decoded, rows);
}

#[test]
fn error_diagnostics_and_unsupported_cases() {
    // Missing field inside flattened struct.
    let err = musli::json::from_str_traced::<WithLanguage>(r#"{"language":"en"}"#).unwrap_err();
    assert!(
        err.to_string().contains("expected tag \"val\""),
        "unexpected error: {err}"
    );

    // Type error inside flattened struct reports exact field path and range.
    let input = r#"{"language":"en","val":123}"#;
    let err = musli::json::from_str_traced::<WithLanguage>(input).unwrap_err();
    assert_eq!(err.path(), Some(".val"));
    assert!(err.range().is_some());

    // Error in second element of a sequence preserves byte offsets after first flattened struct.
    let seq_input = r#"[{"language":"en","val":"ok"},{"language":"sv","val":999}]"#;
    let err = musli::json::from_str_traced::<Vec<WithLanguage>>(seq_input).unwrap_err();
    assert_eq!(err.path(), Some("[1].val"));

    // Non-map input is rejected.
    assert!(musli::json::from_str::<WithLanguage>("42").is_err());

    // Storage format decodes flattened structs in a single pass when all fields
    // are known, and rejects truly unknown extra fields because storage cannot
    // skip unknown values.
    let enc = musli::storage::Encoding::new().with_mode::<Text>();
    let value = WithLanguage {
        language: String::from("en"),
        base: Base {
            val: String::from("hello"),
        },
    };
    let bytes = enc.to_vec(&value).unwrap();
    let decoded: WithLanguage = enc.from_slice(&bytes).unwrap();
    assert_eq!(decoded, value);

    let extra_bytes = enc
        .to_vec(&Level1 {
            a: true,
            mid: Level2 {
                b: 1,
                inner: Level3 {
                    c: String::from("c"),
                },
            },
            extra: BTreeMap::from([(String::from("unknown"), 9)]),
        })
        .unwrap();
    assert!(enc.from_slice::<WithLanguage>(&extra_bytes).is_err());

    // Flattened enums use replay decoding, which requires skipping unknown
    // fields and therefore fails on storage.
    let drawn = Drawn {
        color: String::from("blue"),
        shape: InternalShape::Circle { radius: 5 },
        extra: BTreeMap::new(),
    };
    let drawn_bytes = enc.to_vec(&drawn).unwrap();
    assert!(enc.from_slice::<Drawn>(&drawn_bytes).is_err());
}

#[test]
fn storage_flatten_single_pass() {
    let text_enc = musli::storage::Encoding::new().with_mode::<Text>();
    let bin_enc = musli::storage::Encoding::new().with_mode::<Binary>();

    // Binary mode with explicit numeric names (usize fast path).
    let bin_val = BinaryOuter {
        id: 1,
        inner: BinaryInner {
            val: String::from("bin"),
            count: 99,
        },
    };
    let bytes = bin_enc.to_vec(&bin_val).unwrap();
    assert_eq!(bin_enc.from_slice::<BinaryOuter>(&bytes).unwrap(), bin_val);

    // Nested structs + catch-all BTreeMap in Text mode on storage.
    let nested = Level1 {
        a: true,
        mid: Level2 {
            b: 42,
            inner: Level3 {
                c: String::from("deep"),
            },
        },
        extra: BTreeMap::from([(String::from("k1"), 1), (String::from("k2"), 2)]),
    };
    let bytes = text_enc.to_vec(&nested).unwrap();
    assert_eq!(text_enc.from_slice::<Level1>(&bytes).unwrap(), nested);

    // Option<T> (Some and None) on storage.
    let opt_some = WithOptional {
        id: 1,
        base: Some(Base {
            val: String::from("yes"),
        }),
    };
    let bytes = text_enc.to_vec(&opt_some).unwrap();
    assert_eq!(
        text_enc.from_slice::<WithOptional>(&bytes).unwrap(),
        opt_some
    );

    let opt_none = WithOptional { id: 2, base: None };
    let bytes = text_enc.to_vec(&opt_none).unwrap();
    assert_eq!(
        text_enc.from_slice::<WithOptional>(&bytes).unwrap(),
        opt_none
    );

    // Box<T> and #[musli(transparent)] wrappers on storage.
    let wrapped = WithWrappers {
        id: 7,
        boxed: Box::new(PartA {
            a1: 3,
            a2: String::from("box"),
        }),
        wrapped: TransparentBase {
            inner: Base {
                val: String::from("transparent"),
            },
        },
    };
    let bytes = text_enc.to_vec(&wrapped).unwrap();
    assert_eq!(
        text_enc.from_slice::<WithWrappers>(&bytes).unwrap(),
        wrapped
    );
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct OptAndMap {
    id: u32,
    #[musli(flatten)]
    part: Option<PartA>,
    #[musli(flatten)]
    extra: BTreeMap<String, u32>,
}

#[test]
fn flatten_option_with_catch_all_map() {
    // None of PartA's fields are present; all extra entries go into `extra`.
    let decoded: OptAndMap = musli::json::from_str(r#"{"id":1,"x":10,"y":20}"#).unwrap();
    assert_eq!(
        decoded,
        OptAndMap {
            id: 1,
            part: None,
            extra: BTreeMap::from([(String::from("x"), 10), (String::from("y"), 20)]),
        }
    );

    // All of PartA's fields are present alongside extra entries.
    let decoded: OptAndMap = musli::json::from_str(r#"{"id":2,"a1":5,"x":10,"a2":"ok"}"#).unwrap();
    let expected = OptAndMap {
        id: 2,
        part: Some(PartA {
            a1: 5,
            a2: String::from("ok"),
        }),
        extra: BTreeMap::from([(String::from("x"), 10)]),
    };
    assert_eq!(decoded, expected);

    // Storage roundtrip for both Some and None alongside catch-all map.
    let enc = musli::storage::Encoding::new().with_mode::<Text>();
    let bytes = enc.to_vec(&expected).unwrap();
    assert_eq!(enc.from_slice::<OptAndMap>(&bytes).unwrap(), expected);

    let none_val = OptAndMap {
        id: 3,
        part: None,
        extra: BTreeMap::from([(String::from("k"), 9)]),
    };
    let bytes = enc.to_vec(&none_val).unwrap();
    assert_eq!(enc.from_slice::<OptAndMap>(&bytes).unwrap(), none_val);

    // Partial PartA (a1 present, a2 missing) must report an error instead of
    // silently returning None.
    assert!(musli::json::from_str::<OptAndMap>(r#"{"id":4,"a1":5,"x":10}"#).is_err());
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct GenericEnvelope<T> {
    id: u32,
    #[musli(flatten)]
    payload: T,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct GenericMapWrapper<V> {
    id: u32,
    #[musli(flatten)]
    extra: BTreeMap<String, V>,
}

#[test]
fn flatten_generic_containers() {
    use musli::alloc::Global;
    use musli::de::DecodeFields;

    // Compile-time dispatch: structs are incremental, enums use replay.
    const {
        assert!(<GenericEnvelope<Base> as DecodeFields<'_, Text, Global>>::IS_INCREMENTAL);
        assert!(
            !<GenericEnvelope<InternalShape> as DecodeFields<'_, Text, Global>>::IS_INCREMENTAL
        );
        assert!(<GenericMapWrapper<u32> as DecodeFields<'_, Text, Global>>::IS_INCREMENTAL);
    }

    let struct_env = GenericEnvelope {
        id: 1,
        payload: Base {
            val: String::from("generic-struct"),
        },
    };
    musli::json::test::rt::<_, Text>(GenericEnvelope {
        id: 1,
        payload: Base {
            val: String::from("generic-struct"),
        },
    });
    let storage_enc = musli::storage::Encoding::new().with_mode::<Text>();
    let bytes = storage_enc.to_vec(&struct_env).unwrap();
    assert_eq!(
        storage_enc
            .from_slice::<GenericEnvelope<Base>>(&bytes)
            .unwrap(),
        struct_env
    );

    // Instantiated with an enum: automatically falls back to replay.
    let enum_env = GenericEnvelope {
        id: 2,
        payload: InternalShape::Rect { w: 4, h: 8 },
    };
    musli::json::test::rt::<_, Text>(GenericEnvelope {
        id: 2,
        payload: InternalShape::Rect { w: 4, h: 8 },
    });
    musli::descriptive::test::rt::<_, Text>(enum_env);

    // Value type V = u32 does not implement DecodeFields; BTreeMap<String, u32> does.
    let map_env = GenericMapWrapper {
        id: 3,
        extra: BTreeMap::from([(String::from("a"), 10u32), (String::from("b"), 20u32)]),
    };
    let bytes = storage_enc.to_vec(&map_env).unwrap();
    assert_eq!(
        storage_enc
            .from_slice::<GenericMapWrapper<u32>>(&bytes)
            .unwrap(),
        map_env
    );
}

#[test]
fn flatten_custom_with_uses_replay() {
    mod custom_base {
        use musli::{Decode, Decoder, Encode, Encoder};

        use super::Base;

        pub(super) fn encode<M, E>(value: &Base, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder<Mode = M>,
            Base: Encode<M>,
        {
            value.encode(encoder)
        }

        pub(super) fn decode<'de, M, D>(decoder: D) -> Result<Base, D::Error>
        where
            D: Decoder<'de, Mode = M>,
            Base: Decode<'de, M, D::Allocator>,
        {
            Base::decode(decoder)
        }
    }

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct WithCustomFlatten {
        id: u32,
        #[musli(flatten, with = custom_base)]
        base: Base,
    }

    let expected = WithCustomFlatten {
        id: 9,
        base: Base {
            val: String::from("custom"),
        },
    };
    let json = musli::json::to_string(&expected).unwrap();
    assert_eq!(json, r#"{"id":9,"val":"custom"}"#);
    let decoded: WithCustomFlatten = musli::json::from_str(&json).unwrap();
    assert_eq!(decoded, expected);
}
