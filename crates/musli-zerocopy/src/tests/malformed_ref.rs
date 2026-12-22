//! Tests that references whose elements are out of reach, which might be read
//! from an untrusted buffer, are reported as errors rather than panicking.

use alloc::string::ToString;

use crate::endian::{Big, Little, Native};
use crate::pointer::Pointee;
use crate::slice::{Packed, binary_search_by};
use crate::{Buf, Error, OwnedBuf, Ref, ZeroCopy, phf, swiss};

/// An offset from which only a single `u64` can be referenced with a `u32`.
const OFFSET: u32 = u32::MAX - 7;

/// Construct a slice reference which hasn't been validated.
fn unchecked<T>(offset: u32, len: u32) -> Ref<[T], Native, u32>
where
    T: ZeroCopy,
{
    // SAFETY: Nothing about the reference is relied on for safety.
    unsafe { Ref::new_unchecked(offset, len) }
}

#[test]
fn elements_must_be_referenceable() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    buf.store(&OFFSET.to_le())?;
    buf.store(&10u32.to_le())?;
    buf.store(&OFFSET.to_be())?;
    buf.store(&10u32.to_be())?;

    let e = buf
        .load(Ref::<Ref<[u64], Little>>::new(0u32))
        .unwrap_err()
        .to_string();

    assert_eq!(
        e,
        "Slice at offset 4294967288 has 10 elements, some of which are not in the valid range 0-4294967295"
    );

    assert!(buf.load(Ref::<Ref<[u64], Big>>::new(8u32)).is_err());
    Ok(())
}

#[test]
fn end_does_not_have_to_be_referenceable() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    buf.store(&OFFSET.to_le())?;
    buf.store(&1u32.to_le())?;

    let slice = *buf.load(Ref::<Ref<[u64], Little>>::new(0u32))?;
    assert_eq!(slice.get(0).map(Ref::offset), Some(OFFSET as usize));
    assert!(slice.get(1).is_none());
    Ok(())
}

#[test]
fn constructors_agree_with_validation() {
    macro_rules! test {
        ($order:path) => {
            assert!(Ref::<[u64], $order, u8>::try_with_metadata(247u32, 2).is_ok());
            assert!(Ref::<[u64], $order, u8>::try_with_metadata(248u32, 2).is_err());
            assert!(Ref::<[u64], $order, u8>::try_with_metadata(255u32, 1).is_ok());
            assert!(Ref::<[u64], $order, u8>::try_with_metadata(255u32, 0).is_ok());
            assert!(Ref::<[()], $order, u8>::try_with_metadata(255u32, 255).is_ok());
            assert!(Ref::<[[u8; 257]], $order, u8>::try_with_metadata(0u32, 1).is_ok());
            assert!(Ref::<[[u8; 257]], $order, u8>::try_with_metadata(0u32, 2).is_err());

            let bytes = Ref::<u64, $order, u8>::new(250u32);
            assert!(bytes.try_coerce::<[u8]>().is_err());
        };
    }

    test!(Native);
    test!(Little);
    test!(Big);
}

#[test]
fn stored_slices_are_referenceable() -> Result<(), Error> {
    let mut buf = OwnedBuf::with_capacity(512)?.with_size::<u8>();
    buf.store_slice(&[0u8; 250])?;
    assert!(buf.store_slice(&[0u8; 7]).is_err());
    Ok(())
}

#[test]
fn unvalidated_slice() -> Result<(), Error> {
    let buf = Buf::new(&[]);
    let slice = unchecked::<u64>(OFFSET, 10);

    assert_eq!(slice.get(0).map(Ref::offset), Some(OFFSET as usize));
    assert!(slice.get(1).is_none());
    assert!(slice.get(9).is_none());
    assert_eq!(slice.get_unchecked(0).offset(), OFFSET as usize);
    assert_eq!(slice.get_unchecked(1).offset(), u32::MAX as usize);
    assert_eq!(slice.get_unchecked(usize::MAX).offset(), u32::MAX as usize);
    assert!(slice.split_at(5).is_err());

    assert!(binary_search_by(buf, slice, |_| Ok(core::cmp::Ordering::Less)).is_err());
    Ok(())
}

