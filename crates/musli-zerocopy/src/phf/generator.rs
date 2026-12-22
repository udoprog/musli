use core::cmp::Reverse;
use core::hash::Hash;

use alloc::vec;
use alloc::vec::Vec;

use crate::buf::{Buf, Visit};
use crate::error::{Error, ErrorKind};
use crate::phf::Entry;
use crate::phf::hashing::{HashKey, Hashes, displace, hash, hash128};
use crate::{ByteOrder, Ref, Size, ZeroCopy};

use rand::rngs::SmallRng;
use rand::{RngExt as _, SeedableRng};

const DEFAULT_LAMBDA: usize = 5;
const FIXED_SEED: u64 = 1234567890;

/// The number of seeds to try before giving up.
const MAX_SEEDS: usize = 1024;

/// The keys used to tell duplicates apart from keys which merely collide.
const DUPLICATE_KEYS: [HashKey; 2] = [0x243f6a8885a308d3, 0x13198a2e03707344];

pub(crate) struct HashState {
    pub(crate) key: HashKey,
}

/// Calculate displacements length.
#[inline]
pub(crate) fn displacements_len(len: usize) -> usize {
    len.div_ceil(DEFAULT_LAMBDA)
}

pub(crate) fn generate_hash<K, T, F, E, O>(
    buf: &mut Buf,
    entries: &Ref<[T], E, O>,
    displacements: &Ref<[Entry<u32, u32>], E, O>,
    map: &Ref<[usize], E, O>,
    access: F,
) -> Result<HashState, Error>
where
    K: Visit,
    K::Target: Hash,
    F: Fn(&T) -> &K,
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    if has_duplicates(buf, entries, &access)? {
        return Err(Error::new(ErrorKind::DuplicatePhfKey));
    }

    for key in SmallRng::seed_from_u64(FIXED_SEED)
        .random_iter()
        .take(MAX_SEEDS)
    {
        if let Some(hash) = try_generate_hash(buf, entries, displacements, map, key, &access)? {
            return Ok(hash);
        }

        // Reset the state of displacements and maps since we're trying again.
        for d in buf.load_mut(*displacements)? {
            *d = Entry::new(0, 0);
        }

        for m in buf.load_mut(*map)? {
            *m = usize::MAX;
        }
    }

    Err(Error::new(ErrorKind::FailedPhf))
}

/// Test if any two entries have the same key.
///
/// Keys are not required to implement [`Eq`], so they are considered equal if
/// they have the same 128-bit hash under two different hash keys.
fn has_duplicates<K, T, F, E, O>(
    buf: &Buf,
    entries: &Ref<[T], E, O>,
    access: &F,
) -> Result<bool, Error>
where
    K: Visit,
    K::Target: Hash,
    F: Fn(&T) -> &K,
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    let [first, second] = DUPLICATE_KEYS;

    let mut hashes = Vec::with_capacity(entries.len());

    for entry in entries.iter() {
        hashes.push((hash128(buf, access(buf.load(entry)?), &first)?, entry));
    }

    hashes.sort_unstable_by_key(|&(hash, _)| hash);

    for (&(a_hash, a), &(b_hash, b)) in hashes.iter().zip(hashes.iter().skip(1)) {
        if a_hash != b_hash {
            continue;
        }

        let a = hash128(buf, access(buf.load(a)?), &second)?;
        let b = hash128(buf, access(buf.load(b)?), &second)?;

        if a == b {
            return Ok(true);
        }
    }

    Ok(false)
}

fn try_generate_hash<K, T, F, E, O>(
    buf: &mut Buf,
    entries: &Ref<[T], E, O>,
    displacements: &Ref<[Entry<u32, u32>], E, O>,
    map: &Ref<[usize], E, O>,
    key: HashKey,
    access: &F,
) -> Result<Option<HashState>, Error>
where
    K: Visit,
    K::Target: Hash,
    F: ?Sized + Fn(&T) -> &K,
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    let mut hashes = Vec::new();

    for entry in entries.iter() {
        let entry = buf.load(entry)?;
        let entry_key = access(entry);
        let h = hash(buf, entry_key, &key)?;
        hashes.push(h);
    }

    let mut buckets = (0..displacements.len())
        .map(|index| (index, Vec::<usize>::new()))
        .collect::<Vec<_>>();

    for (index, hash) in hashes.iter().enumerate() {
        let to = hash.g % buckets.len();
        buckets[to].1.push(index);
    }

    // NB: the index of a bucket has to be kept around, since a lookup finds the
    // displacement of a key through the index of the bucket it hashes into.
    //
    // Buckets are placed largest first, since the crowded buckets are the hard
    // ones to find displacements for and the table is emptiest to begin with.
    buckets.sort_by_key(|(_, keys)| Reverse(keys.len()));

    let table_len = hashes.len();
    // let mut map = vec![usize::MAX; table_len];

    // store whether an element from the bucket being placed is
    // located at a certain position, to allow for efficient overlap
    // checks. It works by storing the generation in each cell and
    // each new placement-attempt is a new generation, so you can tell
    // if this is legitimately full by checking that the generations
    // are equal. (A u64 is far too large to overflow in a reasonable
    // time for current hardware.)
    let mut try_map = vec![0u64; table_len];
    let mut generation = 0u64;

    // the actual values corresponding to the markers above, as
    // (index, key) pairs, for adding to the main map once we've
    // chosen the right displacements.
    let mut values_to_add = vec![];

    'outer: for (bucket_index, bucket) in buckets.iter() {
        let d_ref = displacements.at(*bucket_index);

        for d1 in 0..(table_len as u32) {
            'inner: for d2 in 0..(table_len as u32) {
                values_to_add.clear();
                generation += 1;

                for &key in bucket {
                    let Hashes { f1, f2, .. } = hashes[key];
                    let index = displace(f1, f2, d1, d2) as usize;
                    let index = index % table_len;

                    if *buf.load(map.at(index))? != usize::MAX || try_map[index] == generation {
                        continue 'inner;
                    }

                    try_map[index] = generation;
                    values_to_add.push((index, key));
                }

                // We've picked a good set of displacements
                *buf.load_mut(d_ref)? = Entry::new(d1, d2);

                for &(i, key) in &values_to_add {
                    let m = buf.load_mut(map.at(i))?;
                    *m = key;
                }

                continue 'outer;
            }
        }

        // Unable to find displacements for a bucket
        return Ok(None);
    }

    Ok(Some(HashState { key }))
}
