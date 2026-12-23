//! Traits of the containers and wrappers which are part of müsli.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use musli::alloc::{ArrayBuffer, Global, Slice, String, Vec};
use musli::compat::Packed;
use musli::{Allocator, Decode, Encode};

fn string<A>(alloc: A, value: &str) -> String<A>
where
    A: Allocator,
{
    let mut string = String::new_in(alloc);
    string.push_str(value).unwrap();
    string
}

fn vec<A>(alloc: A, values: &[u32]) -> Vec<u32, A>
where
    A: Allocator,
{
    let mut vec = Vec::new_in(alloc);
    vec.extend_from_slice(values).unwrap();
    vec
}

#[test]
fn hash() {
    let state = RandomState::new();

    assert_eq!(
        state.hash_one(string(Global::new(), "hello")),
        state.hash_one("hello")
    );

    assert_eq!(
        state.hash_one(vec(Global::new(), &[1, 2, 3])),
        state.hash_one(&[1u32, 2, 3][..])
    );
}

#[test]
fn map_keys() {
    let mut map = HashMap::new();
    map.insert(string(Global::new(), "a"), 1);
    map.insert(string(Global::new(), "b"), 2);
    assert_eq!(map.get("a"), Some(&1));
    assert_eq!(map.get("c"), None);

    let mut map = HashMap::new();
    map.insert(vec(Global::new(), &[1, 2]), 1);
    map.insert(vec(Global::new(), &[]), 2);
    assert_eq!(map.get(&[1, 2][..]), Some(&1));
    assert_eq!(map.get(&[1][..]), None);
}

#[test]
fn equality_across_allocators() {
    let mut buf = ArrayBuffer::<1024>::with_size();
    let alloc = Slice::new(&mut buf);

    assert!(string(Global::new(), "a") == string(&alloc, "a"));
    assert!(string(&alloc, "a") != string(Global::new(), "b"));
    assert!(vec(Global::new(), &[1]) == vec(&alloc, &[1]));
}

#[test]
fn packed() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Encode, Decode)]
    struct Struct {
        packed: Packed<(u8, u32)>,
    }

    let a = Struct {
        packed: Packed((1, 2)),
    };

    let b = a;
    assert_eq!(a, b);
    assert!(
        a < Struct {
            packed: Packed((1, 3))
        }
    );
    assert_eq!(format!("{:?}", a.packed), "Packed((1, 2))");

    musli::macros::assert_roundtrip_eq! {
        full,
        a,
        json = r#"{"packed":[1,2]}"#
    };
}
