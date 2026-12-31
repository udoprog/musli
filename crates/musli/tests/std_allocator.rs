//! Tests for using allocators which implement the standard `Allocator` trait.

#![allow(clippy::incompatible_msrv)]

use std::alloc::{AllocError as StdAllocError, Allocator, Layout, System};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;

use anyhow::Result;
use musli::alloc::{AllocError, Box, Global, Std, String, Vec};
use musli::value::Value;
use musli::{Decode, Encode, context};

/// An allocator with a limited amount of memory, which checks that it is used
/// correctly. It is neither `Copy` nor `Clone`.
struct Limited {
    remaining: Cell<usize>,
    live: RefCell<HashMap<NonNull<u8>, Layout>>,
    allocated: Cell<usize>,
}

impl Limited {
    fn new(limit: usize) -> Self {
        Self {
            remaining: Cell::new(limit),
            live: RefCell::new(HashMap::new()),
            allocated: Cell::new(0),
        }
    }
}

impl Drop for Limited {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert!(self.live.get_mut().is_empty(), "memory was leaked");
        }
    }
}

// SAFETY: This defers to the system allocator, which every region is allocated
// and freed by.
unsafe impl Allocator for Limited {
    fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, StdAllocError> {
        assert_ne!(layout.size(), 0, "zero-sized allocation");

        let Some(remaining) = self.remaining.get().checked_sub(layout.size()) else {
            return Err(StdAllocError);
        };

        let data = System.allocate(layout)?;
        self.remaining.set(remaining);
        self.allocated.set(self.allocated.get() + 1);
        self.live.borrow_mut().insert(data.cast(), layout);
        Ok(data)
    }

    unsafe fn deallocate(&self, ptr: NonNull<u8>, layout: Layout) {
        let actual = self.live.borrow_mut().remove(&ptr);
        assert_eq!(actual, Some(layout), "freed with the wrong layout");
        self.remaining.set(self.remaining.get() + layout.size());
        unsafe { System.deallocate(ptr, layout) }
    }
}

#[test]
fn grow() -> Result<()> {
    let limited = Limited::new(4096);
    let alloc = Std::new(&limited);

    let mut a = Vec::new_in(alloc);
    let mut b = Vec::new_in(alloc);
    assert_eq!(limited.allocated.get(), 0);

    for n in 0..100u32 {
        a.push(n)?;
        b.push(n + 100)?;
    }

    a.extend(b)?;
    assert!(a.iter().copied().eq(0..200));
    Ok(())
}

#[test]
fn grow_system() -> Result<()> {
    let mut a = Vec::new_in(Std::new(System));

    for n in 0..100u32 {
        a.push(n)?;
    }

    assert!(a.iter().copied().eq(0..100));
    Ok(())
}

#[test]
fn boxed_size() -> Result<()> {
    let limited = Limited::new(1024);
    let a = Box::new_in([1u8; 1024], Std::new(&limited))?;
    assert_eq!(limited.remaining.get(), 0);
    assert_eq!(*a, [1; 1024]);
    Ok(())
}

#[test]
fn alignment() -> Result<()> {
    #[derive(Debug, Clone, Copy, PartialEq)]
    #[repr(align(64))]
    struct Aligned(u8);

    let limited = Limited::new(4096);
    let alloc = Std::new(&limited);

    let mut a = Vec::new_in(alloc);

    for n in 0..10 {
        a.push(Aligned(n))?;
        assert!(a.as_slice().as_ptr().is_aligned());
    }

    assert!(a.iter().copied().eq((0..10).map(Aligned)));

    let b = Box::new_in(Aligned(42), alloc)?;
    assert_eq!(*b, Aligned(42));
    Ok(())
}

#[test]
fn zero_sized() -> Result<()> {
    struct Count<'a>(&'a Cell<usize>);

    impl Drop for Count<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Empty;

    let limited = Limited::new(0);
    let alloc = Std::new(&limited);

    let mut a = Vec::new_in(alloc);
    let mut b = Vec::new_in(alloc);

    for _ in 0..10 {
        a.push(Empty)?;
        b.push(Empty)?;
    }

    a.extend(b)?;
    assert_eq!(a.len(), 20);
    assert_eq!(Std::into_std_vec(a), [Empty; 20]);

    let count = Cell::new(0);
    drop(Box::new_in(Count(&count), Std::new(System))?);
    assert_eq!(count.get(), 1);
    Ok(())
}

#[test]
fn elements_are_dropped() -> Result<()> {
    let limited = Limited::new(4096);
    let alloc = Std::new(&limited);
    let value = Rc::new(());

    let mut a = Vec::new_in(alloc);

    for _ in 0..10 {
        a.push(value.clone())?;
    }

    let b = Box::new_in(value.clone(), alloc)?;
    assert_eq!(Rc::strong_count(&value), 12);

    drop(b);
    assert_eq!(Rc::strong_count(&value), 11);
    drop(Std::into_std_vec(a));
    assert_eq!(Rc::strong_count(&value), 1);
    Ok(())
}

