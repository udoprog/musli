#![allow(clippy::assertions_on_constants)]

use core::{array, mem};

use anyhow::Result;

use crate::endian::{Big, Little};
use crate::mem::PackedMaybeUninit;
use crate::{Ref, ZeroCopy};

use super::owned_buf::grow_capacity;
use super::{AllocError, OwnedBuf, SliceMut, max_capacity_for_align};

#[derive(Debug, PartialEq, ZeroCopy)]
#[zero_copy(crate)]
#[repr(C)]
struct Inner {
    first: u8,
    second: u64,
}

#[test]
fn allocate_array_needing_padding() -> Result<()> {
    #[derive(Debug, PartialEq, ZeroCopy)]
    #[zero_copy(crate)]
    #[repr(C)]
    struct Element {
        first: u8,
        second: u32,
        third: [Inner; 2],
    }

    const _: () = assert!(Element::PADDED);

    let mut buf = OwnedBuf::new();

    let array = buf.store_uninit::<[Element; 10]>()?;

    let values = array::from_fn(|index| Element {
        first: index as u8,
        second: 0x01020304u32,
        third: [
            Inner {
                first: index as u8,
                second: 0x05060708090a0b0cu64,
            },
            Inner {
                first: index as u8,
                second: 0x05060708090a0b0cu64,
            },
        ],
    });

    buf.load_uninit_mut(array)?.write(&values);
    let array = array.assume_init();

    assert_eq!(buf.load(array)?, &values);
    Ok(())
}

#[test]
fn allocate_array_not_needing_padding() -> Result<()> {
    #[derive(Debug, PartialEq, ZeroCopy)]
    #[zero_copy(crate)]
    #[repr(C)]
    struct Element {
        first: u32,
        second: u32,
        third: u32,
    }

    const _: () = assert!(!Element::PADDED);

    let mut buf = OwnedBuf::new();

    let array = buf.store_uninit::<[Element; 10]>()?;

    let values = array::from_fn(|index| Element {
        first: index as u32,
        second: 0x01020304u32,
        third: 0x05060708u32,
    });

    buf.load_uninit_mut(array)?.write(&values);
    let array = array.assume_init();

    assert_eq!(buf.load(array)?, &values);
    Ok(())
}

#[test]
fn test_unaligned_write() -> Result<()> {
    #[derive(ZeroCopy)]
    #[repr(C)]
    #[zero_copy(crate)]
    struct Custom {
        string: Ref<str>,
    }

    let mut buf = OwnedBuf::with_capacity_and_alignment::<u8>(128)?;
    buf.extend_from_slice(&[1])?;

    let reference: Ref<PackedMaybeUninit<Custom>> = buf.store_uninit::<Custom>()?;

    let string = buf.store_unsized("Hello World!")?;

    buf.load_uninit_mut(reference)?.write(&Custom { string });

    let reference = reference.assume_init();

    assert_eq!(reference.offset(), 4);

    buf.align_in_place()?;

    let custom = buf.load(reference)?;
    assert_eq!(buf.load(custom.string)?, "Hello World!");
    Ok(())
}

#[test]
fn inner_padding() -> Result<()> {
    #[derive(Debug, PartialEq, Clone, Copy, ZeroCopy)]
    #[repr(C, align(8))]
    #[zero_copy(crate)]
    struct Inner {
        field: u8,
    }

    #[derive(Debug, PartialEq, Clone, Copy, ZeroCopy)]
    #[repr(C, align(16))]
    #[zero_copy(crate)]
    struct Inner2 {
        field: u32,
    }

    #[derive(ZeroCopy)]
    #[repr(C)]
    #[zero_copy(crate)]
    struct Custom {
        inner: Inner,
        inner2: Inner2,
    }

    const _: () = assert!(Custom::PADDED);
    const _: () = assert!(Inner::PADDED);
    const _: () = assert!(Inner2::PADDED);

    let inner = Inner { field: 10 };
    let inner2 = Inner2 { field: 20 };
    let custom = Custom { inner, inner2 };

    let mut buf = OwnedBuf::with_capacity_and_alignment::<u8>(128)?;
    buf.extend_from_slice(&[1])?;

    let reference: Ref<PackedMaybeUninit<Custom>> = buf.store_uninit::<Custom>()?;

    buf.load_uninit_mut(reference)?.write(&custom);

    let reference = reference.assume_init();

    assert_eq!(reference.offset(), 16);

    buf.align_in_place()?;

    let custom = buf.load(reference)?;
    assert_eq!(&custom.inner, &inner);
    assert_eq!(&custom.inner2, &inner2);
    Ok(())
}

#[test]
fn test_packing() {
    #[derive(ZeroCopy)]
    #[repr(C, packed)]
    #[zero_copy(crate)]
    struct Packed {
        inner: u8,
        inner2: u32,
    }

    const _: () = assert!(!Packed::PADDED);

    #[derive(ZeroCopy)]
    #[repr(C, packed(1))]
    #[zero_copy(crate)]
    struct Packed1 {
        inner: u8,
        inner2: u32,
    }

    const _: () = assert!(!Packed1::PADDED);
}

