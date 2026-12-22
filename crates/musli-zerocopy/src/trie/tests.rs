use core::fmt::Write;
use core::mem::size_of;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use anyhow::Result;

use crate::error::ErrorKind;
use crate::slice::Packed;
use crate::{Buf, ByteOrder, DefaultEndian, Error, OwnedBuf, Ref, ZeroCopy};

use super::{Builder, DefaultFlavor, Flavor, LinksRef, NodeRef, TrieRef, store};

#[test]
fn regular_trie() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();

    let mut trie = Builder::new();

    let key = buf.store_unsized("work")?;
    trie.insert(&buf, key, 1)?;
    let key = buf.store_unsized("worker")?;
    trie.insert(&buf, key, 2)?;
    let key = buf.store_unsized("workers")?;
    trie.insert(&buf, key, 3)?;
    let key = buf.store_unsized("working")?;
    trie.insert(&buf, key, 4)?;
    let key = buf.store_unsized("working")?;
    trie.insert(&buf, key, 5)?;
    let key = buf.store_unsized("working man")?;
    trie.insert(&buf, key, 6)?;

    let trie = trie.build(&mut buf)?;

    assert_eq!(trie.get(&buf, "aard")?, None);
    assert_eq!(trie.get(&buf, "worker")?, Some(&[2][..]));
    assert_eq!(trie.get(&buf, "working")?, Some(&[4, 5][..]));
    Ok(())
}

#[test]
fn disorederly_trie() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();

    let mut trie = Builder::new();

    let key = buf.store_unsized("working")?;
    trie.insert(&buf, key, 4)?;
    let key = buf.store_unsized("working man")?;
    trie.insert(&buf, key, 6)?;
    let key = buf.store_unsized("work")?;
    trie.insert(&buf, key, 1)?;
    let key = buf.store_unsized("worker")?;
    trie.insert(&buf, key, 2)?;
    let key = buf.store_unsized("workers")?;
    trie.insert(&buf, key, 3)?;
    let key = buf.store_unsized("working")?;
    trie.insert(&buf, key, 5)?;

    let trie = trie.build(&mut buf)?;

    assert_eq!(trie.get(&buf, "aard")?, None);
    assert_eq!(trie.get(&buf, "worker")?, Some(&[2][..]));
    assert_eq!(trie.get(&buf, "working")?, Some(&[4, 5][..]));
    Ok(())
}

#[test]
fn trie_problem() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    let a = buf.store_unsized("食べなかった")?;
    let b = buf.store_unsized("食べない")?;

    let mut trie = Builder::new();

    trie.insert(&buf, b, 2)?;
    trie.insert(&buf, a, 1)?;

    let trie = trie.build(&mut buf)?;

    assert_eq!(trie.get(&buf, "食べなかった")?, Some(&[1][..]));
    assert_eq!(trie.get(&buf, "食べない")?, Some(&[2][..]));
    Ok(())
}

#[test]
fn trie_prefix() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();

    let values = [
        (buf.store_unsized("work")?, 1),
        (buf.store_unsized("worker")?, 2),
        (buf.store_unsized("workers")?, 3),
        (buf.store_unsized("working")?, 4),
        (buf.store_unsized("working")?, 5),
        (buf.store_unsized("working man")?, 6),
        (buf.store_unsized("run")?, 7),
        (buf.store_unsized("running")?, 8),
    ];

    let trie = store(&mut buf, values)?;

    let values = trie
        .values_in(&buf, "workin")
        .collect::<Result<Vec<_>, _>>()?;
    assert!(values.into_iter().copied().eq([4, 5, 6]));

    let values = trie.values_in(&buf, "wor").collect::<Result<Vec<_>, _>>()?;
    assert!(values.into_iter().copied().eq([1, 2, 3, 4, 5, 6]));

    let values = trie
        .values_in(&buf, "runn")
        .collect::<Result<Vec<_>, _>>()?;
    assert!(values.into_iter().copied().eq([8]));

    let values = trie
        .values_in(&buf, "asdf")
        .collect::<Result<Vec<_>, _>>()?;
    assert!(values.is_empty());
    Ok(())
}

