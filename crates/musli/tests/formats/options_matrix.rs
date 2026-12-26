//! Round trip numbers through every combination of [`Options`] that the
//! non-descriptive and descriptive binary formats support.

#![cfg(all(feature = "storage", feature = "wire", feature = "descriptive"))]

use core::fmt;
use core::num::NonZero;

use musli::alloc::Global;
use musli::mode::Binary;
use musli::options::{self, Options};
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
struct Numbers {
    a: u8,
    b: u16,
    c: u32,
    d: u64,
    e: u128,
    f: i8,
    g: i16,
    h: i32,
    i: i64,
    j: i128,
    m: f32,
    n: f64,
}

fn numbers() -> [Numbers; 4] {
    [
        Numbers {
            a: 0,
            b: 0,
            c: 0,
            d: 0,
            e: 0,
            f: 0,
            g: 0,
            h: 0,
            i: 0,
            j: 0,
            m: 0.0,
            n: 0.0,
        },
        Numbers {
            a: u8::MAX,
            b: u16::MAX,
            c: u32::MAX,
            d: u64::MAX,
            e: u128::MAX,
            f: i8::MAX,
            g: i16::MAX,
            h: i32::MAX,
            i: i64::MAX,
            j: i128::MAX,
            m: f32::MAX,
            n: f64::MAX,
        },
        Numbers {
            a: 1,
            b: 1,
            c: 1,
            d: 1,
            e: 1,
            f: i8::MIN,
            g: i16::MIN,
            h: i32::MIN,
            i: i64::MIN,
            j: i128::MIN,
            m: f32::MIN,
            n: f64::MIN,
        },
        Numbers {
            a: 127,
            b: 128,
            c: 16384,
            d: 1 << 63,
            e: 1 << 127,
            f: -1,
            g: -1,
            h: -1,
            i: -1,
            j: -1,
            m: -0.0,
            n: f64::EPSILON,
        },
    ]
}

/// Platform sized integers, kept within the narrowest configured pointer width
/// so that every row of the matrix can represent them.
#[derive(Debug, PartialEq, Encode, Decode)]
struct Sizes {
    a: usize,
    b: isize,
}

macro_rules! matrix {
    ($($name:ident => $opt:expr),* $(,)?) => {
        $(
            const $name: Options = $opt;
        )*

        #[test]
        fn round_trip_numbers() {
            $({
                const STORAGE: musli::storage::Encoding<$name> =
                    musli::storage::Encoding::new().with_options();
                const WIRE: musli::wire::Encoding<$name> =
                    musli::wire::Encoding::new().with_options();
                const DESCRIPTIVE: musli::descriptive::Encoding<$name> =
                    musli::descriptive::Encoding::new().with_options();

                let name = stringify!($name);

                for value in &numbers() {
                    let bytes = STORAGE.to_vec(value).expect(name);
                    let back: Numbers = STORAGE.from_slice(&bytes).expect(name);
                    assert_eq!(&back, value, "storage {name}");

                    let bytes = WIRE.to_vec(value).expect(name);
                    let back: Numbers = WIRE.from_slice(&bytes).expect(name);
                    assert_eq!(&back, value, "wire {name}");

                    let bytes = DESCRIPTIVE.to_vec(value).expect(name);
                    let back: Numbers = DESCRIPTIVE.from_slice(&bytes).expect(name);
                    assert_eq!(&back, value, "descriptive {name}");
                }

                for value in [
                    Sizes { a: 0, b: 0 },
                    Sizes { a: u32::MAX as usize, b: i32::MAX as isize },
                    Sizes { a: 1, b: i32::MIN as isize },
                    Sizes { a: 127, b: -1 },
                ] {
                    let bytes = STORAGE.to_vec(&value).expect(name);
                    let back: Sizes = STORAGE.from_slice(&bytes).expect(name);
                    assert_eq!(back, value, "storage sizes {name}");

                    let bytes = WIRE.to_vec(&value).expect(name);
                    let back: Sizes = WIRE.from_slice(&bytes).expect(name);
                    assert_eq!(back, value, "wire sizes {name}");

                    let bytes = DESCRIPTIVE.to_vec(&value).expect(name);
                    let back: Sizes = DESCRIPTIVE.from_slice(&bytes).expect(name);
                    assert_eq!(back, value, "descriptive sizes {name}");
                }
            })*
        }
    };
}