#[test]
fn out_of_memory() -> Result<()> {
    let limited = Limited::new(20);
    let alloc = Std::new(&limited);

    // There is not enough room to double the first allocation of 8 bytes while
    // it is being moved, but there is for the 9 bytes which are needed.
    let mut a = Vec::new_in(alloc);
    a.extend_from_slice(&[1u8; 8])?;
    a.push(2)?;
    assert_eq!(a.capacity(), 9);

    // What is already there is kept when running out of memory.
    assert_eq!(a.extend_from_slice(&[3; 100]), Err(AllocError::new()));
    assert_eq!(a.as_slice(), [1, 1, 1, 1, 1, 1, 1, 1, 2]);

    let value = Rc::new([0u8; 32]);
    let limited = Limited::new(0);
    assert!(Box::new_in(value.clone(), Std::new(&limited)).is_err());
    assert_eq!(Rc::strong_count(&value), 1);
    Ok(())
}

#[test]
fn too_large() -> Result<()> {
    let limited = Limited::new(4096);
    let mut a = Vec::new_in(Std::new(&limited));
    a.push(1u32)?;

    assert_eq!(a.reserve(usize::MAX), Err(AllocError::new()));
    assert_eq!(a.reserve(usize::MAX / 2), Err(AllocError::new()));
    assert_eq!(a.reserve(isize::MAX as usize / 4), Err(AllocError::new()));
    assert_eq!(a.as_slice(), [1]);
    Ok(())
}

#[test]
fn into_std_vec() -> Result<()> {
    let limited = Limited::new(4096);
    let alloc = Std::new(&limited);

    let mut a = Vec::new_in(alloc);
    a.extend_from_slice(&[1u32, 2, 3])?;

    let ptr = a.as_slice().as_ptr();
    let mut a: std::vec::Vec<u32, &Limited> = Std::into_std_vec(a);
    assert_eq!(a.as_ptr(), ptr);

    a.extend(4..100);
    assert!(a.iter().copied().eq(1..100));
    a.shrink_to_fit();

    let empty: std::vec::Vec<u32, &Limited> = Std::into_std_vec(Vec::new_in(alloc));
    assert!(empty.is_empty());
    Ok(())
}

#[test]
fn trait_object() -> Result<()> {
    let limited = Limited::new(4096);
    let alloc: &dyn Allocator = &limited;

    let mut a = String::new_in(Std::new(alloc));
    a.push_str("Hello")?;
    a.push_str(" World")?;
    assert_eq!(a.as_str(), "Hello World");
    Ok(())
}

#[test]
fn thread_safety() {
    fn assert_send_sync<T: Send + Sync>() {}

    assert_send_sync::<Vec<u32, Std<System>>>();
    assert_send_sync::<Vec<u32, Std<&System>>>();
}

#[derive(Encode, Decode)]
struct Struct<A>
where
    A: musli::Allocator,
{
    name: String<A>,
    values: Vec<u32, A>,
    value: Value<A>,
    global: String<Global>,
}

#[test]
fn decode() -> Result<()> {
    let limited = Limited::new(1 << 16);
    let alloc = Std::new(&limited);

    macro_rules! test {
        ($($format:ident),*) => {$({
            let cx = context::new_in(alloc);
            let encoding = musli::$format::Encoding::new();

            let mut expected = Struct {
                name: String::new_in(alloc),
                values: Vec::new_in(alloc),
                value: Value::from(true),
                global: String::from(std::string::String::from("global")),
            };

            expected.name.push_str("a \"quoted\" name")?;
            expected.values.extend_from_slice(&[1, 2, 3, 4, 5])?;

            let data = encoding.to_vec_with(&cx, &expected)?;
            let before = limited.allocated.get();
            let actual: Struct<Std<&Limited>> = encoding.from_slice_with(&cx, &data)?;
            assert_eq!(actual.name, expected.name);
            assert_eq!(actual.values, expected.values);
            assert_eq!(actual.value, expected.value);
            assert_eq!(actual.global, expected.global);
            assert!(limited.allocated.get() > before);
        })*};
    }

    test!(descriptive, json);
    Ok(())
}

#[test]
fn decode_out_of_memory() -> Result<()> {
    let data = musli::storage::to_vec(&[1u32; 100])?;

    let limited = Limited::new(64);
    let cx = context::new_in(Std::new(&limited));
    let result: Result<Vec<u32, Std<&Limited>>, _> =
        musli::storage::Encoding::new().from_slice_with(&cx, &data);
    assert!(result.is_err());
    Ok(())
}
