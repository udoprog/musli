//! Types which only have their length encoded when they are not bitwise, such as
//! arrays, have to be encoded and decoded in the same way even if what they
//! contain is bitwise in one direction only.
//!
//! Every combination of a type, what contains it and a format is compiled
//! separately. So the types are chosen one by one for the code which they reach,
//! and most of them only use the `packed` format.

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

/// Round trip a value through the `packed` format. Values are compared by how
/// they are formatted since atomics can't be compared.
#[track_caller]
fn round_trip<T>(value: T)
where
    T: Type,
{
    let expected = format!("{value:?}");
    let bytes = musli::packed::to_vec(&value).unwrap();

    match musli::packed::from_slice::<T>(&bytes) {
        Ok(actual) => assert_eq!(format!("{actual:?}"), expected, "{bytes:?}"),
        Err(error) => panic!("{expected}: {error}: {bytes:?}"),
    }
}

/// The same as `round_trip` for the other formats which copy bytes.
#[track_caller]
fn round_trip_in_other_formats<T>(value: T)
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

    check!(storage, wire, descriptive);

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
    assert_eq!(
        musli::packed::to_vec(values).unwrap(),
        musli::packed::to_vec(&OneByOne(values)).unwrap(),
        "{values:?}",
    );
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
struct WithChar<T> {
    a: T,
    b: char,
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

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithDecodeAndDefault<T, U: Default> {
    a: T,
    #[musli(decode_with = custom::decode)]
    b: u32,
    #[musli(default)]
    c: U,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct WithDecodeArrayAndDefault {
    a: u32,
    #[musli(decode_with = custom::decode_array)]
    b: [u32; 2],
    #[musli(default)]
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

#[derive(Encode)]
struct PackedFieldsRef<'a, T> {
    #[musli(packed)]
    a: [&'a T; 2],
    #[musli(packed)]
    b: (&'a T, &'a T),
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

    pub(super) fn decode_array<'de, D>(decoder: D) -> Result<[u32; 2], D::Error>
    where
        D: Decoder<'de>,
    {
        decoder.decode()
    }
}

// Arrays of numbers are copied, unless something next to them can't be.
#[test]
fn both_directions() {
    let array = [1u32, 2];

    round_trip(vec![array, array]);
    round_trip(vec![(array, 1u8), (array, 2)]);
    round_trip(Some(array));
    round_trip(Box::new(array));
    same_bytes(&[array, array]);

    let value = || One { a: array };
    round_trip([value(), value()]);

    let value = || WithChar { a: array, b: 'b' };
    round_trip([value(), value()]);

    let value = || WithUnit { a: array, b: () };
    round_trip([value(), value()]);
    same_bytes(&[value(), value()]);

    let value = || WithDefault { a: array, b: 2 };
    round_trip([value(), value()]);
    same_bytes(&[[value(), value()]]);

    let value = || WithDefaultUnit { a: array, b: () };
    round_trip([value(), value()]);

    let value = || WithEncode { a: array, b: 2 };
    round_trip([value(), value()]);

    let value = || WithDecode { a: array, b: 2 };
    round_trip([value(), value()]);

    let value = || WithDecodeAndUnit {
        a: 1u32,
        b: 2,
        c: (),
    };
    round_trip([value(), value()]);
}

#[test]
fn encode_only() {
    let array = [true, false];

    round_trip(array);
    round_trip(vec![array, array]);
    round_trip(vec![(array, 1u8), (array, 2)]);
    round_trip(Box::new(array));
    same_bytes(&[array, array]);

    let value = || One { a: array };
    round_trip([value(), value()]);

    // This is copied when encoded, but an array of it is not.
    let value = || One { a: true };
    round_trip([value(), value()]);
    round_trip(vec![[value(), value()]]);

    let value = || WithUnit { a: array, b: () };
    round_trip([value(), value()]);

    let value = || WithUnit { a: true, b: () };
    round_trip([value(), value()]);

    let value = || WithDefault { a: array, b: 2 };
    round_trip([value(), value()]);

    let value = || WithDefaultUnit { a: true, b: () };
    round_trip([value(), value()]);

    let value = || WithDecode { a: array, b: 2 };
    round_trip([value(), value()]);

    // These have their own implementations.
    let number = NonZero::<u64>::MAX;
    round_trip(vec![(['a', 'b'], [number, number])]);
    let a = || WithDefaultUnit { a: 'a', b: () };
    let b = || WithDefaultUnit { a: number, b: () };
    round_trip(([a(), a()], [b(), b()]));
}

#[test]
#[cfg(target_has_atomic = "32")]
fn decode_only() {
    use core::sync::atomic::AtomicU32;

    let atomic = || AtomicU32::new(2);
    let array = || [atomic(), atomic()];

    round_trip(vec![array(), array()]);
    round_trip(vec![(array(), 1u8), (array(), 2)]);
    round_trip(Box::new(array()));
    same_bytes(&[array(), array()]);

    let value = || One { a: array() };
    round_trip([value(), value()]);

    let a = [Wrapping(atomic()), Wrapping(atomic())];
    let b = [Saturating(atomic()), Saturating(atomic())];
    round_trip(vec![(a, b)]);

    let value = || WithChar { a: array(), b: 'b' };
    round_trip([value(), value()]);

    let value = || WithUnit { a: atomic(), b: () };
    round_trip([value(), value()]);

    let value = || WithDefault { a: array(), b: 2 };
    round_trip([value(), value()]);

    let value = || WithDefaultUnit { a: atomic(), b: () };
    round_trip([value(), value()]);

    let value = || WithEncode { a: array(), b: 2 };
    round_trip([value(), value()]);
}

#[test]
fn zero_sized() {
    round_trip(vec![[(), ()], [(), ()]]);
    round_trip(vec![((), 1u8), ((), 2)]);
    round_trip(vec![(PhantomData::<u8>, 1u8)]);
    round_trip(vec![(Sequence(()), 1u8)]);
    round_trip(vec![([true; 0], 1u8)]);
    round_trip(Box::new(()));
    round_trip([One { a: () }, One { a: () }]);
    same_bytes(&[(), ()]);

    // They only have a length if they are not copied.
    let a = || WithChar {
        a: Sequence(()),
        b: 'b',
    };
    let b = || WithEncode {
        a: Sequence(()),
        b: 2,
    };
    let c = || WithEncode {
        a: PhantomData::<u8>,
        b: 2,
    };
    round_trip(([a(), a()], [b(), b()], [c(), c()]));

    // An empty array does not depend on what it would contain.
    let value = || WithUnit {
        a: [true; 0],
        b: (),
    };
    round_trip([value(), value()]);
}

fn packed_fields<T>(new: impl Fn() -> T) -> PackedFields<T> {
    PackedFields {
        a: [new(), new()],
        b: (new(), new()),
    }
}

fn nested<T>(new: impl Fn() -> T) -> Nested<T> {
    Nested {
        a: WithUnit { a: new(), b: () },
        b: WithDefault { a: new(), b: 2 },
        c: vec![new(), new()],
    }
}

// Packs are encoded like the `packed` format in every format, but each has its
// own way of getting to them. The ones in a `Value` also have their own decoder.
#[test]
fn packs() {
    round_trip(nested(|| [1u32, 2]));
    round_trip(nested(|| [true, false]));
    round_trip_in_other_formats(nested(|| [1u32, 2]));
    round_trip_in_other_formats(nested(|| [true, false]));
    round_trip_in_other_formats(packed_fields(|| [1u32, 2]));
    round_trip_in_other_formats(packed_fields(|| [true, false]));
}

// What is not packed is only copied by `storage`.
#[test]
fn other_formats() {
    round_trip_in_other_formats(vec![[1u32, 2], [3, 4]]);
    round_trip_in_other_formats(vec![[true, false], [true, true]]);

    let value = || WithDefault { a: [1u32, 2], b: 2 };
    round_trip_in_other_formats([value(), value()]);
}

/// Something which is encoded through a reference must have the same bytes as if
/// it was not, and decode into the same value.
#[track_caller]
fn same_as_owned<T>(owned: T, reference: impl Encode<Binary>)
where
    T: Type,
{
    let expected = format!("{owned:?}");
    let bytes = musli::packed::to_vec(&reference).unwrap();
    assert_eq!(bytes, musli::packed::to_vec(&owned).unwrap(), "{expected}");

    let actual = musli::packed::from_slice::<T>(&bytes).unwrap();
    assert_eq!(format!("{actual:?}"), expected);

    // This does not check that all of the input is used.
    let actual = musli::packed::decode::<_, T>(&mut &bytes[..]).unwrap();
    assert_eq!(format!("{actual:?}"), expected);
}

/// The same as `same_as_owned` for the other formats which copy bytes.
#[track_caller]
fn same_as_owned_in_other_formats<T>(owned: T, reference: impl Encode<Binary>)
where
    T: Type,
{
    let expected = format!("{owned:?}");

    macro_rules! check {
        ($($format:ident),*) => {
            $({
                let encoding = musli::$format::Encoding::new().with_options::<NATIVE>();
                let bytes = encoding.to_vec(&reference).unwrap();
                assert_eq!(bytes, encoding.to_vec(&owned).unwrap(), "{}: {expected}", stringify!($format));
                let actual = encoding.from_slice::<T>(&bytes).unwrap();
                assert_eq!(format!("{actual:?}"), expected, "{}", stringify!($format));
            })*
        };
    }

    check!(storage, wire, descriptive);

    let encoding = musli::value::Encoding::new().with_options::<NATIVE>();
    let encoded = encoding.encode(&reference).unwrap();
    let actual = encoding.decode::<T>(&encoded).unwrap();
    assert_eq!(format!("{actual:?}"), expected, "value");
}

// These are chosen one by one, since every combination of a type and what
// contains it is compiled separately.
#[test]
fn references() {
    let owned = [1u32, 2];
    let a = &owned;

    // Everything which can contain a reference.
    same_as_owned(owned, a);
    same_as_owned(vec![owned, owned], vec![a, a]);
    same_as_owned(vec![owned, owned], [&a, &a].as_slice());
    same_as_owned((owned, 7u8), (a, 7u8));
    same_as_owned((owned, 7u8), (&mut [1u32, 2], 7u8));
    same_as_owned((owned, 7u8), (&&mut [1u32, 2], 7u8));
    same_as_owned(vec![Some(owned), None], vec![Some(a), None]);
    same_as_owned(BTreeMap::from([(1u8, owned)]), BTreeMap::from([(1u8, a)]));

    let packed_owned = || packed_fields(|| owned);

    let packed = PackedFieldsRef {
        a: [a, a],
        b: (a, a),
    };

    same_as_owned(packed_owned(), &packed);

    // The length of something empty is also left out.
    same_as_owned(vec![(), ()], vec![&(), &()]);
    same_as_owned((PhantomData::<u8>, 7u8), (&PhantomData::<u8>, 7u8));
    same_as_owned(([0u32; 0], 7u8), (&[0u32; 0], 7u8));

    // The length is kept if what is referred to is not copied.
    let value = [true, false];
    same_as_owned((value, 7u8), (&value, 7u8));
    same_as_owned((Box::new(owned), 7u8), (&Box::new(owned), 7u8));
    let slice: &[[u32; 2]] = &[owned, owned];
    same_as_owned(vec![slice.to_vec()], [slice]);

    // A struct is copied as a whole.
    let value = || WithUnit { a: owned, b: () };
    same_as_owned((value(), 7u8), (&value(), 7u8));

    same_as_owned_in_other_formats((owned, 7u8), (a, 7u8));
    same_as_owned_in_other_formats(vec![(), ()], vec![&(), &()]);
    same_as_owned_in_other_formats(packed_owned(), &packed);
}

// Only what is referred to can be copied, and never the reference.
const _: () = assert!(!musli::is_bitwise_encode::<&u32>());
const _: () = assert!(!musli::is_bitwise_encode::<&mut u32>());
const _: () = assert!(!musli::is_bitwise_encode::<[&u32; 2]>());

#[test]
fn reference_bytes() {
    let pair = 2usize.to_ne_bytes();
    let len = 3usize.to_ne_bytes();
    let [a, b, c] = [1u32, 2, 3].map(u32::to_ne_bytes);
    let array = &[1u32, 2, 3];

    // This is the length of the tuple.
    let bytes = musli::packed::to_vec(&(array, 7u8)).unwrap();
    assert_eq!(bytes, [&pair[..], &a, &b, &c, &[7]].concat());

    let bytes = musli::packed::to_vec(&vec![array, array]).unwrap();
    assert_eq!(bytes, [&pair[..], &a, &b, &c, &a, &b, &c].concat());

    // The length of an array is only left out if it is inside of something.
    let bytes = musli::packed::to_vec(&array).unwrap();
    assert_eq!(bytes, [&len[..], &a, &b, &c].concat());

    // Smart pointers keep it, since it is read by their `Decode`.
    let expected = [&pair[..], &len, &a, &b, &c, &[7]].concat();
    let boxed = Box::new([1u32, 2, 3]);
    let bytes = musli::packed::to_vec(&(&boxed, 7u8)).unwrap();
    assert_eq!(bytes, expected);
    let bytes = musli::packed::to_vec(&(Box::new(array), 7u8)).unwrap();
    assert_eq!(bytes, expected);
    let actual = musli::packed::from_slice::<(Box<[u32; 3]>, u8)>(&bytes).unwrap();
    assert_eq!(actual, (boxed, 7));
}

// These decode what they contain on their own.
#[test]
fn wrappers() {
    round_trip(Rc::new([1u32, 2]));
    round_trip(vec![Arc::new([1u32, 2]), Arc::new([3, 4])]);
    round_trip(Wrapping([1u32, 2]));
    round_trip(Saturating([1u32, 2]));
}

// `Wrapping` and `Saturating` are bitwise if what they contain is.
#[test]
fn transparent_wrappers() {
    let encode_only = [Wrapping(true), Wrapping(false)];
    round_trip(vec![(encode_only, encode_only.map(|v| Saturating(v.0)))]);

    let value = || WithDefault { a: 1u32, b: 2 };
    let a = [Wrapping(value()), Wrapping(value())];
    let b = [Saturating(value()), Saturating(value())];
    round_trip(vec![(a, b)]);

    // The length of an array is not part of a struct which is copied.
    let array = [1u32, 2];

    let a = || WithChar {
        a: Wrapping(array),
        b: 'b',
    };
    let b = || WithChar {
        a: Saturating(array),
        b: 'b',
    };
    round_trip(([a(), a()], [b(), b()]));

    let a = || WithEncode {
        a: Wrapping(array),
        b: 2,
    };
    let b = || WithEncode {
        a: Saturating(array),
        b: 2,
    };
    round_trip(([a(), a()], [b(), b()]));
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

    round_trip(vec![value(), value()]);
    round_trip(vec![container(), container()]);

    let encoding = musli::packed::Encoding::new().with_mode::<Alt>();

    let values = vec![value(), value()];
    let bytes = encoding.to_vec(&values).unwrap();
    let actual = encoding
        .from_slice::<Vec<WithAs<[u32; 2]>>>(&bytes)
        .unwrap();
    assert_eq!(format!("{actual:?}"), format!("{values:?}"));

    let values = vec![container(), container()];
    let bytes = encoding.to_vec(&values).unwrap();
    let actual = encoding
        .from_slice::<Vec<ContainerAs<[u32; 2]>>>(&bytes)
        .unwrap();
    assert_eq!(format!("{actual:?}"), format!("{values:?}"));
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

// Decoding can't determine that the struct was copied if a field uses a custom
// path, so an empty field with a default value has to be encoded.
#[test]
fn custom_decode_and_default() {
    fn value<T, U>(a: T, b: u32) -> WithDecodeAndDefault<T, U>
    where
        U: Default,
    {
        WithDecodeAndDefault {
            a,
            b,
            c: U::default(),
        }
    }

    round_trip(vec![value::<_, ()>(1u32, 1), value(2, 2)]);
    // This used to be decoded into the wrong value.
    round_trip((vec![value::<_, ()>(0u32, 0), value(0, 0)], vec![0u64, 0]));

    round_trip(vec![One {
        a: [value::<_, ()>(1u32, 1), value(2, 2)],
    }]);
    round_trip(vec![value::<_, ()>([1u32, 2], 1), value([3, 4], 2)]);
    round_trip(vec![value::<_, PhantomData<u8>>(1u32, 1), value(2, 2)]);
    round_trip(vec![value::<_, [u32; 0]>(1u32, 1), value(2, 2)]);

    let [a, b, c] = [1u32, 2, 3].map(u32::to_ne_bytes);
    let empty = 0usize.to_ne_bytes();

    let value = WithDecodeAndDefault {
        a: 1u32,
        b: 2,
        c: (),
    };
    bytes(value, &[&a, &b, &empty]);

    // The empty field may be absent at the end of the input.
    let bytes_without = [a, b].concat();
    let actual =
        musli::packed::from_slice::<WithDecodeAndDefault<u32, ()>>(&bytes_without).unwrap();
    assert_eq!((actual.a, actual.b), (1, 2));

    // What the custom path decodes would have its length encoded if this was not
    // copied.
    let value = WithDecodeArrayAndDefault {
        a: 1,
        b: [2, 3],
        c: (),
    };
    bytes(value, &[&a, &b, &c]);
}

#[test]
fn invalid_elements() {
    let len = 2usize.to_ne_bytes();

    let bytes = [&len[..], &len, &[1, 0], &len, &[1, 2]].concat();
    assert!(musli::packed::from_slice::<Vec<[bool; 2]>>(&bytes).is_err());

    let bytes = [&len[..], &[1, 2]].concat();
    assert!(musli::packed::from_slice::<One<[bool; 2]>>(&bytes).is_err());
}
