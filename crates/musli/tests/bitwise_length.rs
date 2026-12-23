//! Types which only have their length encoded when they are not bitwise, such as
//! arrays, have to be encoded and decoded in the same way even if what they
//! contain is bitwise in one direction only.

#![cfg(all(
    feature = "storage",
    feature = "wire",
    feature = "descriptive",
    feature = "value"
))]

use core::fmt::Debug;
use core::marker::PhantomData;
use core::num::{NonZero, Saturating, Wrapping};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use musli::alloc::Global;
use musli::compat::Sequence;
use musli::mode::Binary;
use musli::options::{self, Options};
use musli::{Decode, Encode, Encoder};

/// Bitwise encoding only applies to numbers in their native representation.
const NATIVE: Options = options::new().fixed().native_byte_order().build();

/// Encodes a sequence one element at a time.
struct OneByOne<'a, T>(&'a [T]);

impl<M, T> Encode<M> for OneByOne<'_, T>
where
    T: Encode<M>,
{
    type Encode = Self;

    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        use musli::en::SequenceEncoder;

        encoder.encode_sequence_fn(self.0.len(), |seq| {
            for value in self.0 {
                seq.push(value)?;
            }

            Ok(())
        })
    }

    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

trait Type: Debug + Encode<Binary> + for<'de> Decode<'de, Binary, Global> {}

impl<T> Type for T where T: Debug + Encode<Binary> + for<'de> Decode<'de, Binary, Global> {}

/// Round trip a value through every format which copies bytes. Values are
/// compared by how they are formatted since atomics can't be compared.
#[track_caller]
fn round_trip<T>(value: T)
where
    T: Type,
{
    let expected = format!("{value:?}");

    macro_rules! check {
        ($($format:ident),*) => {
            $({
                let encoding = musli::$format::Encoding::new().with_options::<NATIVE>();
                let bytes = encoding.to_vec(&value).unwrap();

                match encoding.from_slice::<T>(&bytes) {
                    Ok(actual) => assert_eq!(format!("{actual:?}"), expected, "{}: {bytes:?}", stringify!($format)),
                    Err(error) => panic!("{}: {expected}: {error}: {bytes:?}", stringify!($format)),
                }
            })*
        };
    }

    check!(packed, storage, wire, descriptive);

    let encoding = musli::value::Encoding::new().with_options::<NATIVE>();
    let encoded = encoding.encode(&value).unwrap();
    let actual = encoding.decode::<T>(&encoded).unwrap();
    assert_eq!(format!("{actual:?}"), expected, "value");
}

