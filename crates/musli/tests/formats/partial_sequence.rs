//! Sequences and maps which are only decoded in part.

#![cfg(feature = "test")]

use core::fmt;

use musli::de::{EntriesDecoder, EntryDecoder, MapDecoder, SequenceDecoder, Visitor};
use musli::{Allocator, Context, Decode, Decoder};

/// Decodes the first element of a sequence.
#[derive(Debug, PartialEq)]
struct First(u32);

impl<'de, M, A> Decode<'de, M, A> for First
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        decoder.decode_sequence(|seq| Ok(First(seq.next()?)))
    }
}

/// Decodes the first element of a sequence, or the first key of a map, without
/// knowing which it is.
#[derive(Debug, PartialEq)]
struct FirstAny(u32);

impl<'de, M, A> Decode<'de, M, A> for FirstAny
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        struct FirstVisitor;

        #[musli::trait_defaults]
        impl<'de, C> Visitor<'de, C> for FirstVisitor
        where
            C: Context,
        {
            type Ok = FirstAny;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a sequence or a map")
            }

            fn visit_sequence<D>(self, seq: &mut D) -> Result<Self::Ok, Self::Error>
            where
                D: ?Sized
                    + SequenceDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
            {
                Ok(FirstAny(seq.next()?))
            }

            fn visit_map<D>(self, map: &mut D) -> Result<Self::Ok, Self::Error>
            where
                D: ?Sized
                    + MapDecoder<'de, Cx = C, Error = Self::Error, Allocator = Self::Allocator>,
            {
                let cx = map.cx();

                match map.entry::<u32, u32>()? {
                    Some((key, _)) => Ok(FirstAny(key)),
                    None => Err(cx.message("Expected an entry")),
                }
            }
        }

        decoder.decode_any(FirstVisitor)
    }
}

#[test]
fn remaining_elements_are_skipped() {
    for len in 1..=40u32 {
        let values = (10..10 + len).collect::<Vec<_>>();
        let input = (&values, 99u32);

        let bytes = musli::descriptive::to_vec(&input).unwrap();
        let actual: (First, u32) = musli::descriptive::from_slice(&bytes).unwrap();
        assert_eq!(actual, (First(10), 99), "descriptive: {len}");
        let actual: (FirstAny, u32) = musli::descriptive::from_slice(&bytes).unwrap();
        assert_eq!(actual, (FirstAny(10), 99), "descriptive: {len}");

        let bytes = musli::wire::to_vec(&input).unwrap();
        let actual: (First, u32) = musli::wire::from_slice(&bytes).unwrap();
        assert_eq!(actual, (First(10), 99), "wire: {len}");

        let string = musli::json::to_string(&input).unwrap();
        let actual: (First, u32) = musli::json::from_str(&string).unwrap();
        assert_eq!(actual, (First(10), 99), "json: {len}");
        let actual: (FirstAny, u32) = musli::json::from_str(&string).unwrap();
        assert_eq!(actual, (FirstAny(10), 99), "json: {len}");
    }
}

#[test]
fn remaining_entries_are_skipped() {
    let values = (10..20u32)
        .map(|n| (n, n))
        .collect::<std::collections::BTreeMap<_, _>>();
    let bytes = musli::descriptive::to_vec(&(values, 99u32)).unwrap();
    let actual: (FirstAny, u32) = musli::descriptive::from_slice(&bytes).unwrap();
    assert_eq!(actual, (FirstAny(10), 99));
}

/// Decodes the first entry of a map by itself, and then the remaining ones.
#[derive(Debug, PartialEq)]
struct Remaining(Vec<(u32, u32)>);

impl<'de, M, A> Decode<'de, M, A> for Remaining
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        decoder.decode_map(|map| {
            let mut out = Vec::new();

            if let Some(mut entry) = map.decode_entry()? {
                let key = entry.decode_key()?.decode_u32()?;
                out.push((key, entry.decode_value()?.decode_u32()?));
            }

            let mut entries = map.decode_remaining_entries()?;

            loop {
                let key = match entries.decode_entry_key()? {
                    Some(key) => key.decode_u32()?,
                    None => break,
                };

                out.push((key, entries.decode_entry_value()?.decode_u32()?));
            }

            entries.end_entries()?;
            Ok(Remaining(out))
        })
    }
}

#[test]
fn remaining_entries_are_decoded() {
    for len in 0..5u32 {
        let values = (0..len)
            .map(|n| (n, n + 1))
            .collect::<std::collections::BTreeMap<_, _>>();
        let expected = (Remaining(values.clone().into_iter().collect()), 99u32);
        let input = (values, 99u32);

        macro_rules! test {
            ($($module:ident, $encode:ident, $decode:ident;)*) => {
                $(
                    let out = musli::$module::$encode(&input).unwrap();
                    let actual: (Remaining, u32) = musli::$module::$decode(&out).unwrap();
                    assert_eq!(actual, expected, "{}: {len}", stringify!($module));
                )*
            };
        }

        test! {
            packed, to_vec, from_slice;
            storage, to_vec, from_slice;
            wire, to_vec, from_slice;
            descriptive, to_vec, from_slice;
            json, to_string, from_str;
            value, encode, decode;
        }
    }
}
