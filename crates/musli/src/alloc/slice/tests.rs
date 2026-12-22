use core::mem::MaybeUninit;
use std::collections::{BTreeSet, HashMap};
use std::fmt::{self, Write};
use std::string::String;
use std::vec::Vec as StdVec;

use crate::alloc::{Alloc, Allocator, ArrayBuffer, Box, Vec};

use super::{Header, HeaderId, Range, Slice};

const A: HeaderId = unsafe { HeaderId::new_unchecked(1) };
const B: HeaderId = unsafe { HeaderId::new_unchecked(2) };
const C: HeaderId = unsafe { HeaderId::new_unchecked(3) };
const D: HeaderId = unsafe { HeaderId::new_unchecked(4) };

#[repr(align(16))]
struct Aligned([u8; 16]);

/// Get `len` bytes of the buffer which start `offset` bytes past a 16 byte
/// boundary.
fn misalign(buf: &mut [MaybeUninit<u8>], offset: usize, len: usize) -> &mut [MaybeUninit<u8>] {
    let start = buf.as_ptr().align_offset(16) + offset;
    &mut buf[start..start + len]
}

fn to_ident(id: HeaderId) -> &'static Ident {
    Ident::new(match id {
        A => "A",
        B => "B",
        C => "C",
        D => "D",
        _ => unimplemented!("Unknown header id: {id:?}"),
    })
}

#[repr(transparent)]
struct Ident(str);

impl Ident {
    const fn new(string: &str) -> &Self {
        // SAFETY: Ident is repr transparent.
        unsafe { &*(string as *const _ as *const Self) }
    }
}

