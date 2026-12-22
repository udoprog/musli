#![allow(clippy::type_complexity)]

use core::hash::Hash;
use core::mem;

use alloc::vec;

use crate::buf::{StoreBuf, Visit};
use crate::error::Error;
use crate::phf::hashing::{HashKey, out_of_bounds};
use crate::phf::{Displacement, Entry, MapRef, SetRef};
use crate::{Endian, Ref, ZeroCopy};

/// Store a map based on a perfect hash function into a buffer.
///
/// This will utilize a perfect hash function derived from the [`phf` crate] to
/// construct a persistent hash map.
///
/// This returns a [`MapRef`] which can be bound into a [`Map`] through the
/// [`bind()`] method for convenience.
///
/// [`phf` crate]: https://crates.io/crates/phf
/// [`Map`]: crate::phf::Map
/// [`bind()`]: crate::buf::Buf::bind
///
/// # Errors
///
/// Errors if two keys are equal, since a perfect hash function cannot be
/// constructed for them. Keys are compared through their [`Hash`]
/// implementation, so different keys which feed the same data to the hasher are
/// also considered equal.
///
/// This also errors if no perfect hash function has been found after a large
/// number of attempts.
///
/// ```
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::phf;
///
/// let mut buf = OwnedBuf::new();
///
/// assert!(phf::store_map(&mut buf, [(1u32, 1u32), (1, 2)]).is_err());
/// ```
///
/// # Examples
///
/// ```
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::phf;
///
/// let mut buf = OwnedBuf::new();
///
/// let first = buf.store_unsized("first")?;
/// let second = buf.store_unsized("second")?;
///
/// let map = phf::store_map(&mut buf, [(first, 1u32), (second, 2u32)])?;
/// let map = buf.bind(map)?;
///
/// assert_eq!(map.get("first")?, Some(&1));
/// assert_eq!(map.get(&first)?, Some(&1));
/// assert_eq!(map.get("second")?, Some(&2));
/// assert_eq!(map.get(&second)?, Some(&2));
/// assert_eq!(map.get("third")?, None);
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
///
/// Using non-references as keys:
///
/// ```
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::phf;
///
/// let mut buf = OwnedBuf::new();
///
/// let map = phf::store_map(&mut buf, [(10u64, 1), (20u64, 2)])?;
/// let map = buf.bind(map)?;
///
/// assert_eq!(map.get(&10u64)?, Some(&1));
/// assert_eq!(map.get(&20u64)?, Some(&2));
/// assert_eq!(map.get(&30u64)?, None);
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
pub fn store_map<K, V, S, I>(
    buf: &mut S,
    entries: I,
) -> Result<MapRef<K, V, S::ByteOrder, S::Size>, Error>
where
    K: Visit + ZeroCopy,
    V: ZeroCopy,
    K::Target: Hash,
    S: ?Sized + StoreBuf,
    I: IntoIterator<Item = (K, V)>,
    I::IntoIter: ExactSizeIterator,
{
    let entries = entries.into_iter().map(|(k, v)| Entry::new(k, v));
    let (key, entries, displacements) = store_raw(buf, entries, |entry| &entry.key)?;
    Ok(MapRef::new(key, entries, displacements))
}