#[test]
fn entries() -> Result<()> {
    use std::str::from_utf8;

    // Helper to convert output to utf-8.
    fn to_utf8<'buf, E>(result: Result<(&'buf [u8], &'buf i32), E>) -> Result<(&'buf str, i32)>
    where
        anyhow::Error: From<E>,
    {
        let (k, v) = result?;
        Ok((from_utf8(k)?, *v))
    }

    let mut buf = OwnedBuf::new();

    let values = [
        (buf.store_unsized("work")?, 1),
        (buf.store_unsized("worker")?, 2),
        (buf.store_unsized("workers")?, 3),
        (buf.store_unsized("working")?, 4),
        (buf.store_unsized("working")?, 5),
        (buf.store_unsized("working man")?, 6),
        (buf.store_unsized("run")?, 7),
        (buf.store_unsized("running")?, 8),
    ];

    let trie = store(&mut buf, values)?;

    let values = trie
        .iter_in(&buf, "workin")
        .map(to_utf8)
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(values, [("working", 4), ("working", 5), ("working man", 6)]);

    let values = trie
        .iter_in(&buf, "wor")
        .map(to_utf8)
        .collect::<Result<Vec<_>>>()?;

    assert_eq!(
        values,
        [
            ("work", 1),
            ("worker", 2),
            ("workers", 3),
            ("working", 4),
            ("working", 5),
            ("working man", 6),
        ]
    );

    let values = trie
        .iter_in(&buf, "runn")
        .map(to_utf8)
        .collect::<Result<Vec<_>>>()?;

    assert_eq!(values, [("running", 8),]);
    Ok(())
}

/// Every string of `a` and `b` which is at most `max` long.
fn strings(max: u32) -> Vec<Vec<u8>> {
    let mut strings = Vec::new();

    for len in 0..=max {
        for bits in 0..1u32 << len {
            strings.push(
                (0..len)
                    .map(|n| b"ab"[(bits >> n & 1) as usize])
                    .collect::<Vec<u8>>(),
            );
        }
    }

    strings
}

/// Build a trie by inserting `keys` in order, and test that every way of reading
/// it agrees with a model where the value of each key is its index.
fn assert_model<F>(keys: &[&[u8]], queries: &[Vec<u8>]) -> Result<(), Error>
where
    F: Flavor,
{
    let mut buf = OwnedBuf::new();
    let mut builder = Builder::<u32, F>::with_flavor();
    let mut model = BTreeMap::<&[u8], Vec<u32>>::new();

    for (value, &key) in (0u32..).zip(keys) {
        let string = buf.store_slice(key)?;
        builder.insert(&buf, string, value)?;
        model.entry(key).or_default().push(value);
    }

    let trie = builder.build(&mut buf)?;

    for query in queries {
        let query = &query[..];

        assert_eq!(
            trie.get(&buf, query)?,
            model.get(query).map(Vec::as_slice),
            "get {query:?} from {keys:?}"
        );

        let expected = model
            .iter()
            .filter(|(key, _)| key.starts_with(query))
            .flat_map(|(key, values)| values.iter().map(move |value| (*key, value)))
            .collect::<Vec<_>>();

        let expected_values = expected.iter().map(|(_, value)| *value).collect::<Vec<_>>();

        macro_rules! assert_entries {
            ($expected:expr, $iter:expr) => {{
                let actual = $iter.collect::<Result<Vec<_>, _>>()?;
                assert_eq!(actual, $expected, "{query:?} from {keys:?}");
            }};
        }

        assert_entries!(expected, trie.iter_in(&buf, query));
        assert_entries!(expected, trie.iter_in_fixed::<8, _>(&buf, query));
        assert_entries!(expected_values, trie.values_in(&buf, query));
        assert_entries!(expected_values, trie.values_in_fixed::<8, _>(&buf, query));

        if query.is_empty() {
            assert_entries!(expected, trie.iter(&buf));
            assert_entries!(expected, trie.iter_fixed::<8>(&buf));
            assert_entries!(expected_values, trie.values(&buf));
            assert_entries!(expected_values, trie.values_fixed::<8>(&buf));
        }
    }

    Ok(())
}