impl fmt::Debug for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Collect actual nodes and assert that they match the provided structure.
#[track_caller]
fn collect<E, N>(
    what: &'static str,
    mut current: Option<HeaderId>,
    expected: E,
    mut next: N,
) -> StdVec<HeaderId>
where
    E: IntoIterator<Item = (&'static str, HeaderId)>,
    N: FnMut(HeaderId) -> Option<HeaderId>,
{
    let mut actual = StdVec::new();
    let mut actual_idents = StdVec::new();
    let mut expected_idents = StdVec::new();
    let mut it = expected.into_iter();

    let mut errors = StdVec::new();

    loop {
        let expected = it.next();

        let expected_name = expected.map(|(n, _)| Ident::new(n));
        let expected_node = expected.map(|(_, n)| n);

        expected_idents.extend(expected_name);

        if current != expected_node {
            errors.push((expected_name, actual.len() + 1));
        }

        let Some(c) = current.take() else {
            break;
        };

        actual.push(c);
        actual_idents.push(to_ident(c));
        current = next(c);
    }

    if !errors.is_empty() {
        let mut s = String::new();

        writeln!(s, "Error in `{what}` list").unwrap();

        for (expected_name, at) in errors {
            writeln!(s, "Expected element #{at} {expected_name:?}` list").unwrap();
        }

        writeln!(s, "Actual list: {actual_idents:?}").unwrap();
        writeln!(s, "Expected list: {expected_idents:?}").unwrap();
        panic!("{s}")
    }

    actual
}

macro_rules! assert_free {
    ($i:expr $(, $free:expr)* $(,)?) => {{
        let expected: &'static [(&str, HeaderId)] = &[$((stringify!($free), $free)),*];
        let actual = collect("free", $i.free_head, expected.iter().copied(), |c| $i.header(c).next);
        assert_eq!(actual, [$($free),*], "Expected `free` list");

        let expected: &'static [HeaderId] = &[$($free),*];
        expected
    }};
}

macro_rules! assert_list {
    ($i:expr $(, $node:expr)* $(,)?) => {{
        let expected: &'static [(&str, HeaderId)] = &[$((stringify!($node), $node)),*];
        let backward = collect("backward", $i.tail, expected.iter().rev().copied(), |c| $i.header(c).prev);
        let forward = collect("forward", backward.last().copied(), expected.iter().copied(), |c| $i.header(c).next);
        assert!(forward.iter().eq(backward.iter().rev()), "The forward and backward lists should match");

        let expected: &'static [HeaderId] = &[$($node),*];
        expected
    }};
}

macro_rules! assert_structure {
    (
        $list:expr,
        occupied [$($occupied:expr),* $(,)?],
        free [$($free:expr),* $(,)?],
        list [$($node:expr),* $(,)?]
        $(, $region:expr => { $start:expr, $len:expr, $cap:expr })* $(,)?
    ) => {{
        let i = unsafe { &*$list.internal.get() };

        let occupied = [$($occupied)*];

        if i.occupied.as_slice() != occupied {
            let actual = i.occupied.map(to_ident);
            let actual = actual.as_slice();
            let expected: &[&'static Ident] = &[$(to_ident($occupied))*];
            panic!("Expected occupied node to be {expected:?} but was {actual:?}");
        }

        let free = assert_free!(i $(, $free)*);
        let list = assert_list!(i $(, $node)*);

        let expected_bytes = (0usize $(+ (*i.header($region)).capacity())*);

        assert_eq!(i.bytes(), expected_bytes, "The number of bytes allocated should match");
        assert_eq!(i.headers(), free.len() + list.len(), "The number of headers should match");

        let mut forward = HashMap::new();
        let mut backward = HashMap::new();

        for pair in list.windows(2) {
            forward.insert(pair[0], pair[1]);
            backward.insert(pair[1], pair[0]);
        }

        for pair in free.windows(2) {
            assert!(forward.insert(pair[0], pair[1]).is_none());
        }

        $(
            assert_eq! {
                *i.header($region),
                Header {
                    range: Range::new(unsafe { i.full.start.add($start)..i.full.start.add($start + $cap) }),
                    next: forward.get(&$region).copied(),
                    prev: backward.get(&$region).copied(),
                },
                "Comparing region `{}`", stringify!($region)
            };
        )*

        let mut unused = BTreeSet::new();

        $(unused.insert($region);)*
        $(unused.remove(&$node);)*

        let _ = &mut unused;

        for node in unused {
            assert_eq! {
                *i.header(node),
                Header {
                    range: i.full.head(),
                    next: forward.get(&node).copied(),
                    prev: backward.get(&node).copied(),
                },
                "Expected region {:?} to be free", node
            };
        }
    }};
}

#[test]
fn grow_last() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let a = Vec::<u8, _>::new_in(&alloc);

    let mut b = Vec::<u8, _>::new_in(&alloc);
    _ = b.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
    _ = b.extend_from_slice(&[7, 8]);

    assert_structure! {
        alloc, occupied[], free[], list[A, B],
        A => { 0, 0, 0 },
        B => { 0, 8, 8 },
    };

    _ = b.extend_from_slice(&[9, 10]);

    assert_structure! {
        alloc, occupied[], free[], list[A, B],
        A => { 0, 0, 0 },
        B => { 0, 10, 10 },
    };

    drop(a);
    drop(b);

    assert_structure! {
        alloc, occupied[], free[A, B], list[]
    };
}

#[test]
fn realloc() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    _ = a.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(a.raw().region, Some(A));

    let mut b = Vec::<u8, _>::new_in(&alloc);
    _ = b.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(b.raw().region, Some(B));

    let mut c = Vec::<u8, _>::new_in(&alloc);
    _ = c.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(c.raw().region, Some(C));

    assert_eq!(a.raw().region, Some(A));
    assert_eq!(b.raw().region, Some(B));
    assert_eq!(c.raw().region, Some(C));

    assert_structure! {
        alloc, occupied[], free[], list[A, B, C],
        A => { 0, 4, 4 },
        B => { 4, 4, 4 },
        C => { 8, 4, 4 },
    };

    drop(a);

    assert_structure! {
        alloc, occupied[A], free[], list[A, B, C],
        A => { 0, 0, 4 },
        B => { 4, 4, 4 },
        C => { 8, 4, 4 },
    };

    drop(b);

    assert_structure! {
        alloc, occupied[A], free[B], list[A, C],
        A => { 0, 0, 8 },
        C => { 8, 4, 4 },
    };

    let mut d = Vec::<u8, _>::new_in(&alloc);
    assert_eq!(d.raw().region, Some(A));

    assert_structure! {
        alloc, occupied[], free[B], list[A, C],
        A => { 0, 0, 8 },
        C => { 8, 4, 4 },
    };

    _ = d.extend_from_slice(&[1, 2]);
    assert_eq!(d.raw().region, Some(A));

    assert_structure! {
        alloc, occupied[], free[B], list[A, C],
        A => { 0, 2, 8 },
        C => { 8, 4, 4 },
    };

    _ = d.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
    assert_eq!(d.raw().region, Some(B));

    assert_structure! {
        alloc, occupied[A], free[], list[A, C, B],
        A => { 0, 0, 8 },
        B => { 12, 18, 18 },
        C => { 8, 4, 4 },
    };
}