/// Store a set based on a perfect hash function into a buffer.
///
/// This will utilize a perfect hash function derived from the [`phf` crate] to
/// construct a persistent hash set.
///
/// This returns a [`SetRef`] which can be bound into a [`Set`] through the
/// [`bind()`] method for convenience.
///
/// [`phf` crate]: https://crates.io/crates/phf
/// [`Set`]: crate::phf::Set
/// [`bind()`]: crate::buf::Buf::bind
///
/// # Errors
///
/// Errors if two values are equal, since a perfect hash function cannot be
/// constructed for them. Values are compared through their [`Hash`]
/// implementation, so different values which feed the same data to the hasher
/// are also considered equal.
///
/// This also errors if no perfect hash function has been found after a large
/// number of attempts.
///
/// ```
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::phf;
///
/// let mut buf = OwnedBuf::new();
///
/// assert!(phf::store_set(&mut buf, [1u32, 1]).is_err());
/// ```
///
/// # Examples
///
/// ```
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::phf;
///
/// let mut buf = OwnedBuf::new();
///
/// let first = buf.store_unsized("first")?;
/// let second = buf.store_unsized("second")?;
/// let third = buf.store_unsized("third")?;
///
/// let set = phf::store_set(&mut buf, [first, second])?;
/// let set = buf.bind(set)?;
///
/// assert!(set.contains("first")?);
/// assert!(set.contains(&first)?);
/// assert!(set.contains("second")?);
/// assert!(set.contains(&second)?);
/// assert!(!set.contains("third")?);
/// assert!(!set.contains(&third)?);
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
///
/// Using non-references as keys:
///
/// ```
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::phf;
///
/// let mut buf = OwnedBuf::new();
///
/// let set = phf::store_set(&mut buf, [1, 2])?;
/// let set = buf.bind(set)?;
///
/// assert!(set.contains(&1)?);
/// assert!(set.contains(&2)?);
/// assert!(!set.contains(&3)?);
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
pub fn store_set<S, I>(
    buf: &mut S,
    entries: I,
) -> Result<SetRef<I::Item, S::ByteOrder, S::Size>, Error>
where
    S: ?Sized + StoreBuf,
    I: IntoIterator<Item: Visit<Target: Hash> + ZeroCopy, IntoIter: ExactSizeIterator>,
{
    let (key, entries, displacements) = store_raw(buf, entries, |entry| entry)?;
    Ok(SetRef::new(key, entries, displacements))
}

fn store_raw<K, I, S, F>(
    buf: &mut S,
    entries: I,
    access: F,
) -> Result<
    (
        HashKey,
        Ref<[I::Item], S::ByteOrder, S::Size>,
        Ref<[Displacement<S::ByteOrder>], S::ByteOrder, S::Size>,
    ),
    Error,
>
where
    K: Visit<Target: Hash> + ZeroCopy,
    I: IntoIterator<Item: ZeroCopy, IntoIter: ExactSizeIterator>,
    S: ?Sized + StoreBuf,
    F: Fn(&I::Item) -> &K,
{
    let entries = build_slice(buf, entries)?;
    let len = crate::phf::generator::displacements_len(entries.len());
    let displacements = build_slice(
        buf,
        (0..len).map(|_| Entry::new(Endian::new(0), Endian::new(0))),
    )?;

    let len = buf.len();

    let map = build_slice(buf, (0..entries.len()).map(|_| usize::MAX))?;

    let hash_state = {
        buf.align_in_place()?;

        // SAFETY: The internal structures are all padded to avoid uninitialized
        // data.
        let buf = unsafe { buf.as_mut_buf() };

        crate::phf::generator::generate_hash(buf, &entries, &displacements, &map, access)?
    };

    // `map[slot]` is the index of the entry which belongs at `slot`. Invert it
    // into `permutation[entry] = slot`, since the cycle sort below moves each
    // entry to the position named by the permutation it is given.
    let mut permutation = vec![0usize; entries.len()];

    for (slot, a) in map.iter().enumerate() {
        let entry = *buf.as_buf().load(a)?;

        let Some(to) = permutation.get_mut(entry) else {
            return Err(out_of_bounds(entry, entries.len()));
        };

        *to = slot;
    }

    for from in 0..entries.len() {
        let Some(mut to) = permutation.get(from).copied() else {
            return Err(out_of_bounds(from, entries.len()));
        };

        while from != to {
            let (Some(a), Some(b), Some(next)) =
                (entries.get(from), entries.get(to), permutation.get_mut(to))
            else {
                return Err(out_of_bounds(to, entries.len()));
            };

            buf.swap(a, b)?;
            to = mem::replace(next, to);
        }
    }

    // Free up temporary memory we needed to build the map.
    buf.truncate(len);
    Ok((hash_state.key, entries, displacements))
}

fn build_slice<S, I>(
    buf: &mut S,
    entries: I,
) -> Result<Ref<[I::Item], S::ByteOrder, S::Size>, Error>
where
    S: ?Sized + StoreBuf,
    I: IntoIterator<Item: ZeroCopy, IntoIter: ExactSizeIterator>,
{
    let offset = buf.next_offset::<I::Item>()?;
    let iter = entries.into_iter();
    let len = iter.len();

    for value in iter {
        buf.store(&value)?;
    }

    // SAFETY: Rust language requirements ensures that layouts are not violated.
    Ok(unsafe { Ref::try_with_metadata_unchecked(offset, len)? })
}