struct PackedFlavor;

impl Flavor for PackedFlavor {
    type String<E>
        = Packed<[u8], E, u32, u8>
    where
        E: ByteOrder;

    type Values<T, E>
        = Packed<[T], E, u32, u16>
    where
        T: ZeroCopy,
        E: ByteOrder;

    type Children<T, E>
        = Packed<[T], E, u32, u8>
    where
        T: ZeroCopy,
        E: ByteOrder;
}

#[test]
fn every_insertion_order() -> Result<(), Error> {
    let keys = strings(3);
    let queries = strings(4);

    // Only sample a few of the tries under Miri, since it's slow.
    let step = if cfg!(miri) { 311 } else { 1 };
    let mut n = 0;

    for a in &keys {
        for b in &keys {
            for c in &keys {
                if a == b || b == c || a == c {
                    continue;
                }

                n += 1;

                if n % step != 0 {
                    continue;
                }

                // Insert the first key again to have a key with many values.
                let keys = [&a[..], &b[..], &c[..], &a[..]];
                assert_model::<DefaultFlavor>(&keys, &queries)?;
                assert_model::<PackedFlavor>(&keys, &queries)?;
            }
        }
    }

    assert_eq!(n, 2730);
    Ok(())
}

#[test]
fn all_strings() -> Result<(), Error> {
    let keys = strings(if cfg!(miri) { 2 } else { 5 });
    let queries = strings(if cfg!(miri) { 3 } else { 6 });

    let mut order = keys.iter().map(Vec::as_slice).collect::<Vec<_>>();
    assert_model::<DefaultFlavor>(&order, &queries)?;
    order.reverse();
    assert_model::<DefaultFlavor>(&order, &queries)?;
    order.sort();
    assert_model::<DefaultFlavor>(&order, &queries)?;
    order.reverse();
    assert_model::<DefaultFlavor>(&order, &queries)?;
    Ok(())
}

#[test]
fn partly_matched_node() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    let a = buf.store_unsized("working")?;
    let b = buf.store_unsized("workingx")?;
    let trie = store(&mut buf, [(a, 1), (b, 2)])?;

    assert_eq!(trie.get(&buf, "workx")?, None);
    assert_eq!(trie.get(&buf, "work")?, None);
    assert_eq!(trie.get(&buf, "workingx")?, Some(&[2][..]));
    assert!(trie.iter_in(&buf, "workx").next().is_none());
    Ok(())
}

#[test]
fn insert_prefix_of_existing() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    let a = buf.store_unsized("working")?;
    let b = buf.store_unsized("work")?;
    let c = buf.store_unsized("workz")?;
    let trie = store(&mut buf, [(a, 1), (b, 2), (c, 3)])?;

    assert_eq!(trie.get(&buf, "work")?, Some(&[2][..]));
    assert_eq!(trie.get(&buf, "working")?, Some(&[1][..]));
    assert_eq!(trie.get(&buf, "workz")?, Some(&[3][..]));

    let values = trie
        .values_in(&buf, "work")
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(values, [&2, &1, &3]);
    Ok(())
}

type Node = NodeRef<u32, DefaultEndian, DefaultFlavor>;

/// Construct a node with the given string and children, but no values.
fn node(string: (u32, usize), children: Ref<[Node]>) -> Node {
    NodeRef {
        string: Ref::with_metadata(string.0, string.1),
        links: links(children),
    }
}