#[test]
fn packed_slice() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    buf.store(&(usize::MAX - 7).to_le())?;
    buf.store(&10usize.to_le())?;

    let packed = Ref::<Packed<[u64], Little, usize, usize>>::new(0u32);
    let slice = *buf.load(packed)?;

    assert_eq!(slice.offset(), usize::MAX - 7);
    assert_eq!(slice.len(), 10);
    assert!(slice.get(0).is_none());
    assert!(slice.get(9).is_none());
    assert_eq!(slice.get_unchecked(9).offset(), usize::MAX - 8);
    assert!(buf.load(slice.get_unchecked(9)).is_err());
    assert!(slice.split_at(5).is_err());
    assert!(slice.split_at(11).is_err());
    assert!(buf.load(slice).is_err());
    assert!(binary_search_by(&buf, slice, |_| Ok(core::cmp::Ordering::Less)).is_err());
    Ok(())
}

#[test]
fn load_at_end_of_address_space() {
    let mut data = [0u8; 16];
    // SAFETY: Nothing is written to the buffer.
    let buf = unsafe { Buf::new_mut(&mut data) };

    for offset in [usize::MAX, usize::MAX - 3, usize::MAX - 4, 17] {
        assert!(buf.load_at::<u32>(offset).is_err());
        assert!(buf.load_at_mut::<u32>(offset).is_err());
        assert!(buf.load_at_unaligned::<u32>(offset).is_err());
    }
}

/// Store `value`, and replace the reference stored `at` a number of bytes into
/// it, which should be the `entries` with the given `len`.
fn with_malformed_entries<T>(buf: &mut OwnedBuf, value: T, at: usize, len: u32) -> Ref<T>
where
    T: ZeroCopy,
    T: Pointee<Metadata = (), Stored<u32> = ()>,
{
    let value = buf.store(&value).unwrap();
    buf.align_in_place().unwrap();
    assert!(buf.load(value).is_ok());

    let at = value.offset() + at;

    // SAFETY: Only initialized integers are written.
    let buf = unsafe { buf.as_mut_buf() };
    assert_eq!(*buf.load_at::<u32>(at + 4).unwrap(), len.to_le());
    *buf.load_at_mut::<u32>(at).unwrap() = OFFSET.to_le();
    value
}

#[test]
fn maps_and_sets_with_malformed_entries() -> Result<(), Error> {
    // Offsets of the `entries` reference, which comes after the key, and for
    // swiss tables also after the reference to the control bytes.
    const PHF: usize = 8;
    const SWISS: usize = 16;

    fn assert_error<T>(result: Result<T, Error>) {
        let Err(error) = result else {
            panic!("expected malformed entries to be rejected");
        };

        let error = error.to_string();
        assert!(error.starts_with("Slice at offset 4294967288"), "{error}");
    }

    let entries = [(1u32, 10u32), (2, 20), (3, 30)];
    let keys = [1u32, 2, 3];

    let mut buf = OwnedBuf::new();

    let map = phf::store_map(&mut buf, entries)?;
    let map = with_malformed_entries(&mut buf, map, PHF, 3);
    assert_error(buf.load(map).and_then(|map| map.get(&buf, &2u32)));

    let set = phf::store_set(&mut buf, keys)?;
    let set = with_malformed_entries(&mut buf, set, PHF, 3);
    assert_error(buf.load(set).and_then(|set| set.contains(&buf, &2u32)));

    let map = swiss::store_map(&mut buf, entries)?;
    let map = with_malformed_entries(&mut buf, map, SWISS, 4);
    assert_error(buf.load(map).and_then(|map| map.get(&buf, &2u32)));

    let set = swiss::store_set(&mut buf, keys)?;
    let set = with_malformed_entries(&mut buf, set, SWISS, 4);
    assert_error(buf.load(set).and_then(|set| set.contains(&buf, &2u32)));
    Ok(())
}
