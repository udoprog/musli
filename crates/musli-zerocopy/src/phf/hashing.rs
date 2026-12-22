use core::hash::Hash;

use crate::buf::{Buf, Visit};
use crate::endian::ByteOrder;
use crate::error::{Error, ErrorKind};
use crate::phf::{Displacement, Entry};
use crate::sip::{Hash128, Hasher128, SipHasher13};

#[derive(Clone, Copy)]
#[non_exhaustive]
pub(crate) struct Hashes {
    pub(crate) g: usize,
    pub(crate) f1: u32,
    pub(crate) f2: u32,
}

pub(crate) type HashKey = u64;

#[inline]
pub(crate) fn displace(f1: u32, f2: u32, d1: u32, d2: u32) -> u32 {
    d2.wrapping_add(f1.wrapping_mul(d1)).wrapping_add(f2)
}

#[inline]
pub(crate) fn hash128<T>(buf: &Buf, value: &T, key: &HashKey) -> Result<Hash128, Error>
where
    T: ?Sized + Visit,
    T::Target: Hash,
{
    let mut hasher = SipHasher13::new_with_keys(0, *key);
    value.visit(buf, |value| value.hash(&mut hasher))?;
    Ok(hasher.finish128())
}

#[inline]
pub(crate) fn hash<T>(buf: &Buf, value: &T, key: &HashKey) -> Result<Hashes, Error>
where
    T: ?Sized + Visit,
    T::Target: Hash,
{
    let Hash128 { h1, h2 } = hash128(buf, value, key)?;

    Ok(Hashes {
        g: (h1 >> 32) as usize,
        f1: h1 as u32,
        f2: h2 as u32,
    })
}

#[inline]
pub(crate) fn out_of_bounds(index: usize, len: usize) -> Error {
    Error::new(ErrorKind::IndexOutOfBounds { index, len })
}

/// Reduce `hash` to an index within `len`, which might be zero if the data being
/// accessed is corrupt.
#[inline]
pub(crate) fn checked_index(hash: usize, len: usize) -> Result<usize, Error> {
    let Some(index) = hash.checked_rem(len) else {
        return Err(out_of_bounds(hash, len));
    };

    Ok(index)
}

#[inline]
pub(crate) fn get_index<E>(
    &Hashes { g, f1, f2 }: &Hashes,
    displacements: &[Displacement<E>],
    len: usize,
) -> Result<usize, Error>
where
    E: ByteOrder,
{
    let index = checked_index(g, displacements.len())?;

    let Some(&Entry { key: d1, value: d2 }) = displacements.get(index) else {
        return Err(out_of_bounds(index, displacements.len()));
    };

    checked_index(displace(f1, f2, d1.to_ne(), d2.to_ne()) as usize, len)
}

#[inline]
pub(crate) fn get_custom_index<'a, D, E>(
    &Hashes { g, f1, f2 }: &Hashes,
    get: D,
    displacements_len: usize,
    len: usize,
) -> Result<usize, Error>
where
    D: FnOnce(usize) -> Result<Option<&'a Displacement<E>>, Error>,
    E: ByteOrder,
{
    let index = checked_index(g, displacements_len)?;

    let Some(&Entry { key: d1, value: d2 }) = get(index)? else {
        return Err(out_of_bounds(index, displacements_len));
    };

    checked_index(displace(f1, f2, d1.to_ne(), d2.to_ne()) as usize, len)
}
