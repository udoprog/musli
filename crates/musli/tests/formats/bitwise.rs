#![allow(clippy::assertions_on_constants)]

use core::marker::PhantomData;
use core::num::{NonZero, Saturating, Wrapping};

use musli::compat::Sequence;
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
#[repr(C)]
struct BitwiseTuple(u32, u32, ());

const _: () = assert!(musli::is_bitwise_encode::<BitwiseTuple>());
const _: () = assert!(musli::is_bitwise_decode::<BitwiseTuple>());

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
#[repr(C)]
struct Bitwise {
    a: u32,
    b: u32,
    pad: (),
}

const _: () = assert!(musli::is_bitwise_encode::<Bitwise>());
const _: () = assert!(musli::is_bitwise_decode::<Bitwise>());

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
struct Zst {}

const _: () = assert!(musli::is_bitwise_encode::<Zst>());
const _: () = assert!(musli::is_bitwise_decode::<Zst>());

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
struct Zst2 {
    a: (),
}

const _: () = assert!(musli::is_bitwise_encode::<Zst2>());
const _: () = assert!(musli::is_bitwise_decode::<Zst2>());

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
#[repr(C)]
struct NotBitwise {
    a: u32,
    b: u16,
}

const _: () = assert!(!musli::is_bitwise_encode::<NotBitwise>());
const _: () = assert!(!musli::is_bitwise_decode::<NotBitwise>());

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
#[repr(C)]
struct BitwiseChar {
    a: char,
    b: u32,
}

const _: () = assert!(musli::is_bitwise_encode::<BitwiseChar>());
const _: () = assert!(!musli::is_bitwise_decode::<BitwiseChar>());

#[derive(Debug, PartialEq, Decode, Encode)]
#[musli(packed)]
#[repr(C)]
struct BitwiseNonZero {
    a: NonZero<u32>,
    b: u32,
}

const _: () = assert!(musli::is_bitwise_encode::<BitwiseNonZero>());
const _: () = assert!(!musli::is_bitwise_decode::<BitwiseNonZero>());

#[cfg(target_has_atomic = "8")]
#[derive(Debug, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithAtomicBool {
    a: core::sync::atomic::AtomicBool,
}

// An atomic boolean must not be bitwise decoded, since not every byte is a
// valid bool.
#[test]
#[cfg(target_has_atomic = "8")]
fn atomic_bool_is_not_bitwise_decode() {
    assert!(!musli::is_bitwise_decode::<core::sync::atomic::AtomicBool>());
    assert!(!musli::is_bitwise_decode::<WithAtomicBool>());
}

#[test]
#[cfg(target_has_atomic = "8")]
fn atomic_bool_rejects_invalid_byte() {
    use core::sync::atomic::{AtomicBool, Ordering};

    assert!(musli::packed::from_slice::<AtomicBool>(&[2]).is_err());
    assert!(musli::storage::from_slice::<AtomicBool>(&[2]).is_err());
    assert!(musli::packed::from_slice::<[AtomicBool; 2]>(&[1, 2]).is_err());
    assert!(musli::packed::from_slice::<WithAtomicBool>(&[2]).is_err());

    let value = musli::packed::from_slice::<AtomicBool>(&[1]).unwrap();
    assert!(value.load(Ordering::Relaxed));
    let value = musli::packed::from_slice::<AtomicBool>(&[0]).unwrap();
    assert!(!value.load(Ordering::Relaxed));
}

macro_rules! assert_bitwise {
    ($($ty:ty: $encode:literal, $decode:literal;)*) => {
        $(
            const _: () = assert!(musli::is_bitwise_encode::<$ty>() == $encode);
            const _: () = assert!(musli::is_bitwise_decode::<$ty>() == $decode);
        )*
    };
}

assert_bitwise! {
    // Type: encode, decode;
    (): true, true;
    PhantomData<String>: true, true;
    Sequence<()>: true, true;
    u8: true, true;
    u16: true, true;
    u32: true, true;
    u64: true, true;
    u128: true, true;
    usize: true, true;
    i8: true, true;
    i16: true, true;
    i32: true, true;
    i64: true, true;
    i128: true, true;
    isize: true, true;
    f32: true, true;
    f64: true, true;
    bool: true, false;
    char: true, false;
    NonZero<u8>: true, false;
    NonZero<u16>: true, false;
    NonZero<u32>: true, false;
    NonZero<u64>: true, false;
    NonZero<u128>: true, false;
    NonZero<usize>: true, false;
    NonZero<i8>: true, false;
    NonZero<i16>: true, false;
    NonZero<i32>: true, false;
    NonZero<i64>: true, false;
    NonZero<i128>: true, false;
    NonZero<isize>: true, false;
    [u32; 4]: true, true;
    [[u16; 2]; 3]: true, true;
    [Bitwise; 2]: true, true;
    // Only copied if the elements are in both directions, since the length is
    // left out.
    [bool; 2]: false, false;
    [char; 2]: false, false;
    [NonZero<u32>; 2]: false, false;
    [BitwiseChar; 2]: false, false;
    [bool; 0]: true, true;
    [NotBitwise; 2]: false, false;
    [String; 0]: false, false;
    Wrapping<u32>: true, true;
    Wrapping<char>: true, false;
    Saturating<u32>: true, true;
    Saturating<bool>: true, false;
    (u32, u32): false, false;
    Option<u8>: false, false;
    String: false, false;
    Vec<u8>: false, false;
}

#[cfg(target_has_atomic = "8")]
assert_bitwise! {
    core::sync::atomic::AtomicBool: false, false;
    core::sync::atomic::AtomicU8: false, true;
    core::sync::atomic::AtomicI8: false, true;
}

#[cfg(target_has_atomic = "16")]
assert_bitwise! {
    core::sync::atomic::AtomicU16: false, true;
    core::sync::atomic::AtomicI16: false, true;
}

#[cfg(target_has_atomic = "32")]
assert_bitwise! {
    core::sync::atomic::AtomicU32: false, true;
    [core::sync::atomic::AtomicU32; 2]: false, false;
    core::sync::atomic::AtomicI32: false, true;
}

#[cfg(target_has_atomic = "64")]
assert_bitwise! {
    core::sync::atomic::AtomicU64: false, true;
    core::sync::atomic::AtomicI64: false, true;
}

#[cfg(target_has_atomic = "ptr")]
assert_bitwise! {
    core::sync::atomic::AtomicUsize: false, true;
    core::sync::atomic::AtomicIsize: false, true;
}
