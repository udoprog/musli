//! Tests that a reference behaves the same regardless of its byte order.

use alloc::format;
use alloc::vec::Vec;

use crate::endian::{Big, Little, Native};
use crate::{ByteOrder, Error, OwnedBuf, Ref, ZeroCopy};

fn array_into_slice_in<E>() -> Result<(), Error>
where
    E: ByteOrder,
{
    let mut buf = OwnedBuf::new().with_byte_order::<E>();
    buf.store(&0u32)?;
    let array = buf.store(&[1u32, 2, 3])?;
    let slice = array.array_into_slice()?;

    assert_eq!(slice.offset(), 4);
    assert_eq!(slice.len(), 3);
    assert_eq!(buf.load(slice)?, &[1, 2, 3]);
    Ok(())
}

#[test]
fn array_into_slice() -> Result<(), Error> {
    array_into_slice_in::<Native>()?;
    array_into_slice_in::<Little>()?;
    array_into_slice_in::<Big>()
}

/// Test that iterating over a slice agrees with its length and with `get`.
fn assert_iter<T, E>(slice: Ref<[T], E, u16>)
where
    T: ZeroCopy,
    E: ByteOrder,
{
    let offsets = (0..slice.len())
        .filter_map(|n| Some(slice.get(n)?.offset()))
        .collect::<Vec<_>>();

    assert_eq!(offsets.len(), slice.len());
    assert_eq!(slice.iter().size_hint(), (slice.len(), Some(slice.len())));
    assert!(slice.iter().map(Ref::offset).eq(offsets.iter().copied()));
    assert!(
        slice
            .iter()
            .rev()
            .map(Ref::offset)
            .eq(offsets.iter().rev().copied())
    );
}

fn iter_in<E>() -> Result<(), Error>
where
    E: ByteOrder,
{
    assert_iter(Ref::<[u64], E, u16>::try_with_metadata(4u32, 0)?);
    assert_iter(Ref::<[u64], E, u16>::try_with_metadata(4u32, 3)?);
    // The end of the slice is out of range.
    assert_iter(Ref::<[u64], E, u16>::try_with_metadata(65520u32, 2)?);
    // Zero-sized elements.
    assert_iter(Ref::<[()], E, u16>::try_with_metadata(4u32, 3)?);
    // The size of the element is out of range.
    assert_iter(Ref::<[[u8; 65537]], E, u16>::try_with_metadata(4u32, 1)?);
    Ok(())
}

#[test]
fn iter() -> Result<(), Error> {
    iter_in::<Native>()?;
    iter_in::<Little>()?;
    iter_in::<Big>()
}

#[test]
fn iter_from_both_ends() {
    let mut it = Ref::<[u32]>::with_metadata(0u32, 3).iter();
    assert_eq!(it.next().map(Ref::offset), Some(0));
    assert_eq!(it.next_back().map(Ref::offset), Some(8));
    assert_eq!(it.next().map(Ref::offset), Some(4));
    assert!(it.next_back().is_none());
    assert!(it.next().is_none());
}

#[test]
fn iter_unvalidated() {
    // SAFETY: Nothing about the reference is relied on for safety.
    let slice = unsafe { Ref::<[u64], Native, u16>::new_unchecked(0, 10000) };
    assert_eq!(slice.iter().count(), 10000);
    assert_eq!(slice.iter().rev().count(), 10000);
}

fn metadata_in<E>() -> Result<(), Error>
where
    E: ByteOrder,
{
    let mut buf = OwnedBuf::new().with_byte_order::<E>();
    let string = buf.store_unsized("hello")?;
    let slice = buf.store_slice(&[1u32, 2, 3])?;
    let () = buf.store(&1u32)?.metadata();

    assert_eq!(string.metadata(), 5);
    assert_eq!(slice.metadata(), 3);

    buf.align_in_place()?;
    assert_eq!(buf.load(string)?, "hello");
    assert_eq!(buf.load(slice)?, &[1, 2, 3]);

    // SAFETY: Only initialized integers are written.
    let buf = unsafe { buf.as_mut_buf() };
    buf.load_mut(slice)?[2] = 4;
    assert_eq!(buf.load(slice)?, &[1, 2, 4]);
    Ok(())
}

#[test]
fn metadata() -> Result<(), Error> {
    metadata_in::<Native>()?;
    metadata_in::<Little>()?;
    metadata_in::<Big>()
}

fn ordering_in<E>()
where
    E: ByteOrder,
{
    // Offsets and lengths which order differently if their bytes are swapped.
    let a = Ref::<u32, E>::new(1u32);
    let b = Ref::<u32, E>::new(256u32);
    assert!(a < b);
    assert!(a.cmp(&b).is_lt());
    assert!(a.cmp(&a).is_eq());

    let a = Ref::<[u32], E>::with_metadata(4u32, 1);
    let b = Ref::<[u32], E>::with_metadata(4u32, 256);
    let c = Ref::<[u32], E>::with_metadata(256u32, 1);
    assert!(a < b && b < c);
    assert!(a.cmp(&b).is_lt() && b.cmp(&c).is_lt());
}

#[test]
fn ordering() {
    ordering_in::<Native>();
    ordering_in::<Little>();
    ordering_in::<Big>();
}

fn debug_in<E>()
where
    E: ByteOrder,
{
    let slice = format!("{:?}", Ref::<[u32], E>::with_metadata(4u32, 3));
    assert!(slice.ends_with("{ offset: 4, metadata: 3 }"), "{slice}");
}

#[test]
fn debug() {
    debug_in::<Native>();
    debug_in::<Little>();
    debug_in::<Big>();
}