matrix! {
    DEFAULT => options::new().build(),
    FIXED => options::new().fixed().build(),
    VARIABLE => options::new().variable().build(),
    FIXED_BE => options::new().fixed().byte_order(options::ByteOrder::Big).build(),
    FIXED_LE => options::new().fixed().byte_order(options::ByteOrder::Little).build(),
    FIXED_NATIVE => options::new().fixed().native_byte_order().build(),
    VARIABLE_BE => options::new().variable().byte_order(options::ByteOrder::Big).build(),
    FIXED_PTR32 => options::new().fixed().pointer(options::Width::U32).build(),
    FIXED_PTR64 => options::new().fixed().pointer(options::Width::U64).build(),
    VAR_PTR32 => options::new().variable().pointer(options::Width::U32).build(),
    INT_FIXED_FLOAT_VAR => options::new()
        .integer(options::Integer::Fixed)
        .float(options::Float::Variable)
        .build(),
    INT_VAR_FLOAT_FIXED => options::new()
        .integer(options::Integer::Variable)
        .float(options::Float::Fixed)
        .build(),
}

/// A type which can be copied bitwise if the options match its layout.
#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct Point {
    x: u32,
    y: u32,
}

/// A type which can only be copied bitwise when it's encoded.
#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Id {
    id: NonZero<u32>,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Mixed {
    id: NonZero<u32>,
    point: Point,
    #[musli(packed)]
    tuple: (u32, u32),
    points: Vec<Point>,
    ids: Vec<NonZero<u32>>,
    array: [u16; 3],
}

/// The configured byte order applies to every value, regardless of whether it
/// could have been copied bitwise if it was the native one.
#[test]
fn storage_byte_order() {
    #[track_caller]
    fn check<T>(value: T, numbers: &[&[u8]])
    where
        T: fmt::Debug + PartialEq + Encode<Binary> + for<'de> Decode<'de, Binary, Global>,
    {
        const BE: musli::storage::Encoding<FIXED_BE> =
            musli::storage::Encoding::new().with_options();
        const LE: musli::storage::Encoding<FIXED_LE> =
            musli::storage::Encoding::new().with_options();

        let bytes = BE.to_vec(&value).unwrap();
        assert_eq!(bytes, numbers.concat(), "big endian {value:?}");
        assert_eq!(BE.from_slice::<T>(&bytes).unwrap(), value);

        // The same numbers, each with its bytes in the opposite order.
        let expected = numbers
            .iter()
            .flat_map(|n| n.iter().rev().copied())
            .collect::<Vec<_>>();

        let bytes = LE.to_vec(&value).unwrap();
        assert_eq!(bytes, expected, "little endian {value:?}");
        assert_eq!(LE.from_slice::<T>(&bytes).unwrap(), value);
    }

    let one = &1u32.to_be_bytes()[..];
    let two = &2u32.to_be_bytes()[..];
    let three = &3u32.to_be_bytes()[..];
    let len = &2usize.to_be_bytes()[..];

    let id = |n| NonZero::new(n).unwrap();

    check(1u32, &[one]);
    check(id(1), &[one]);
    check(Id { id: id(1) }, &[one]);
    check(Point { x: 1, y: 2 }, &[one, two]);
    check((Point { x: 1, y: 2 }, 3u32), &[len, one, two, three]);
    check(vec![1u32, 2], &[len, one, two]);
    check(vec![id(1), id(2)], &[len, one, two]);
    check(
        vec![Point { x: 1, y: 2 }, Point { x: 3, y: 1 }],
        &[len, one, two, three, one],
    );
}

#[test]
fn round_trip_mixed() {
    macro_rules! test {
        ($($opt:ident),*) => {
            $({
                const STORAGE: musli::storage::Encoding<$opt> =
                    musli::storage::Encoding::new().with_options();

                let value = Mixed {
                    id: NonZero::new(1).unwrap(),
                    point: Point { x: 1, y: 2 },
                    tuple: (3, 4),
                    points: vec![Point { x: 5, y: 6 }, Point { x: 7, y: 8 }],
                    ids: vec![NonZero::new(9).unwrap(), NonZero::new(10).unwrap()],
                    array: [11, 12, 13],
                };

                let bytes = STORAGE.to_vec(&value).unwrap();
                let back: Mixed = STORAGE.from_slice(&bytes).unwrap();
                assert_eq!(back, value, "{}", stringify!($opt));
            })*
        };
    }

    test!(
        DEFAULT,
        FIXED,
        FIXED_BE,
        FIXED_LE,
        FIXED_NATIVE,
        VARIABLE_BE
    );
}

/// A number which does not fit the type it's decoded as is an error in every
/// format, rather than being truncated.
#[test]
fn too_large_is_rejected() {
    macro_rules! test {
        ($($format:ident),*) => {
            $({
                let bytes = musli::$format::to_vec(&u32::from(u16::MAX)).unwrap();
                assert_eq!(musli::$format::from_slice::<u16>(&bytes).unwrap(), u16::MAX);

                let bytes = musli::$format::to_vec(&(u32::from(u16::MAX) + 1)).unwrap();
                assert!(musli::$format::from_slice::<u16>(&bytes).is_err());

                let bytes = musli::$format::to_vec(&(u64::from(u32::MAX) + 1)).unwrap();
                assert!(musli::$format::from_slice::<u32>(&bytes).is_err());
            })*
        };
    }

    test!(storage, wire, descriptive);
}