/// Empty regions will be automatically relinked to the end of the slab once
/// they're being written to.
#[test]
fn grow_empty_moved() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    let b = Vec::<u8, _>::new_in(&alloc);
    let mut c = Vec::<u8, _>::new_in(&alloc);

    _ = c.extend_from_slice(&[0]);
    _ = a.extend_from_slice(&[1, 2, 3, 4]);

    assert_structure! {
        alloc, occupied[], free[], list[B, C, A],
        A => { 1, 4, 4 },
        B => { 0, 0, 0 },
        C => { 0, 1, 1 },
    };

    drop(c);

    assert_structure! {
        alloc, occupied[], free[C], list[B, A],
        A => { 1, 4, 4 },
        B => { 0, 0, 1 },
        C => { 0, 0, 0 },
    };

    drop(b);

    assert_structure! {
        alloc, occupied[B], free[C], list[B, A],
        A => { 1, 4, 4 },
        B => { 0, 0, 1 },
        C => { 0, 0, 0 },
    };

    drop(a);

    assert_structure! {
        alloc, occupied[], free[B, A, C], list[],
        A => { 0, 0, 0 },
        B => { 0, 0, 0 },
        C => { 0, 0, 0 },
    };
}

/// Ensure that we support write buffer optimizations which allows for zero-copy
/// merging of buffers.
#[test]
fn extend() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    let mut b = Vec::<u8, _>::new_in(&alloc);

    _ = a.extend_from_slice(&[1, 2]);
    _ = b.extend_from_slice(&[1, 2, 3, 4]);

    assert_structure! {
        alloc, occupied[], free[], list[A, B],
        A => { 0, 2, 2 },
        B => { 2, 4, 4 },
    };

    _ = a.extend(b);

    assert_structure! {
        alloc, occupied[], free[B], list[A],
        A => { 0, 6, 6 },
        B => { 0, 0, 0 },
    };
}

/// Ensure that we support write buffer optimizations which allows for zero-copy
/// merging of buffers.
#[test]
fn extend_middle() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    let mut b = Vec::<u8, _>::new_in(&alloc);
    let mut c = Vec::<u8, _>::new_in(&alloc);

    _ = a.extend_from_slice(&[1, 2]);
    _ = b.extend_from_slice(&[1, 2, 3, 4]);
    _ = c.extend_from_slice(&[1, 2, 3, 4]);

    assert_structure! {
        alloc, occupied[], free[], list[A, B, C],
        A => { 0, 2, 2 },
        B => { 2, 4, 4 },
        C => { 6, 4, 4 },
    };

    _ = a.extend(b);

    assert_structure! {
        alloc, occupied[], free[B], list[A, C],
        A => { 0, 6, 6 },
        B => { 0, 0, 0 },
        C => { 6, 4, 4 },
    };
}

/// Ensure that we support write buffer optimizations which allows for zero-copy
/// merging of buffers.
#[test]
fn extend_gap() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    let mut b = Vec::<u8, _>::new_in(&alloc);
    let mut c = Vec::<u8, _>::new_in(&alloc);

    _ = a.extend_from_slice(&[1, 2]);
    _ = b.extend_from_slice(&[7, 8, 9, 10]);
    _ = c.extend_from_slice(&[3, 4, 5, 6]);

    assert_structure! {
        alloc, occupied[], free[], list[A, B, C],
        A => { 0, 2, 2 },
        B => { 2, 4, 4 },
        C => { 6, 4, 4 },
    };

    drop(b);
    _ = a.extend(c);

    assert_structure! {
        alloc, occupied[], free[C, B], list[A],
        A => { 0, 6, 10 },
        B => { 0, 0, 0 },
        C => { 0, 0, 0 },
    };

    assert_eq!(a.as_slice(), &[1, 2, 3, 4, 5, 6]);
}

/// Hold onto a slice while we grow another buffer to make sure MIRI doesn't get
/// unhappy about it.
#[test]
fn test_overlapping_slice_miri() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    _ = a.extend_from_slice(&[1, 2, 3, 4]);
    let a_slice = a.as_slice();

    let mut b = Vec::<u8, _>::new_in(&alloc);
    _ = b.extend_from_slice(&[5, 6, 7, 8]);
    let b_slice = b.as_slice();

    assert_eq!(a_slice, &[1, 2, 3, 4]);
    assert_eq!(b_slice, &[5, 6, 7, 8]);
}

