//! Tests that stored tables are read the same on every architecture.
//!
//! The archives next to this file were stored on x86-64, which uses SSE2 for the
//! groups in swiss tables. Miri uses the generic implementation, and can be used
//! to test other architectures through `--target`.

use core::hash::{Hash, Hasher};

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::buf::aligned_buf_with;
use crate::endian::{Big, Little};
use crate::sip::{Hasher128, SipHasher13};
use crate::{Buf, ByteOrder, Endian, Error, OwnedBuf, Ref, ZeroCopy, phf, swiss};

/// Large enough for keys to be placed outside of the first group they probe.
const SWISS_LEN: u32 = 200;
const PHF_LEN: u32 = 50;

#[derive(ZeroCopy)]
#[repr(C)]
#[zero_copy(crate)]
struct SwissTables<E>
where
    E: ByteOrder,
{
    map: swiss::MapRef<Endian<u32, E>, Endian<u32, E>, E>,
    set: swiss::SetRef<Ref<str, E>, E>,
}

#[derive(ZeroCopy)]
#[repr(C)]
#[zero_copy(crate)]
struct PhfTables<E>
where
    E: ByteOrder,
{
    map: phf::MapRef<Endian<u32, E>, Endian<u32, E>, E>,
    set: phf::SetRef<Ref<str, E>, E>,
}

fn string(n: u32) -> String {
    format!("string {n}")
}

fn value(n: u32) -> u32 {
    n << 20
}

fn entries<E>(len: u32) -> Vec<(Endian<u32, E>, Endian<u32, E>)>
where
    E: ByteOrder,
{
    (0..len)
        .map(|n| (Endian::new(n), Endian::new(value(n))))
        .collect()
}

fn strings<E>(buf: &mut OwnedBuf<E>, len: u32) -> Result<Vec<Ref<str, E>>, Error>
where
    E: ByteOrder,
{
    (0..len).map(|n| buf.store_unsized(&*string(n))).collect()
}

fn store_swiss<E>() -> Result<OwnedBuf<E>, Error>
where
    E: ByteOrder,
{
    let mut buf = OwnedBuf::new().with_byte_order::<E>();
    let tables = buf.store_uninit::<SwissTables<E>>()?;

    let map = swiss::store_map(&mut buf, entries(SWISS_LEN))?;
    let strings = strings(&mut buf, SWISS_LEN)?;
    let set = swiss::store_set(&mut buf, strings)?;

    buf.load_uninit_mut(tables)?
        .write(&SwissTables { map, set });
    Ok(buf)
}

fn store_phf<E>() -> Result<OwnedBuf<E>, Error>
where
    E: ByteOrder,
{
    let mut buf = OwnedBuf::new().with_byte_order::<E>();
    let tables = buf.store_uninit::<PhfTables<E>>()?;

    let map = phf::store_map(&mut buf, entries(PHF_LEN))?;
    let strings = strings(&mut buf, PHF_LEN)?;
    let set = phf::store_set(&mut buf, strings)?;

    buf.load_uninit_mut(tables)?.write(&PhfTables { map, set });
    Ok(buf)
}

fn read_swiss<E>(buf: &Buf) -> Result<(), Error>
where
    E: ByteOrder,
{
    let tables = buf.load(Ref::<SwissTables<E>>::zero())?;
    let map = buf.bind(tables.map)?;

    assert_eq!(tables.map.len(), SWISS_LEN as usize);
    assert_eq!(map.len(), SWISS_LEN as usize);

    for n in 0..SWISS_LEN * 2 {
        let expected = (n < SWISS_LEN).then(|| value(n));
        let string = string(n);

        let actual = tables.map.get(buf, &n)?;
        assert_eq!(actual.map(|v| v.to_ne()), expected, "key {n}");
        assert_eq!(map.get(&n)?.map(|v| v.to_ne()), expected, "key {n}");

        let actual = tables.set.contains(buf, string.as_str())?;
        assert_eq!(actual, expected.is_some(), "{string}");
    }

    Ok(())
}

