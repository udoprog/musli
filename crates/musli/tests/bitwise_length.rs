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

/// Has the same bytes in every mode, but is only bitwise in `Alt`.
#[derive(Debug, Encode, Decode)]
#[musli(Binary, transparent)]
#[musli(mode = Alt, packed)]
#[repr(C)]
struct AltBitwise {
    a: u32,
}

/// Has the same bytes in every mode, but is only bitwise in `Binary`.
#[derive(Debug, Encode, Decode)]
#[musli(Binary, packed)]
#[musli(mode = Alt, transparent)]
#[repr(C)]
struct BinaryBitwise {
    a: u32,
}

/// Can only be encoded bitwise in `Alt` and decoded bitwise in `Binary`.
#[derive(Debug, Encode, Decode)]
#[musli(Binary, packed)]
#[musli(mode = Alt, packed)]
#[repr(C)]
struct AltToBinary {
    #[musli(Binary, encode_with = custom::encode)]
    #[musli(mode = Alt, decode_with = custom::decode)]
    a: u32,
}

/// Can only be decoded one by one in `Binary`.
#[derive(Debug, Encode, Decode)]
#[musli(Binary, packed)]
#[musli(mode = Alt, packed)]
#[repr(C)]
struct BinaryDecodeWith {
    #[musli(Binary, decode_with = custom::decode)]
    a: u32,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct EncodeAs<T> {
    a: [u32; 2],
    #[musli(Binary, encode_only, as = Alt)]
    b: T,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct DecodeAs<T> {
    a: [u32; 2],
    #[musli(Binary, decode_only, as = Alt)]
    b: T,
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[repr(C)]
struct EncodeAsDefault<T> {
    a: [u32; 2],
    #[musli(Binary, encode_only, as = Alt)]
    b: T,
    #[musli(default)]
    c: u32,
}

/// The mode differs for every field but the one which overrides it.
#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[musli(Binary, encode_only, as = Alt)]
#[repr(C)]
struct ContainerEncodeAs {
    a: [AltBitwise; 2],
    #[musli(Binary, encode_only, as = Binary)]
    b: [BinaryBitwise; 2],
}

#[derive(Debug, Encode, Decode)]
#[musli(packed)]
#[musli(Binary, decode_only, as = Alt)]
#[repr(C)]
struct ContainerDecodeAs {
    a: [AltBitwise; 2],
    #[musli(Binary, decode_only, as = Binary)]
    b: [BinaryBitwise; 2],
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

    let packed_owned = || PackedFields {
        a: [owned, owned],
        b: (owned, owned),
    };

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

// A field can use another mode in one direction only.
#[test]
fn one_direction_modes() {
    fn check<T>(new: impl Copy + Fn() -> T)
    where
        T: Type + Encode<Alt> + for<'de> Decode<'de, Alt, Global>,
    {
        let a = [1u32, 2];

        containers(|| EncodeAs { a, b: new() });
        containers(|| DecodeAs { a, b: new() });
        containers(|| EncodeAsDefault { a, b: new(), c: 5 });
    }

    check(|| 3u32);
    check(|| [3u32, 4]);
    check(|| [true, false]);
    check(|| AltBitwise { a: 3 });
    check(|| [AltBitwise { a: 3 }, AltBitwise { a: 4 }]);
    check(|| BinaryBitwise { a: 3 });
    check(|| [BinaryBitwise { a: 3 }, BinaryBitwise { a: 4 }]);
    check(|| AltToBinary { a: 3 });
    check(|| [AltToBinary { a: 3 }, AltToBinary { a: 4 }]);

    containers(|| ContainerEncodeAs {
        a: [AltBitwise { a: 1 }, AltBitwise { a: 2 }],
        b: [BinaryBitwise { a: 3 }, BinaryBitwise { a: 4 }],
    });

    containers(|| ContainerDecodeAs {
        a: [AltBitwise { a: 1 }, AltBitwise { a: 2 }],
        b: [BinaryBitwise { a: 3 }, BinaryBitwise { a: 4 }],
    });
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

// A struct is only copied if every mode of its fields allows it.
#[test]
fn one_direction_bytes() {
    let len = 2usize.to_ne_bytes();
    let empty = 0usize.to_ne_bytes();
    let [n1, n2, n3, n4] = [1u32, 2, 3, 4].map(u32::to_ne_bytes);

    let copied: &[&[u8]] = &[&n1, &n2, &n3, &n4];
    let one_by_one: &[&[u8]] = &[&len, &n1, &n2, &len, &n3, &n4];

    let a = [1u32, 2];

    bytes(EncodeAs { a, b: [3u32, 4] }, copied);
    bytes(DecodeAs { a, b: [3u32, 4] }, copied);

    let b = || [AltBitwise { a: 3 }, AltBitwise { a: 4 }];
    bytes(EncodeAs { a, b: b() }, one_by_one);
    bytes(DecodeAs { a, b: b() }, one_by_one);

    let b = || [BinaryBitwise { a: 3 }, BinaryBitwise { a: 4 }];
    bytes(EncodeAs { a, b: b() }, one_by_one);
    bytes(DecodeAs { a, b: b() }, one_by_one);

    // This is not copied even though the directions in use are bitwise.
    let b = || [AltToBinary { a: 3 }, AltToBinary { a: 4 }];
    bytes(EncodeAs { a, b: b() }, one_by_one);
    bytes(DecodeAs { a, b: b() }, one_by_one);

    // Empty arrays don't prevent the struct from being copied.
    let b: [BinaryDecodeWith; 0] = [];
    bytes(DecodeAs { a, b }, &[&n1, &n2]);
    let b: [bool; 0] = [];
    bytes(EncodeAs { a, b }, &[&n1, &n2]);
    let b: [Vec<u32>; 0] = [];
    bytes(EncodeAs { a, b }, &[&len, &n1, &n2, &empty]);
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
    /// Only `packed`, since the other formats use the same bytes for the struct.
    fn check<T>(value: T)
    where
        T: Type,
    {
        let bytes = musli::packed::to_vec(&value).unwrap();
        let actual = musli::packed::from_slice::<T>(&bytes).unwrap();
        assert_eq!(format!("{actual:?}"), format!("{value:?}"));
    }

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

    check(vec![One {
        a: [value::<_, ()>(1u32, 1), value(2, 2)],
    }]);
    check(vec![value::<_, ()>([1u32, 2], 1), value([3, 4], 2)]);
    check(vec![value::<_, PhantomData<u8>>(1u32, 1), value(2, 2)]);
    check(vec![value::<_, [u32; 0]>(1u32, 1), value(2, 2)]);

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
