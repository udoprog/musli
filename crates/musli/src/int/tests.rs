use std::fmt;
use std::vec::Vec;

use rust_alloc::vec;

use crate::context;
use crate::fixed::FixedBytes;
use crate::int::continuation as c;
use crate::int::zigzag as zig;
use crate::int::{Signed, Unsigned};

#[cfg(not(miri))]
const ITER: usize = 10000;
#[cfg(miri)]
const ITER: usize = 100;

#[test]
fn basic_continuation() {
    crate::alloc::default(|alloc| {
        let cx = context::new_in(alloc);
        let mut bytes = FixedBytes::<8>::new();
        c::encode(&cx, &mut bytes, 5000u32).unwrap();
        assert_eq!(bytes.as_slice(), &[0b1000_1000, 0b0010_0111]);

        let cx = context::new_in(alloc);
        let number: u32 = c::decode(&cx, bytes.as_slice()).unwrap();
        assert_eq!(number, 5000u32);
    })
}

#[test]
fn test_continuation_encoding() {
    use rand::prelude::*;

    fn rt<T>(expected: T)
    where
        T: PartialEq<T> + fmt::Debug + Unsigned,
    {
        crate::alloc::default(|alloc| {
            let mut out = Vec::new();
            let cx = crate::context::new_in(alloc);
            c::encode(&cx, &mut out, expected).unwrap();
            c::encode(&cx, &mut out, expected).unwrap();
            let mut data = out.as_slice();
            let cx = context::new_in(alloc);
            let a: T = c::decode(&cx, &mut data).unwrap();
            let b: T = c::decode(&cx, &mut data).unwrap();
            assert!(data.is_empty());
            assert_eq!(a, expected);
            assert_eq!(b, expected);
        })
    }

    fn encode<T>(value: T) -> Vec<u8>
    where
        T: Unsigned,
    {
        crate::alloc::default(|alloc| {
            let mut out = Vec::new();
            let cx = crate::context::new_in(alloc);
            c::encode(&cx, crate::wrap::wrap(&mut out), value).unwrap();
            out
        })
    }

    macro_rules! test {
        ($ty:ty) => {{
            rt::<$ty>(0);
            rt::<$ty>(1);
            rt::<$ty>(42);
            rt::<$ty>(127);
            rt::<$ty>(128);
            rt::<$ty>(128 << 8);
            rt::<$ty>(<$ty>::MAX);

            let mut rng = StdRng::seed_from_u64(0xfd80fd80fd80fd80);

            for _ in 0..ITER {
                let value = rng.random::<u64>() as usize;
                rt(value);
            }
        }};
    }

    test!(usize);
    test!(u16);
    test!(u32);
    test!(u64);
    test!(u128);

    assert_eq!(encode(1000u128), vec![232, 7]);
}

#[test]
fn test_zigzag() {
    assert_eq!(super::zigzag::encode(-1i32), 1u32);
    assert_eq!(super::zigzag::encode(-2i32), 3u32);

    fn rt<T>(value: T, expected: T::Unsigned)
    where
        T: fmt::Debug + Signed + PartialEq,
        T::Unsigned: fmt::Debug + PartialEq,
    {
        assert_eq!(zig::encode(value), expected);
        assert_eq!(zig::decode(expected), value);
    }

    macro_rules! test {
        ($signed:ty, $unsigned:ty) => {
            rt::<$signed>(0, 0);
            rt::<$signed>(-1, 1);
            rt::<$signed>(1, 2);
            rt::<$signed>(-2, 3);
            rt::<$signed>(2, 4);
            rt::<$signed>(<$signed>::MAX, <$unsigned>::MAX - 1);
            rt::<$signed>(<$signed>::MIN, <$unsigned>::MAX);
        };
    }

    test!(isize, usize);
    test!(i16, u16);
    test!(i32, u32);
    test!(i64, u64);
    test!(i128, u128);
}

/// The last byte of an encoded number can hold more bits than are left in the
/// type, which must be an error rather than being truncated.
#[test]
fn test_continuation_overflow() {
    fn decode<T>(mut bytes: &[u8]) -> Option<T>
    where
        T: Unsigned,
    {
        let cx = context::new();
        let value = c::decode(&cx, &mut bytes).ok()?;
        assert!(bytes.is_empty());
        Some(value)
    }

    macro_rules! test {
        ($ty:ty, $groups:expr, $last:expr) => {{
            let mut bytes = vec![0xff; $groups];

            bytes.push($last);
            assert_eq!(decode::<$ty>(&bytes), Some(<$ty>::MAX));

            // The first number which doesn't fit.
            let mut bytes = vec![0x80; $groups];
            bytes.push($last + 1);
            assert_eq!(decode::<$ty>(&bytes), None);

            // Every bit past the end set.
            bytes[$groups] = 0x7f;
            assert_eq!(decode::<$ty>(&bytes), None);

            // One group too many.
            let mut bytes = vec![0x80; $groups + 1];
            bytes.push(0);
            assert_eq!(decode::<$ty>(&bytes), None);
        }};
    }

    test!(u8, 1, 0b1);
    test!(u16, 2, 0b11);
    test!(u32, 4, 0b1111);
    test!(u64, 9, 0b1);
    test!(u128, 18, 0b11);

    #[cfg(target_pointer_width = "32")]
    test!(usize, 4, 0b1111);
    #[cfg(target_pointer_width = "64")]
    test!(usize, 9, 0b1);
}
