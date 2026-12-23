//! Numbers which are read as another type than the one they were written as.

#![cfg(feature = "test")]

use core::fmt;

use musli::de::{DecodeOwned, Visitor};
use musli::mode::Binary;
use musli::{Allocator, Context, Decode, Decoder, Encode, descriptive, value};

/// Convert through the descriptive format.
#[track_caller]
fn descriptive<T, U>(from: T) -> Result<U, descriptive::Error>
where
    T: Encode<Binary>,
    U: DecodeOwned<Binary, musli::alloc::Global>,
{
    let bytes = descriptive::to_vec(&from).unwrap();
    descriptive::from_slice(&bytes)
}

/// Convert through a value.
#[track_caller]
fn value<T, U>(from: T) -> Result<U, value::Error>
where
    T: Encode<Binary>,
    U: DecodeOwned<Binary, musli::alloc::Global>,
{
    let value = value::encode(from).unwrap();
    value::decode(&value)
}

/// Conversions which the descriptive format and `Value` agree on.
macro_rules! converts {
    ($($from:expr => $($to:expr),+;)*) => {
        $($(
            let (from, to) = ($from, $to);
            let what = concat!(stringify!($from), " => ", stringify!($to));
            assert_eq!(descriptive(from).as_ref(), Ok(&to), "descriptive: {what}");
            assert_eq!(value(from).as_ref(), Ok(&to), "value: {what}");
        )+)*
    };
}

/// Conversions which are an error both in the descriptive format and `Value`.
macro_rules! rejects {
    ($($from:expr => $($to:ty),+;)*) => {
        $($(
            let what = concat!(stringify!($from), " => ", stringify!($to));
            let actual = descriptive::<_, $to>($from);
            assert!(actual.is_err(), "descriptive: {what}: {actual:?}");
            let actual = value::<_, $to>($from);
            assert!(actual.is_err(), "value: {what}: {actual:?}");
        )+)*
    };
}

/// Conversions which would change the number. `Value` rounds these, the
/// descriptive format does not.
macro_rules! inexact {
    ($($from:expr => $($to:ty),+;)*) => {
        $($(
            let what = concat!(stringify!($from), " => ", stringify!($to));
            let actual = descriptive::<_, $to>($from);
            assert!(actual.is_err(), "descriptive: {what}: {actual:?}");
        )+)*
    };
}

#[test]
fn integers() {
    converts! {
        0i8 => 0u8, 0u128, 0i128, 0usize, 0isize;
        127i8 => 127u8, 127u16, 127i64;
        200i32 => 200u8, 200u16, 200i16, 200u128;
        200i64 => 200u8, 200usize, 200isize;
        255i16 => 255u8, 255i128;
        65535i32 => 65535u16;
        i64::MAX => i64::MAX as u64, i64::MAX as u128, i64::MAX as i128;
        i128::MAX => i128::MAX as u128;
        i128::MIN => i128::MIN;
        -1i64 => -1i8, -1i16, -1i128, -1isize;
        -128i32 => -128i8;
        300u32 => 300u16, 300i16, 300u128;
        127u64 => 127i8, 127u8;
        u64::MAX => u64::MAX as u128, u64::MAX as i128;
        u128::MAX => u128::MAX;
    }

    rejects! {
        256i32 => u8, i8;
        300u32 => u8, i8;
        200i32 => i8;
        128u8 => i8;
        -1i8 => u8, u16, u32, u64, u128, usize;
        -129i32 => i8, u8;
        i64::MIN => u64, i32;
        u64::MAX => i64, u32, isize;
        i128::MIN => u128, i64;
        i128::MAX => u64, i64;
        u128::MAX => i128, u64;
    }
}

#[test]
fn floats_to_integers() {
    converts! {
        1.0f32 => 1u8, 1u32, 1i32, 1u128, 1i128;
        1.0f64 => 1u8, 1i64, 1usize, 1isize;
        0.0f32 => 0u8, 0i8;
        -0.0f64 => 0u8, 0i8;
        255.0f64 => 255u8;
        -128.0f64 => -128i8, -128i128;
        9007199254740992.0f64 => 9007199254740992u64;
        1.7014118346046923e38f64 => 1u128 << 127;
        -1.7014118346046923e38f64 => i128::MIN;
    }

    rejects! {
        256.0f64 => u8, i8;
        -1.0f32 => u8, u128;
        128.0f32 => i8;
        -129.0f64 => i8;
        3.402823669209385e38f64 => u128, i128;
        1.7014118346046923e38f64 => i128;
        -3.402823669209385e38f64 => i128, u128;
        f32::NAN => u8, i32;
        f64::NAN => u128, i128;
        f64::INFINITY => u128, i128, u8;
        f64::NEG_INFINITY => u128, i128, i8;
    }

    inexact! {
        1.5f32 => u32, i32;
        0.1f64 => u8, i8;
        -0.5f64 => u8, i8;
        255.9f64 => u8;
    }
}