/// Test when we have a prior allocation that has been freed and we can grow into it.
#[test]
fn grow_into_preceeding() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    _ = a.extend_from_slice(&[0]);

    let mut b = Vec::<u8, _>::new_in(&alloc);
    _ = b.extend_from_slice(&[1]);

    let mut c = Vec::<u8, _>::new_in(&alloc);
    _ = c.extend_from_slice(&[2]);

    let mut d = Vec::<u8, _>::new_in(&alloc);
    _ = d.extend_from_slice(&[3]);

    drop(a);

    assert_structure! {
        alloc, occupied[A], free[], list[A, B, C, D],
        A => { 0, 0, 1 },
        B => { 1, 1, 1 },
        C => { 2, 1, 1 },
        D => { 3, 1, 1 },
    };

    _ = b.extend_from_slice(&[2]);

    assert_structure! {
        alloc, occupied[], free[B], list[A, C, D],
        A => { 0, 2, 2 },
        C => { 2, 1, 1 },
        D => { 3, 1, 1 },
    };
}

/// Test when we have a prior allocation that has been freed and we can grow into it.
#[test]
fn flip_flop() {
    let mut buf = ArrayBuffer::new();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    let mut b = Vec::<u8, _>::new_in(&alloc);

    _ = a.extend_from_slice(&[0]);
    _ = b.extend_from_slice(&[0]);

    assert_structure! {
        alloc, occupied[], free[], list[A, B],
        A => { 0, 1, 1 },
        B => { 1, 1, 1 },
    };

    _ = a.extend_from_slice(&[1]);
    assert_eq!(a.raw().region, Some(C));

    assert_structure! {
        alloc, occupied[A], free[], list[A, B, C],
        A => { 0, 0, 1 },
        B => { 1, 1, 1 },
        C => { 2, 2, 2 },
    };

    _ = b.extend_from_slice(&[1]);
    assert_eq!(b.raw().region, Some(A));

    assert_structure! {
        alloc, occupied[], free[B], list[A, C],
        A => { 0, 2, 2 },
        C => { 2, 2, 2 },
    };

    _ = a.extend_from_slice(&[2]);
    assert_eq!(a.raw().region, Some(C));

    assert_structure! {
        alloc, occupied[], free[B], list[A, C],
        A => { 0, 2, 2 },
        C => { 2, 3, 3 },
    };

    _ = b.extend_from_slice(&[2]);
    assert_eq!(b.raw().region, Some(B));

    assert_structure! {
        alloc, occupied[A], free[], list[A, C, B],
        A => { 0, 0, 2 },
        C => { 2, 3, 3 },
        B => { 5, 3, 3 },
    };

    _ = a.extend_from_slice(&[3]);
    assert_eq!(a.raw().region, Some(A));

    assert_structure! {
        alloc, occupied[], free[C], list[A, B],
        A => { 0, 4, 5 },
        B => { 5, 3, 3 },
    };

    _ = b.extend_from_slice(&[3]);
    assert_eq!(b.raw().region, Some(B));

    assert_structure! {
        alloc, occupied[], free[C], list[A, B],
        A => { 0, 4, 5 },
        B => { 5, 4, 4 },
    };

    assert_eq!(a.as_slice(), &[0, 1, 2, 3]);
    assert_eq!(b.as_slice(), &[0, 1, 2, 3]);
}

/// Test when we have a prior allocation that has been freed and we can grow into it.
#[test]
fn limits() {
    let mut buf = ArrayBuffer::<8>::with_size();
    let alloc = Slice::new(&mut buf);
    assert!(alloc.alloc_empty::<u8>().region.is_none());

    let mut buf = ArrayBuffer::<32>::with_size();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    assert!(a.extend_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7]).is_ok());

    assert_structure! {
        alloc, occupied[], free[], list[A],
        A => { 0, 8, 8 },
    };

    assert!(a.extend_from_slice(&[0]).is_err());
}

/// A sized allocation must leave room for the header describing it, otherwise
/// the header ends up written inside of the region it describes.
#[test]
fn sized_allocation_leaves_room_for_header() {
    // The largest allocation which can fit alongside its own header.
    const LIMIT: usize = 128 - size_of::<Header>();

    macro_rules! test {
        ($n:expr) => {{
            let mut buf = ArrayBuffer::<128>::with_size();
            let alloc = Slice::new(&mut buf);

            let result = Box::new_in([0xAAu8; $n], &alloc);

            if $n <= LIMIT {
                let value = result.expect("allocation of {$n} bytes should fit");
                assert_eq!(value.as_ref(), &[0xAAu8; $n]);
                // The header is intact if the region can still be described.
                drop(value);
            } else {
                assert!(
                    result.is_err(),
                    "allocation of {} bytes must not fit in 128 bytes alongside a {} byte header",
                    $n,
                    size_of::<Header>()
                );
            }
        }};
    }

    test!(96);
    test!(100);
    test!(104);
    test!(105);
    test!(106);
    test!(112);
    test!(120);
    test!(127);
    test!(128);
}