/// A reference whose start is in bounds but whose end is not must be rejected,
/// since writing through it would store past the end of the slice.
#[test]
fn slice_mut_load_uninit_mut_rejects_value_past_end() {
    let mut bytes = [0u8; 4];
    let mut buf = SliceMut::new(&mut bytes);

    let reference = Ref::<PackedMaybeUninit<u64>>::new(0u32);
    assert!(buf.load_uninit_mut(reference).is_err());
}

/// A reference taken from a larger, foreign buffer must not allow writing past
/// the end of a smaller one.
#[test]
fn slice_mut_load_uninit_mut_rejects_foreign_ref() -> Result<()> {
    let mut large = [0u8; 64];
    let mut large = SliceMut::new(&mut large);
    large.store(&0u32)?;
    let foreign = large.store_uninit::<[u32; 2]>()?;
    assert_eq!(foreign.offset(), 4);

    // The start of the foreign reference is in bounds of the smaller buffer,
    // but its end is past the end of the underlying slice.
    let mut small = [0u8; 8];
    let mut small = SliceMut::new(&mut small);
    small.store(&0u32)?;

    assert!(small.load_uninit_mut(foreign).is_err());
    Ok(())
}

/// A value which exactly fits the initialized region is still accepted.
#[test]
fn slice_mut_load_uninit_mut_exact_fit() -> Result<()> {
    let mut bytes = [0u8; 8];

    {
        let mut buf = SliceMut::new(&mut bytes);
        let reference = buf.store_uninit::<u64>()?;
        buf.load_uninit_mut(reference)?
            .write(&0x0102030405060708u64);
    }

    assert_eq!(bytes, 0x0102030405060708u64.to_ne_bytes());
    Ok(())
}

/// The clone of an empty buffer has no allocation, but keeps the requested
/// alignment. Aligning it must not free its dangling pointer.
#[test]
fn owned_buf_align_clone_of_empty() -> Result<()> {
    let mut buf = OwnedBuf::with_capacity(1024)?;
    buf.request_align::<u128>()?;
    buf.clear();

    let mut c = buf.clone();
    assert_eq!(c.capacity(), 0);
    assert_eq!(c.requested(), buf.requested());

    c.align_in_place()?;
    assert_eq!(c.capacity(), 0);
    assert!(c.is_aligned_with(c.requested()));

    // The aligned clone can still be cloned, dropped and stored to.
    drop(c.clone());
    let value = c.store(&42u128)?;
    c.align_in_place()?;
    assert_eq!(c.load(value)?, &42u128);
    Ok(())
}

#[test]
fn owned_buf_align_clone_of_empty_with_large_alignment() -> Result<()> {
    #[derive(ZeroCopy)]
    #[zero_copy(crate)]
    #[repr(C, align(4096))]
    struct Large {
        field: u32,
    }

    let mut buf = OwnedBuf::with_capacity(8192)?;
    buf.request_align::<Large>()?;
    buf.clear();

    let mut c = buf.clone();
    c.align_in_place()?;
    assert!(c.is_aligned_with(4096));

    let value = c.store(&Large { field: 42 })?;
    assert_eq!(c.load(value)?.field, 42);
    Ok(())
}

#[test]
fn owned_buf_capacity_overflow_is_an_error() -> Result<()> {
    assert_eq!(
        OwnedBuf::with_capacity(usize::MAX).err(),
        Some(AllocError::capacity(0, usize::MAX))
    );

    let mut buf = OwnedBuf::new();
    assert!(buf.reserve(isize::MAX as usize).is_err());
    assert!(buf.reserve(usize::MAX).is_err());

    // The buffer is still usable, also once it has an allocation.
    let value = buf.store(&42u32)?;
    assert!(buf.reserve(isize::MAX as usize).is_err());
    assert!(buf.reserve(usize::MAX).is_err());
    assert_eq!(buf.load(value)?, &42);
    Ok(())
}

#[test]
fn next_offset_overflow_is_an_error() -> Result<()> {
    let mut buf = OwnedBuf::new();
    buf.extend_from_slice(&[1])?;
    assert!(buf.next_offset_with_and_reserve(8, usize::MAX).is_err());
    assert_eq!(buf.as_slice(), &[1]);

    let mut bytes = [0u8; 16];
    let mut buf = SliceMut::new(&mut bytes);
    buf.extend_from_slice(&[1])?;
    assert!(buf.next_offset_with_and_reserve(8, usize::MAX).is_err());
    assert_eq!(buf.as_slice(), &[1]);
    Ok(())
}

