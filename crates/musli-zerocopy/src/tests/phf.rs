use alloc::string::ToString;
use alloc::vec::Vec;

use crate::phf::{Entry, MapRef, SetRef};
use crate::{Endian, Error, OwnedBuf, phf};

/// Every key stored in a perfect hash map must be found again.
///
/// The entries are permuted into the order dictated by the generated hash, and
/// getting the direction of that permutation wrong only shows up once the
/// permutation contains a cycle longer than a transposition.
#[test]
fn map_lookup_after_permutation() {
    // Keys which produce a three element cycle.
    let entries = [(1u32, 10u32), (41, 20), (37, 30)];

    let mut buf = OwnedBuf::new();
    let map = phf::store_map(&mut buf, entries).unwrap();
    let map = buf.bind(map).unwrap();

    for (key, value) in entries {
        assert_eq!(map.get(&key).unwrap(), Some(&value), "key {key}");
    }
}

/// Deterministic xorshift so that failures are reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

/// Exhaustively check that every key in a generated map can be looked up again.
#[test]
fn map_lookup_is_exhaustive() {
    let mut rng = Rng(0x1234_5678);

    // NB: Miri is too slow for more than a few sizes.
    let rounds = if cfg!(miri) { 8u64 } else { 500 };

    for round in 0..rounds {
        let count = (round % 32) as usize;
        let mut keys = Vec::new();

        for _ in 0..count {
            let key = (rng.next() % 200) as u32;

            if !keys.contains(&key) {
                keys.push(key);
            }
        }

        let entries = keys
            .iter()
            .map(|&k| (k, k.wrapping_mul(7)))
            .collect::<Vec<_>>();

        let mut buf = OwnedBuf::new();
        let map = phf::store_map(&mut buf, entries).unwrap();
        let map = buf.bind(map).unwrap();

        for &key in &keys {
            assert_eq!(
                map.get(&key).unwrap(),
                Some(&key.wrapping_mul(7)),
                "round {round}, key {key}"
            );
        }
    }
}

/// The same, with unsized string keys and larger maps.
#[test]
fn map_lookup_with_string_keys() {
    use alloc::string::String;

    let mut rng = Rng(0xFEED_FACE);

    // NB: Miri is too slow for the larger maps.
    let rounds = if cfg!(miri) { 3u64 } else { 40 };

    for round in 0..rounds {
        let count = (round * 5 + 1) as usize;
        let mut keys = Vec::new();

        for _ in 0..count {
            let len = (rng.next() % 10) as usize + 1;

            let key = (0..len)
                .map(|_| (b'a' + (rng.next() % 26) as u8) as char)
                .collect::<String>();

            if !keys.contains(&key) {
                keys.push(key);
            }
        }

        let mut buf = OwnedBuf::new();
        let mut entries = Vec::new();

        for (n, key) in keys.iter().enumerate() {
            entries.push((buf.store_unsized(key.as_str()).unwrap(), n as u32));
        }

        let map = phf::store_map(&mut buf, entries).unwrap();
        let map = buf.bind(map).unwrap();

        for (n, key) in keys.iter().enumerate() {
            assert_eq!(
                map.get(key.as_str()).unwrap(),
                Some(&(n as u32)),
                "round {round}, key {key}"
            );
        }

        // Keys which were never stored must not be found.
        for key in &keys {
            let absent = key.to_uppercase();
            assert_eq!(map.get(absent.as_str()).unwrap(), None, "absent {absent}");
        }
    }
}

/// The same applies to sets.
#[test]
fn set_lookup_is_exhaustive() {
    let keys = [1u32, 41, 37];

    let mut buf = OwnedBuf::new();
    let set = phf::store_set(&mut buf, keys).unwrap();
    let set = buf.bind(set).unwrap();

    for key in keys {
        assert!(set.contains(&key).unwrap(), "key {key}");
    }
}

#[track_caller]
fn assert_duplicate<T>(result: Result<T, Error>) {
    let Err(error) = result else {
        panic!("expected duplicate keys to be rejected");
    };

    assert_eq!(
        error.to_string(),
        "Cannot construct a perfect hash with duplicate keys"
    );
}

/// Equal keys end up in the same slot whichever hash function is used, so
/// looking for a perfect one would never end.
#[test]
fn map_with_duplicate_keys() {
    let mut buf = OwnedBuf::new();

    assert_duplicate(phf::store_map(&mut buf, [(1u32, 1u32), (1, 2)]));

    // The strings are equal, but are stored in different places.
    let a = buf.store_unsized("first").unwrap();
    let b = buf.store_unsized("second").unwrap();
    let c = buf.store_unsized("first").unwrap();

    assert_duplicate(phf::store_map(&mut buf, [(a, 1u32), (b, 2), (c, 3)]));
}

#[test]
fn set_with_duplicate_values() {
    let mut buf = OwnedBuf::new();

    assert_duplicate(phf::store_set(&mut buf, [1u32, 1]));

    let a = buf.store_unsized("first").unwrap();
    let b = buf.store_unsized("second").unwrap();
    let c = buf.store_unsized("first").unwrap();

    assert_duplicate(phf::store_set(&mut buf, [a, b, c]));
}

/// A single duplicate among many entries is found without trying to place them.
#[test]
fn many_entries_with_one_duplicate() {
    let len = if cfg!(miri) { 100u32 } else { 10_000 };

    let mut buf = OwnedBuf::new();
    let values = (0..len).chain([len / 2]).collect::<Vec<_>>();

    assert_duplicate(phf::store_set(&mut buf, values));
}

// Corrupt references with displacements but no entries.

fn corrupt_map(buf: &mut OwnedBuf) -> MapRef<u32, u32> {
    let displacements = buf
        .store_slice(&[Entry::new(Endian::new(0u32), Endian::new(0u32))])
        .unwrap();
    let entries = buf.store_slice::<Entry<u32, u32>>(&[]).unwrap();
    MapRef::new(0, entries, displacements)
}

fn corrupt_set(buf: &mut OwnedBuf) -> SetRef<u32> {
    let displacements = buf
        .store_slice(&[Entry::new(Endian::new(0u32), Endian::new(0u32))])
        .unwrap();
    let entries = buf.store_slice::<u32>(&[]).unwrap();
    SetRef::new(0, entries, displacements)
}

#[test]
fn map_ref_without_entries() {
    let mut buf = OwnedBuf::new();
    let map = corrupt_map(&mut buf);
    assert!(map.get(&buf, &1u32).is_err());
}

#[test]
fn bound_map_without_entries() {
    let mut buf = OwnedBuf::new();
    let map = corrupt_map(&mut buf);
    let map = buf.bind(map).unwrap();
    assert!(map.get(&1u32).is_err());
}

#[test]
fn set_ref_without_entries() {
    let mut buf = OwnedBuf::new();
    let set = corrupt_set(&mut buf);
    assert!(set.contains(&buf, &1u32).is_err());
}

#[test]
fn bound_set_without_entries() {
    let mut buf = OwnedBuf::new();
    let set = corrupt_set(&mut buf);
    let set = buf.bind(set).unwrap();
    assert!(set.contains(&1u32).is_err());
}