#[test]
fn integers_to_floats() {
    converts! {
        5u32 => 5.0f32, 5.0f64;
        5i32 => 5.0f32, 5.0f64;
        -5i8 => -5.0f32, -5.0f64;
        0u8 => 0.0f32, 0.0f64;
        16777216u32 => 16777216.0f32;
        9007199254740992u64 => 9007199254740992.0f64, 9007199254740992.0f32;
        i64::MIN => -9223372036854775808.0f64, -9223372036854775808.0f32;
        i128::MIN => -1.7014118346046923e38f64;
        1u128 << 127 => 1.7014118346046923e38f64, 1.7014118e38f32;
    }

    inexact! {
        16777217u32 => f32;
        -16777217i32 => f32;
        9007199254740993u64 => f64, f32;
        u64::MAX => f64, f32;
        i64::MAX => f64;
        u128::MAX => f64, f32;
        i128::MAX => f64, f32;
    }
}

#[test]
fn floats() {
    converts! {
        1.5f32 => 1.5f32, 1.5f64;
        1.5f64 => 1.5f32, 1.5f64;
        0.1f32 => 0.1f32 as f64;
        0.1f64 => 0.1f64;
        f32::MAX => f32::MAX as f64;
        f32::MIN_POSITIVE => f32::MIN_POSITIVE as f64;
        f64::INFINITY => f32::INFINITY;
        f32::NEG_INFINITY => f64::NEG_INFINITY;
    }

    inexact! {
        0.1f64 => f32;
        f64::MAX => f32;
        f64::MIN_POSITIVE => f32;
    }

    assert!(descriptive::<_, f64>(f32::NAN).unwrap().is_nan());
    assert!(descriptive::<_, f32>(f64::NAN).unwrap().is_nan());
    assert!(descriptive::<_, f64>(-0.0f32).unwrap().is_sign_negative());

    // The exact bits are kept if the type is the same.
    let nan = f64::from_bits(0x7ff8_0000_0000_1234);
    assert_eq!(descriptive::<_, f64>(nan).unwrap().to_bits(), nan.to_bits());
    let nan = f32::from_bits(0x7fc0_1234);
    assert_eq!(descriptive::<_, f32>(nan).unwrap().to_bits(), nan.to_bits());
}

#[test]
fn error_message() {
    let error = descriptive::<_, u8>(-1i32).unwrap_err();
    assert_eq!(error.to_string(), "Number -1 cannot be represented as u8");
}

/// A number which is decoded without knowing its type.
#[derive(Debug, PartialEq)]
struct Any(String);

impl<'de, M, A> Decode<'de, M, A> for Any
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        struct NumberVisitor;

        macro_rules! visitor {
            ($($name:ident, $ty:ty);* $(;)?) => {
                #[musli::trait_defaults]
                impl<'de, C> Visitor<'de, C> for NumberVisitor
                where
                    C: Context,
                {
                    type Ok = Any;

                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        write!(f, "a number")
                    }

                    $(
                        fn $name(self, _: C, value: $ty) -> Result<Self::Ok, Self::Error> {
                            Ok(Any(format!("{value}{}", stringify!($ty))))
                        }
                    )*
                }
            }
        }

        visitor! {
            visit_u8, u8;
            visit_u16, u16;
            visit_u32, u32;
            visit_u64, u64;
            visit_u128, u128;
            visit_i8, i8;
            visit_i16, i16;
            visit_i32, i32;
            visit_i64, i64;
            visit_i128, i128;
            visit_f32, f32;
            visit_f64, f64;
        }

        decoder.decode_number(NumberVisitor)
    }
}

#[test]
fn decode_number() {
    macro_rules! test {
        ($($number:expr),* $(,)?) => {
            $(
                let actual = descriptive::<_, Any>($number).unwrap();
                assert_eq!(actual, Any(String::from(stringify!($number))));
            )*
        }
    }

    test! {
        7u8, 7u16, 7u32, 7u64, 7u128, -7i8, -7i16, -7i32, -7i64, -7i128, 1.5f32, -1.5f64,
    }

    // The value after it is decoded from the right position.
    let bytes = descriptive::to_vec(&(300u32, 42u8)).unwrap();
    let (first, second): (Any, u8) = descriptive::from_slice(&bytes).unwrap();
    assert_eq!(first, Any(String::from("300u32")));
    assert_eq!(second, 42);

    assert!(descriptive::<_, Any>("string").is_err());
    assert!(descriptive::from_slice::<Any>(&[]).is_err());
}
