//! A `usize` or `isize` with a fixed width is tagged with the number of bytes
//! which follow, so that it can be skipped over.

use core::fmt::Debug;

use rust_alloc::vec;
use rust_alloc::vec::Vec;

use crate::alloc::Global;
use crate::de::DecodeOwned;
use crate::mode::Binary;
use crate::options::{self, ByteOrder, Options, Width};
use crate::wire::Encoding;
use crate::wire::tag::{Kind, Tag};
use crate::{Decode, Encode};

const FIXED: Options = options::new().fixed().build();
const PTR8: Options = options::new().pointer(Width::U8).build();
const PTR16: Options = options::new().pointer(Width::U16).build();
const PTR32: Options = options::new().pointer(Width::U32).build();
const PTR64: Options = options::new().pointer(Width::U64).build();
const PTR32_BE: Options = options::new()
    .pointer(Width::U32)
    .byte_order(ByteOrder::Big)
    .build();

/// Test that `value` is written as `tag` followed by `data`, and that out of
/// all tags only `tag` and `old` are accepted in front of `data`.
#[track_caller]
fn check<const OPT: Options, T>(value: T, tag: u8, old: u8, data: &[u8])
where
    T: Debug + PartialEq + Encode<Binary> + DecodeOwned<Binary, Global>,
{
    let encoding = Encoding::new().with_options::<OPT>();

    let mut bytes = vec![tag];
    bytes.extend_from_slice(data);
    assert_eq!(encoding.to_vec(&value).unwrap(), bytes);

    for byte in 0..=u8::MAX {
        bytes[0] = byte;

        let actual = encoding.from_slice::<T>(&bytes).ok();
        let accepted = byte == tag || byte == old;
        assert_eq!(actual.as_ref(), accepted.then_some(&value), "{byte:#x}");
    }
}

#[test]
fn tags() {
    check::<PTR8, _>(5usize, 0x41, 0x42, &[5]);
    check::<PTR16, _>(5usize, 0x42, 0x44, &[5, 0]);
    check::<PTR32, _>(5usize, 0x44, 0x48, &[5, 0, 0, 0]);
    check::<PTR64, _>(5usize, 0x48, 0x50, &[5, 0, 0, 0, 0, 0, 0, 0]);
    check::<PTR32_BE, _>(5usize, 0x44, 0x48, &[0, 0, 0, 5]);

    check::<PTR8, _>(-2isize, 0x41, 0x42, &[0xfe]);
    check::<PTR16, _>(-2isize, 0x42, 0x44, &[0xfe, 0xff]);
    check::<PTR32, _>(-2isize, 0x44, 0x48, &[0xfe, 0xff, 0xff, 0xff]);
    check::<PTR64, _>(
        -2isize,
        0x48,
        0x50,
        &[0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
    );
    check::<PTR32_BE, _>(-2isize, 0x44, 0x48, &[0xff, 0xff, 0xff, 0xfe]);
}

#[test]
fn default_options_are_variable() {
    assert_eq!(crate::wire::to_vec(&5usize).unwrap(), [0xc5]);
    assert_eq!(crate::wire::to_vec(&300usize).unwrap(), [0xff, 0xac, 0x02]);
    assert_eq!(crate::wire::to_vec(&-2isize).unwrap(), [0xc3]);
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(crate, name(type = usize))]
struct Named {
    #[musli(name = 7)]
    value: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(crate, name(type = usize))]
struct From {
    #[musli(name = 0)]
    prefix: u32,
    #[musli(name = 1)]
    unsigned: usize,
    #[musli(name = 2)]
    signed: isize,
    #[musli(name = 3)]
    named: Named,
    #[musli(name = 4)]
    list: Vec<usize>,
    #[musli(name = 5)]
    suffix: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(crate, name(type = usize))]
struct To {
    #[musli(name = 0)]
    prefix: u32,
    #[musli(name = 5)]
    suffix: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(crate, tag(value = 100, type = usize), name(type = usize))]
enum Internal {
    #[musli(name = 1, name(type = usize))]
    Variant {
        #[musli(name = 0)]
        a: usize,
        #[musli(name = 1)]
        b: u32,
    },
}

#[track_caller]
fn check_skip<const OPT: Options>() {
    let encoding = Encoding::new().with_options::<OPT>();

    let bytes = encoding
        .to_vec(&From {
            prefix: 10,
            unsigned: 20,
            signed: -30,
            named: Named { value: 40 },
            list: vec![50, 60],
            suffix: 70,
        })
        .unwrap();

    assert_eq!(
        encoding.from_slice::<To>(&bytes).unwrap(),
        To {
            prefix: 10,
            suffix: 70
        }
    );

    let expected = Internal::Variant { a: 10, b: 20 };
    let bytes = encoding.to_vec(&expected).unwrap();
    assert_eq!(encoding.from_slice::<Internal>(&bytes).unwrap(), expected);
}

#[test]
fn skip() {
    check_skip::<FIXED>();
    check_skip::<PTR8>();
    check_skip::<PTR16>();
    check_skip::<PTR32>();
    check_skip::<PTR64>();
    check_skip::<PTR32_BE>();
}

/// The old tag is also the right one for a value of that size, so skipping goes
/// by the tag as it is.
#[test]
fn skip_goes_by_the_tag() {
    let encoding = Encoding::new().with_options::<PTR32>();

    let mut bytes = vec![Tag::new(Kind::Sequence, 2).byte(), 0x44, 1, 0, 0, 0, 0x48];
    bytes.extend_from_slice(&[0; 4]);
    assert!(encoding.from_slice::<Empty>(&bytes).is_err());
    bytes.extend_from_slice(&[0; 4]);
    assert_eq!(encoding.from_slice::<Empty>(&bytes).unwrap(), Empty {});
}

#[derive(Debug, PartialEq, Decode)]
#[musli(crate, name(type = usize))]
struct Empty {}