fn links(children: Ref<[Node]>) -> LinksRef<u32, DefaultEndian, DefaultFlavor> {
    LinksRef {
        values: Ref::with_metadata(0u32, 0),
        children,
    }
}

/// Test that every way of visiting all of the trie gives the expected error, and
/// that the iterators end.
fn assert_malformed(trie: &TrieRef<u32>, buf: &Buf, expected: fn() -> ErrorKind) {
    macro_rules! test {
        ($iter:expr) => {{
            let error = $iter.find_map(Result::err).expect("expected an error");
            assert_eq!(error, Error::new(expected()));
            assert!($iter.count() <= buf.len());
        }};
    }

    test!(trie.iter(buf));
    test!(trie.iter_fixed::<64>(buf));
    test!(trie.iter_in(buf, ""));
    test!(trie.iter_in_fixed::<64, _>(buf, ""));
    test!(trie.values(buf));
    test!(trie.values_fixed::<64>(buf));
    test!(trie.values_in(buf, ""));
    test!(trie.values_in_fixed::<64, _>(buf, ""));

    let mut out = String::new();
    assert!(write!(out, "{:?}", trie.debug(buf)).is_err());
    assert!(write!(out, "{:?}", trie.debug_fixed::<64>(buf)).is_err());
}

#[test]
fn cycle_of_empty_nodes() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();

    // A node at 0 with an empty string, no values and itself as its only child,
    // followed by the root at 24 which refers to it.
    for value in [0u32, 0, 0, 0, 0, 1, 0, 0, 0, 1] {
        buf.store(&value.to_le())?;
    }

    let trie = *buf.load(Ref::<TrieRef<u32>>::new(24u32))?;
    assert_malformed(&trie, &buf, || ErrorKind::TrieEmptyNode);

    let expected = Error::new(ErrorKind::TrieEmptyNode);
    assert_eq!(trie.get(&buf, "a"), Err(expected));
    assert!(trie.iter_in(&buf, "a").any(|result| result.is_err()));
    Ok(())
}

#[test]
fn misplaced_empty_nodes() -> Result<(), Error> {
    let mut buf = OwnedBuf::new();
    buf.extend_from_slice(b"aaaa")?;

    let none = Ref::with_metadata(0u32, 0);

    // More than one empty node in the root.
    let children = buf.store_slice(&[node((0, 0), none), node((0, 0), none)])?;
    let trie = TrieRef {
        links: links(children),
    };
    assert_malformed(&trie, &buf, || ErrorKind::TrieEmptyNode);

    // An empty node below another node.
    let children = buf.store_slice(&[node((1, 0), none)])?;
    let children = buf.store_slice(&[node((0, 1), children)])?;
    let trie = TrieRef {
        links: links(children),
    };
    assert_malformed(&trie, &buf, || ErrorKind::TrieEmptyNode);
    assert!(trie.get(&buf, "aa").is_err());
    Ok(())
}

#[test]
fn shared_nodes() -> Result<(), Error> {
    const DEPTH: u32 = 40;

    let mut buf = OwnedBuf::new();
    buf.extend_from_slice(&[b'a'; DEPTH as usize])?;

    let mut children = Ref::with_metadata(0u32, 0);

    // Each level has two nodes with the same children, so there are 2^40 paths
    // through the trie.
    for offset in (0..DEPTH).rev() {
        let node = || node((offset, 1), children);
        children = buf.store_slice(&[node(), node()])?;
    }

    let trie = TrieRef {
        links: links(children),
    };

    let max = buf.len() / size_of::<Node>();
    assert!(trie.iter(&buf).count() <= max);

    let error = trie.iter(&buf).find_map(Result::err);
    assert_eq!(error, Some(Error::new(ErrorKind::TrieNodeOverflow { max })));
    assert_eq!(trie.get(&buf, "b")?, None);
    Ok(())
}