/// Randomized stress test which checks that concurrently live allocations
/// never observe each other's data.
///
/// This is what caught a reused free-list header keeping its stale `next` link,
/// which corrupted the chain of allocated regions.
#[test]
fn stress() {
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

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn run(seed: u64, buf: &mut [MaybeUninit<u8>], gap: bool) {
        let buf_size = buf.len();
        let alloc = Slice::new(buf);
        let mut rng = Rng(seed);

        // An aligned first allocation leaves a gap in front of it.
        let mut first = gap
            .then(|| Box::new_in(Aligned([0xAA; 16]), &alloc).ok())
            .flatten();

        // Each allocation is paired with what it is expected to contain.
        let mut vecs: StdVec<(Vec<u8, &Slice<'_>>, StdVec<u8>)> = StdVec::new();

        for round in 0..300 {
            if let Some(first) = &first {
                assert_eq!(first.0, [0xAA; 16], "buf={buf_size} seed={seed}");
            }

            if round == 100 {
                first = None;
            }

            match rng.below(5) {
                0 if vecs.len() < 6 => {
                    vecs.push((Vec::new_in(&alloc), StdVec::new()));
                }
                1 | 3 if !vecs.is_empty() => {
                    let i = rng.below(vecs.len());
                    let n = rng.below(24);
                    let tag = (rng.next() & 0xFF) as u8;
                    let data = std::vec![tag; n];
                    let (v, model) = &mut vecs[i];

                    if v.extend_from_slice(&data).is_ok() {
                        model.extend_from_slice(&data);
                    }
                }
                2 if !vecs.is_empty() => {
                    let i = rng.below(vecs.len());
                    vecs.remove(i);
                }
                // Merge one allocation into another, exercising `try_merge`.
                _ if vecs.len() >= 2 => {
                    let i = rng.below(vecs.len());
                    let mut j = rng.below(vecs.len());

                    if i == j {
                        j = (j + 1) % vecs.len();
                    }

                    let (src, src_model) = vecs.remove(j);
                    let dst = if j < i { i - 1 } else { i };
                    let (dst, dst_model) = &mut vecs[dst];

                    if dst.extend(src).is_ok() {
                        dst_model.extend_from_slice(&src_model);
                    }
                }
                _ => {}
            }

            for (n, (v, model)) in vecs.iter().enumerate() {
                assert_eq!(
                    v.as_slice(),
                    &model[..],
                    "buf={buf_size} seed={seed} vec={n}"
                );
            }
        }
    }

    // NB: Miri is too slow to go through every seed.
    let seeds = if cfg!(miri) { 4u64 } else { 200 };

    for buf_size in [64usize, 96, 128, 192, 256, 1024] {
        for seed in 1..seeds {
            let seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut buf = std::vec![MaybeUninit::<u8>::uninit(); buf_size];
            run(seed, &mut buf, false);

            let mut buf = std::vec![MaybeUninit::<u8>::uninit(); buf_size + 32];
            run(seed, misalign(&mut buf, 1, buf_size), true);
        }
    }
}

/// Empty regions all start at the same address, so an address alone does not
/// identify which region a buffer owns. Merging must not free a region which
/// belongs to some other live allocation.
#[test]
fn merge_does_not_free_the_wrong_region() {
    let mut buf = ArrayBuffer::<128>::with_size();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    let mut b = Vec::<u8, _>::new_in(&alloc);
    let mut c = Vec::<u8, _>::new_in(&alloc);
    let d = Vec::<u8, _>::new_in(&alloc);

    // `d` is not the region immediately following `a`, even though every empty
    // region starts at the same address.
    assert!(a.extend(d).is_ok());

    assert!(b.extend_from_slice(&[1, 2, 3, 4]).is_ok());
    assert!(c.extend_from_slice(&[5, 6, 7, 8]).is_ok());
    assert!(a.extend_from_slice(&[9, 10]).is_ok());

    assert_eq!(a.as_slice(), &[9, 10]);
    assert_eq!(b.as_slice(), &[1, 2, 3, 4]);
    assert_eq!(c.as_slice(), &[5, 6, 7, 8]);
}

/// Reserving an amount which overflows the requested length must fail, rather
/// than wrapping around and reporting success without growing.
#[test]
fn reserve_overflow_fails() {
    let mut buf = ArrayBuffer::<128>::with_size();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u8, _>::new_in(&alloc);
    assert!(a.extend_from_slice(&[1, 2, 3, 4]).is_ok());
    let capacity = a.capacity();

    assert!(a.reserve(usize::MAX).is_err());
    assert!(a.reserve(usize::MAX - 1).is_err());
    assert_eq!(a.capacity(), capacity);
    assert_eq!(a.as_slice(), &[1, 2, 3, 4]);
}

/// The lengths given to an allocation come from safe code, so they must not be
/// trusted to be inside of its capacity.
#[test]
fn lengths_beyond_capacity_fail() {
    let mut buf = ArrayBuffer::<256>::with_size();
    let alloc = Slice::new(&mut buf);

    let mut a = Vec::<u16, _>::new_in(&alloc);
    a.extend_from_slice(&[1, 2, 3, 4]).unwrap();
    let mut b = Vec::<u16, _>::new_in(&alloc);
    b.extend_from_slice(&[5, 6]).unwrap();

    let (mut a, a_len) = a.into_raw_parts();
    let (mut b, b_len) = b.into_raw_parts();

    // The last allocation is grown in place, while others are moved.
    for len in [5, 4096, usize::MAX / 2 + 2, usize::MAX] {
        assert!(a.resize(len, 0).is_err(), "{len}");
        assert!(a.resize(len, 1).is_err(), "{len}");
        assert!(b.resize(len, 0).is_err(), "{len}");
        assert!(b.resize(len, 1).is_err(), "{len}");
    }

    for (this_len, other_len) in [
        (1, 4096),
        (1, b.capacity() + 1),
        (a.capacity() + 1, b_len),
        (1, usize::MAX / 2 + 2),
        (usize::MAX / 2 + 2, b_len),
        (usize::MAX, usize::MAX),
    ] {
        b = match a.try_merge(this_len, b, other_len) {
            Ok(()) => panic!("merged {this_len} and {other_len}"),
            Err(b) => b,
        };
    }

    assert!(a.try_merge(a_len, b, b_len).is_ok());
    // SAFETY: Both allocations were initialized up to their lengths.
    let a = unsafe { Vec::<u16, &Slice<'_>>::from_raw_parts(a, a_len + b_len) };
    assert_eq!(a.as_slice(), &[1, 2, 3, 4, 5, 6]);
}

/// The gap in front of a first allocation which is more aligned than the start
/// of the buffer must not take over the memory of what follows it.
#[test]
fn alignment_gap_is_reclaimed() {
    let rounds = if cfg!(miri) { 50 } else { 1000 };

    for offset in 0..16 {
        let mut buf = [MaybeUninit::<u8>::uninit(); 512 + 32];
        let alloc = Slice::new(misalign(&mut buf, offset, 512));

        for round in 0..rounds {
            let a = Box::new_in(Aligned([1; 16]), &alloc);
            let b = Box::new_in(2u8, &alloc);

            let (Ok(a), Ok(b)) = (a, b) else {
                panic!("out of memory in round {round} at offset {offset}");
            };

            assert_eq!(a.0, [1; 16]);
            assert_eq!(*b, 2);

            if round % 2 == 0 {
                drop(a);
                drop(b);
            } else {
                drop(b);
                drop(a);
            }

            assert_eq!(unsafe { (*alloc.internal.get()).bytes() }, 0);
        }
    }
}

/// The gap can be used by an allocation which fits in it.
#[test]
fn alignment_gap_is_used() {
    let mut buf = [MaybeUninit::<u8>::uninit(); 256 + 32];
    let alloc = Slice::new(misalign(&mut buf, 8, 256));

    let a = Box::new_in(Aligned([1; 16]), &alloc).unwrap();

    assert_structure! {
        alloc, occupied[A], free[], list[A, B],
        A => { 0, 0, 8 },
        B => { 8, 16, 16 },
    };

    let b = Box::new_in(2u64, &alloc).unwrap();

    assert_structure! {
        alloc, occupied[], free[], list[A, B],
        A => { 0, 8, 8 },
        B => { 8, 16, 16 },
    };

    assert_eq!(a.0, [1; 16]);
    assert_eq!(*b, 2);

    drop(a);
    drop(b);

    assert_structure! {
        alloc, occupied[], free[A, B], list[]
    };
}