#[test]
fn growth_is_capped() {
    let max = max_capacity_for_align(8);

    assert_eq!(grow_capacity(0, 8, 8), 8);
    assert_eq!(grow_capacity(100, 101, 8), 150);
    assert_eq!(grow_capacity(100, 200, 8), 200);
    // Growing by half does not fit, but what is needed does.
    assert_eq!(grow_capacity(max - 10, max - 5, 8), max);
    // What is needed does not fit, which is left for the allocation to report.
    assert_eq!(grow_capacity(max, max + 1, 8), max + 1);
}

#[test]
fn slice_mut_smaller_than_requested_alignment() -> Result<()> {
    let mut bytes = [0u8; 4];

    {
        let mut buf = SliceMut::new(&mut bytes);
        assert!(buf.requested() >= 4);
        buf.store(&1u8)?;
        buf.extend_from_slice(&[2, 3, 4])?;
        assert!(buf.store(&5u8).is_err());
        assert_eq!(buf.as_slice(), &[1, 2, 3, 4]);
    }

    assert_eq!(bytes, [1, 2, 3, 4]);

    let mut buf = SliceMut::new(&mut []);
    buf.store(&())?;
    assert!(buf.store(&1u8).is_err());
    Ok(())
}

#[test]
fn buffers_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}

    assert_send_sync::<OwnedBuf>();
    assert_send_sync::<OwnedBuf<Big, usize>>();
    assert_send_sync::<OwnedBuf<Little, u8>>();
    assert_send_sync::<SliceMut<'_>>();
    assert_send_sync::<SliceMut<'_, Big, usize>>();
    assert_send_sync::<SliceMut<'_, Little, u8>>();
}

#[cfg(feature = "std")]
#[test]
fn owned_buf_write_with_custom_parameters() -> Result<()> {
    use std::io::Write;

    let mut buf = OwnedBuf::new()
        .with_byte_order::<Big>()
        .with_size::<usize>();
    buf.write_all(b"hello")?;
    assert_eq!(buf.as_slice(), b"hello");
    Ok(())
}

#[test]
fn to_bytes_mut_accepts_any_bytes() {
    let mut value = 42u32;
    value.to_bytes_mut().fill(0xff);
    assert_eq!(value, u32::MAX);

    let mut value = Inner {
        first: 1,
        second: 2,
    };
    value.to_bytes_mut_padded().fill(0xff);
    assert_eq!(value.first, u8::MAX);
    assert_eq!(value.second, u64::MAX);
}

/// Every byte of a buffer must be initialized, both before and after a value
/// with padding is written to it.
#[test]
fn load_uninit_mut_leaves_buffer_initialized() -> Result<()> {
    fn sum(bytes: &[u8]) -> u32 {
        bytes.iter().map(|b| u32::from(*b)).sum()
    }

    let value = Inner {
        first: 1,
        second: 2,
    };

    let mut buf = OwnedBuf::new();
    let at = buf.store_uninit::<Inner>()?;
    buf.load_uninit_mut(at)?;
    assert_eq!(sum(buf.as_slice()), 0);
    let written = buf.load_uninit_mut(at)?.write(&value);
    assert_eq!(sum(written), 3);
    assert_eq!(sum(buf.as_slice()), 3);
    assert_eq!(buf.load(at.assume_init())?, &value);

    let mut bytes = [0xffu8; 32];

    {
        let mut buf = SliceMut::new(&mut bytes);
        let at = buf.store_uninit::<Inner>()?;
        buf.load_uninit_mut(at)?;
        assert_eq!(sum(buf.as_slice()), 0);
        buf.load_uninit_mut(at)?.write(&value);
        assert_eq!(sum(buf.as_slice()), 3);
    }

    assert_eq!(sum(&bytes), 3 + 16 * 0xff);
    Ok(())
}

/// Swapping what `load_uninit_mut` returns only swaps which location is written
/// to, and never the contents of the buffers.
#[test]
fn load_uninit_mut_swap() -> Result<()> {
    let mut a = OwnedBuf::new();
    let mut b = OwnedBuf::new();

    let a_at = a.store_uninit::<u32>()?;
    let b_at = b.store_uninit::<u32>()?;

    {
        let mut a = a.load_uninit_mut(a_at)?;
        let mut b = b.load_uninit_mut(b_at)?;
        mem::swap(&mut a, &mut b);
        a.write(&1);
    }

    assert_eq!(a.load(a_at.assume_init())?, &0);
    assert_eq!(b.load(b_at.assume_init())?, &1);
    Ok(())
}

#[test]
fn owned_buf_load_uninit_mut_rejects_out_of_bounds() -> Result<()> {
    let mut buf = OwnedBuf::new();
    buf.store(&0u32)?;

    let past_end = Ref::<PackedMaybeUninit<u64>>::new(0u32);
    assert!(buf.load_uninit_mut(past_end).is_err());

    // The largest offset a reference to the value can have.
    let last = usize::MAX - mem::size_of::<u32>();
    let last = Ref::<PackedMaybeUninit<u32>, Little, usize>::new(last);
    assert!(buf.load_uninit_mut(last).is_err());
    Ok(())
}