/// Encoding a slice must have the same bytes as encoding its elements one at a
/// time, regardless of if the slice is copied.
#[track_caller]
fn same_bytes<T>(values: &[T])
where
    T: Type,
{
    macro_rules! check {
        ($($format:ident),*) => {
            $({
                let encoding = musli::$format::Encoding::new().with_options::<NATIVE>();

                assert_eq!(
                    encoding.to_vec(values).unwrap(),
                    encoding.to_vec(&OneByOne(values)).unwrap(),
                    "{}: {values:?}",
                    stringify!($format),
                );
            })*
        };
    }

    check!(packed, storage, wire, descriptive);
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct One<T> {
    a: T,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithBool<T> {
    a: T,
    b: bool,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithUnit<T> {
    a: T,
    b: (),
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithDefault<T> {
    a: T,
    #[musli(default)]
    b: u32,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithDefaultUnit<T> {
    a: T,
    #[musli(default)]
    b: (),
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithEncode<T> {
    a: T,
    #[musli(encode_with = custom::encode)]
    b: u32,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithDecode<T> {
    a: T,
    #[musli(decode_with = custom::decode)]
    b: u32,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithDecodeAndUnit<T> {
    a: T,
    #[musli(decode_with = custom::decode)]
    b: u32,
    c: (),
}

enum Alt {}

/// Arrays of these are only bitwise in the mode `Alt`.
#[derive(Debug, Encode, Decode)]
#[musli(Binary)]
#[musli(mode = Alt, packed)]
#[repr(C)]
struct Element {
    a: u32,
}

#[derive(Debug, Encode, Decode)]
#[musli(mode = Alt, packed)]
#[musli(Binary, packed)]
#[repr(C)]
struct WithAs<T> {
    a: T,
    #[musli(mode = Alt, as = Binary)]
    #[musli(Binary, as = Alt)]
    b: [Element; 2],
    #[musli(mode = Alt, as = Text)]
    c: (),
}

/// Decides on being bitwise by the mode of its container attribute.
#[derive(Debug, Encode, Decode)]
#[musli(mode = Alt, packed, as = Binary)]
#[musli(Binary, packed, as = Alt)]
#[repr(C)]
struct ContainerAs<T> {
    a: [Element; 2],
    #[musli(mode = Alt, as = Alt)]
    #[musli(Binary, as = Binary)]
    b: [Element; 2],
    #[musli(mode = Alt, as = Text)]
    #[musli(Binary, as = Text)]
    c: T,
    #[musli(default)]
    d: (),
}

/// A packed struct inside of a pack which is not bitwise itself.
#[derive(Debug, Encode, Decode)]
#[musli(packed)]
struct Nested<T> {
    a: WithUnit<T>,
    b: WithDefault<T>,
    c: Vec<T>,
}

#[derive(Debug, Encode, Decode)]
struct PackedFields<T> {
    #[musli(packed)]
    a: [T; 2],
    #[musli(packed)]
    b: (T, T),
}

mod custom {
    use musli::{Decoder, Encoder};

    pub(super) fn encode<E>(value: &u32, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder,
    {
        encoder.encode(value)
    }

    pub(super) fn decode<'de, D>(decoder: D) -> Result<u32, D::Error>
    where
        D: Decoder<'de>,
    {
        decoder.decode()
    }
}

fn containers<T>(new: impl Fn() -> T)
where
    T: Type,
{
    round_trip(new());
    round_trip(vec![new(), new(), new()]);
    round_trip([new(), new()]);
    round_trip(vec![(new(), 1u8), (new(), 2)]);
    round_trip(Box::new(new()));
    round_trip(vec![Wrapping(new()), Wrapping(new())]);
    same_bytes(&[new(), new()]);

    // Encoding `Some` of something empty is an error in the packed format.
    if size_of::<T>() != 0 {
        round_trip(Some(new()));
    }
}

fn structs<T>(new: impl Fn() -> T)
where
    T: Type,
{
    round_trip([One { a: new() }, One { a: new() }]);

    let value = || WithBool { a: new(), b: true };
    round_trip([value(), value()]);

    let value = || WithUnit { a: new(), b: () };
    round_trip([value(), value()]);
    same_bytes(&[value(), value()]);

    let value = || WithDefault { a: new(), b: 2 };
    round_trip([value(), value()]);
    same_bytes(&[[value(), value()]]);

    let value = || WithDefaultUnit { a: new(), b: () };
    round_trip([value(), value()]);

    let value = || WithEncode { a: new(), b: 2 };
    round_trip([value(), value()]);

    let value = || WithDecode { a: new(), b: 2 };
    round_trip([value(), value()]);

    let value = || WithDecodeAndUnit {
        a: new(),
        b: 2,
        c: (),
    };
    round_trip([value(), value()]);

    round_trip(PackedFields {
        a: [new(), new()],
        b: (new(), new()),
    });

    round_trip(Nested {
        a: WithUnit { a: new(), b: () },
        b: WithDefault { a: new(), b: 2 },
        c: vec![new(), new()],
    });
}

/// Test a type both on its own and in an array.
fn all<T>(new: impl Copy + Fn() -> T)
where
    T: Type,
{
    containers(|| [new(), new()]);
    structs(new);
    structs(|| [new(), new()]);
}

#[test]
fn both_directions() {
    all(|| 0x01020304u32);
}

#[test]
fn encode_only() {
    all(|| true);
    containers(|| ['a', 'b']);
    structs(|| ['a', 'b']);
    containers(|| [NonZero::<u64>::MIN, NonZero::<u64>::MAX]);
    structs(|| [NonZero::<u64>::MIN, NonZero::<u64>::MAX]);
}

#[test]
#[cfg(target_has_atomic = "32")]
fn decode_only() {
    use core::sync::atomic::AtomicU32;

    all(|| AtomicU32::new(2));
}

#[test]
fn zero_sized() {
    all(|| ());
    containers(|| PhantomData::<u8>);
    containers(|| Sequence(()));
    containers(|| [0u32; 0]);
    containers(|| [true; 0]);
}

// These decode what they contain on their own.
#[test]
fn wrappers() {
    round_trip(Rc::new([1u32, 2]));
    round_trip(vec![Arc::new([1u32, 2]), Arc::new([3, 4])]);
    round_trip(Wrapping([1u32, 2]));
    round_trip(Saturating([1u32, 2]));
    round_trip(Box::new(()));
}

#[test]
fn collections() {
    round_trip(VecDeque::from([[true, false], [true, true]]));
    round_trip(Box::<[[bool; 2]]>::from([[true, false], [true, true]]));
    round_trip(BTreeMap::from([(1u8, [true, false]), (2, [true, true])]));
    round_trip([true, false]..[true, true]);
    round_trip([true, false]..=[true, true]);
    round_trip(Ok::<[bool; 2], u8>([true, false]));
}

// What is copied depends on the mode of each field.
#[test]
fn field_modes() {
    let element = |a| Element { a };

    let value = || WithAs {
        a: [1u32, 2],
        b: [element(3), element(4)],
        c: (),
    };

    let container = || ContainerAs {
        a: [element(1), element(2)],
        b: [element(3), element(4)],
        c: [5u32, 6],
        d: (),
    };

    round_trip(value());
    round_trip(vec![value(), value()]);
    round_trip(container());
    round_trip(vec![container(), container()]);

    macro_rules! check {
        ($ty:ty, $value:expr, $($format:ident),*) => {
            $({
                let encoding = musli::$format::Encoding::new()
                    .with_options::<NATIVE>()
                    .with_mode::<Alt>();

                let values: Vec<$ty> = vec![$value, $value];
                let bytes = encoding.to_vec(&values).unwrap();
                let actual = encoding.from_slice::<Vec<$ty>>(&bytes).unwrap();
                assert_eq!(format!("{actual:?}"), format!("{values:?}"), "{}", stringify!($format));
            })*
        };
    }

    check!(
        WithAs<[u32; 2]>,
        value(),
        packed,
        storage,
        wire,
        descriptive
    );
    check!(
        ContainerAs<[u32; 2]>,
        container(),
        packed,
        storage,
        wire,
        descriptive
    );
}

#[track_caller]
fn bytes<T>(value: T, expected: &[&[u8]])
where
    T: Type,
{
    let bytes = musli::packed::to_vec(&value).unwrap();
    assert_eq!(bytes, expected.concat(), "{value:?}");
    let actual = musli::packed::from_slice::<T>(&bytes).unwrap();
    assert_eq!(format!("{actual:?}"), format!("{value:?}"));
}

// Values which are copied don't have the length of the arrays inside of them.
#[test]
fn copied_bytes() {
    let len = 2usize.to_ne_bytes();
    let [a, b, c] = [1u32, 2, 3].map(u32::to_ne_bytes);

    bytes([1u32, 2], &[&len, &a, &b]);
    bytes(vec![[1u32, 2], [3, 1]], &[&len, &a, &b, &c, &a]);
    bytes(One { a: [1u32, 2] }, &[&a, &b]);
    bytes(
        WithUnit {
            a: [1u32, 2],
            b: (),
        },
        &[&a, &b],
    );
    bytes(WithDefault { a: [1u32, 2], b: 3 }, &[&a, &b, &c]);
    bytes(
        WithDefaultUnit {
            a: [1u32, 2],
            b: (),
        },
        &[&a, &b],
    );
    bytes(WithDefaultUnit { a: true, b: () }, &[&[1]]);

    let value = || WithDefault { a: [1u32, 2], b: 3 };
    bytes(vec![[value()], [value()]], &[&len, &a, &b, &c, &a, &b, &c]);
}

// While it is present for ones which are not.
#[test]
fn element_wise_bytes() {
    let len = 2usize.to_ne_bytes();

    bytes([true, false], &[&len, &[1, 0]]);
    bytes(
        vec![[true, false], [true, true]],
        &[&len, &len, &[1, 0], &len, &[1, 1]],
    );
    bytes(One { a: [true, false] }, &[&len, &[1, 0]]);
}

// A field with a default value may be absent even if the fields ahead of it were
// copied.
#[test]
fn absent_default() {
    let bytes = musli::packed::to_vec(&One { a: [1u32, 2] }).unwrap();
    let actual = musli::packed::from_slice::<WithDefault<[u32; 2]>>(&bytes).unwrap();
    assert_eq!(actual.a, [1, 2]);
    assert_eq!(actual.b, 0);
}

#[test]
fn invalid_elements() {
    let len = 2usize.to_ne_bytes();

    let bytes = [&len[..], &len, &[1, 0], &len, &[1, 2]].concat();
    assert!(musli::packed::from_slice::<Vec<[bool; 2]>>(&bytes).is_err());

    let bytes = [&len[..], &[1, 2]].concat();
    assert!(musli::packed::from_slice::<One<[bool; 2]>>(&bytes).is_err());
}