fn read_phf<E>(buf: &Buf) -> Result<(), Error>
where
    E: ByteOrder,
{
    let tables = buf.load(Ref::<PhfTables<E>>::zero())?;
    let map = buf.bind(tables.map)?;

    for n in 0..PHF_LEN * 2 {
        let expected = (n < PHF_LEN).then(|| value(n));
        let string = string(n);

        let actual = tables.map.get(buf, &n)?;
        assert_eq!(actual.map(|v| v.to_ne()), expected, "key {n}");
        assert_eq!(map.get(&n)?.map(|v| v.to_ne()), expected, "key {n}");

        let actual = tables.set.contains(buf, string.as_str())?;
        assert_eq!(actual, expected.is_some(), "{string}");
    }

    Ok(())
}

/// The stored bytes only change if the format does, in which case the archives
/// have to be replaced and it's a breaking change.
#[test]
fn swiss_archives() -> Result<(), Error> {
    const LITTLE: &[u8] = include_bytes!("tables/swiss-little.bin");
    const BIG: &[u8] = include_bytes!("tables/swiss-big.bin");

    read_swiss::<Little>(&aligned_buf_with(LITTLE, 16)?)?;
    read_swiss::<Big>(&aligned_buf_with(BIG, 16)?)?;

    assert!(store_swiss::<Little>()?[..] == *LITTLE);
    assert!(store_swiss::<Big>()?[..] == *BIG);
    Ok(())
}

/// The stored bytes are not compared, since the random number generator used to
/// look for a perfect hash function differs between platforms. The function it
/// finds is stored, so this does not affect reading.
#[test]
fn phf_archives() -> Result<(), Error> {
    const LITTLE: &[u8] = include_bytes!("tables/phf-little.bin");
    const BIG: &[u8] = include_bytes!("tables/phf-big.bin");

    read_phf::<Little>(&aligned_buf_with(LITTLE, 16)?)?;
    read_phf::<Big>(&aligned_buf_with(BIG, 16)?)?;

    read_phf::<Little>(&store_phf::<Little>()?)?;
    read_phf::<Big>(&store_phf::<Big>()?)?;
    Ok(())
}

#[test]
fn bound_sets() -> Result<(), Error> {
    fn check<E>() -> Result<(), Error>
    where
        E: ByteOrder,
    {
        let mut buf = OwnedBuf::new().with_byte_order::<E>();

        let values = strings(&mut buf, PHF_LEN)?;
        let swiss = swiss::store_set(&mut buf, values.iter().copied())?;
        let phf = phf::store_set(&mut buf, values)?;

        let swiss = buf.bind(swiss)?;
        let phf = buf.bind(phf)?;

        for n in 0..PHF_LEN * 2 {
            let string = string(n);
            assert_eq!(swiss.contains(string.as_str())?, n < PHF_LEN, "{string}");
            assert_eq!(phf.contains(string.as_str())?, n < PHF_LEN, "{string}");
        }

        Ok(())
    }

    check::<Little>()?;
    check::<Big>()
}

/// Integers are hashed as their little-endian bytes, and pointer-sized ones as
/// if they were 64 bits.
#[test]
fn integers_are_hashed_portably() {
    #[track_caller]
    fn check(value: impl Hash, bytes: &[u8]) {
        // The prefix leaves the hasher unaligned.
        for prefix in 0..8 {
            let mut a = SipHasher13::new_with_keys(1, 2);
            let mut b = a;

            a.write(&[0xff; 8][..prefix]);
            b.write(&[0xff; 8][..prefix]);

            value.hash(&mut a);
            b.write(bytes);
            assert_eq!(a.finish128(), b.finish128(), "prefix {prefix}");
        }
    }

    check(0x01u8, &[1]);
    check(0x0102u16, &[2, 1]);
    check(0x01020304u32, &[4, 3, 2, 1]);
    check(0x0102030405060708u64, &[8, 7, 6, 5, 4, 3, 2, 1]);
    check(
        0x0102030405060708090a0b0c0d0e0f10u128,
        &[16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1],
    );
    check(0x0102usize, &[2, 1, 0, 0, 0, 0, 0, 0]);

    check(-2i8, &[0xfe]);
    check(-2i16, &[0xfe, 0xff]);
    check(-2i32, &[0xfe, 0xff, 0xff, 0xff]);
    check(-2i64, &[0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    check(-2isize, &[0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
}
