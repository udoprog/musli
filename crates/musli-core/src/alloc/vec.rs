use core::borrow::Borrow;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;
use core::mem::ManuallyDrop;
use core::ops::{Deref, DerefMut};
use core::ptr;
use core::slice;

use crate::de::{DecodeBytes, UnsizedVisitor};
use crate::en::EncodeBytes;
use crate::{Context, Decoder, Encoder};

use super::{Alloc, AllocError, Allocator, FromAllocator, GlobalAllocator};

/// A Müsli-allocated contiguous growable array type, written as `Vec<T>`, short
/// for 'vector'.
///
/// This is a [`Vec`][alloc-vec] style type capable of using the [`Allocator`]
/// provided through a [`Context`]. Therefore it can be safely used in no-alloc
/// environments.
///
/// [alloc-vec]: rust_alloc::vec::Vec
pub struct Vec<T, A>
where
    A: Allocator,
{
    buf: A::Alloc<T>,
    len: usize,
}

impl<T, A> Vec<T, A>
where
    A: Allocator,
{
    /// Construct a new buffer vector.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     a.push(String::from("Hello"))?;
    ///     a.push(String::from("World"))?;
    ///
    ///     assert_eq!(a.as_slice(), ["Hello", "World"]);
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, AllocError>(())
    /// ```
    #[inline]
    pub fn new_in(alloc: A) -> Self {
        Self {
            buf: alloc.alloc_empty::<T>(),
            len: 0,
        }
    }

    /// Coerce into a std vector.
    #[cfg(feature = "alloc")]
    #[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
    pub fn into_std(self) -> Result<rust_alloc::vec::Vec<T>, Self> {
        if !A::IS_GLOBAL {
            return Err(self);
        }

        let mut this = ManuallyDrop::new(self);

        // SAFETY: The implementation requirements of `Allocator` requires that
        // this is possible.
        unsafe {
            let ptr = this.buf.as_mut_ptr();
            let cap = this.buf.capacity();

            Ok(rust_alloc::vec::Vec::from_raw_parts(ptr, this.len, cap))
        }
    }

    /// Construct a new buffer vector with at least the given capacity.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::with_capacity_in(2, alloc)?;
    ///
    ///     a.push(String::from("Hello"))?;
    ///     a.push(String::from("World"))?;
    ///
    ///     assert_eq!(a.as_slice(), ["Hello", "World"]);
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, AllocError>(())
    /// ```
    #[inline]
    pub fn with_capacity_in(capacity: usize, alloc: A) -> Result<Self, AllocError> {
        let mut buf = alloc.alloc_empty::<T>();
        buf.resize(0, capacity)?;
        Ok(Self { buf, len: 0 })
    }

    /// Returns the number of elements in the vector, also referred to as its
    /// 'length'.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     assert_eq!(a.len(), 0);
    ///     a.extend_from_slice(b"Hello")?;
    ///     assert_eq!(a.len(), 5);
    ///     Ok::<_, AllocError>(())
    /// })?;
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns the total number of elements the vector can hold without
    /// reallocating.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     assert_eq!(a.len(), 0);
    ///     assert_eq!(a.capacity(), 0);
    ///
    ///     a.extend_from_slice(b"Hello")?;
    ///     assert_eq!(a.len(), 5);
    ///     assert!(a.capacity() >= 5);
    ///
    ///     Ok::<_, AllocError>(())
    /// })?;
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn capacity(&self) -> usize {
        self.buf.capacity()
    }

    /// Reserves capacity for at least `additional` more elements to be inserted
    /// in the given `Vec<T>`. The collection may reserve more space to
    /// speculatively avoid frequent reallocations. After calling `reserve`,
    /// capacity will be greater than or equal to `self.len() + additional`.
    /// Does nothing if capacity is already sufficient.
    ///
    /// Errors with [`AllocError`] if the new capacity exceeds `isize::MAX`
    /// _bytes_ or if the allocator is out of memory.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut vec = Vec::new_in(alloc);
    ///     vec.push(1)?;
    ///     vec.reserve(10)?;
    ///     assert!(vec.capacity() >= 11);
    ///     Ok::<_, AllocError>(())
    /// })?;
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    pub fn reserve(&mut self, additional: usize) -> Result<(), AllocError> {
        if size_of::<T>() != 0 {
            self.buf.resize(self.len, additional)?;
        }

        Ok(())
    }

    /// Check if the buffer is empty.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     assert!(a.is_empty());
    ///     a.extend_from_slice(b"Hello")?;
    ///     assert!(!a.is_empty());
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, AllocError>(())
    /// ```
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Write a single item.
    ///
    /// Errors with [`AllocError`] if the allocator is out of memory.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::Vec;
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     a.push(b'H');
    ///     a.push(b'e');
    ///     a.push(b'l');
    ///     a.push(b'l');
    ///     a.push(b'o');
    ///
    ///     assert_eq!(a.as_slice(), b"Hello");
    /// });
    /// ```
    #[inline]
    pub fn push(&mut self, item: T) -> Result<(), AllocError> {
        let Some(len) = self.len.checked_add(1) else {
            return Err(AllocError::new());
        };

        if size_of::<T>() != 0 {
            self.buf.resize(self.len, 1)?;
        }

        // SAFETY: The call to resize ensures that we have enough capacity. If
        // `T` is zero-sized the write does nothing except take ownership of
        // `item`, so that it is only dropped once.
        unsafe {
            self.buf.as_mut_ptr().add(self.len).write(item);
        }

        self.len = len;
        Ok(())
    }

    /// Pop a single item from the buffer.
    ///
    /// Returns `None` if the buffer is empty.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::Vec;
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     a.push(String::from("foo"));
    ///     a.push(String::from("bar"));
    ///
    ///     assert_eq!(a.as_slice(), ["foo", "bar"]);
    ///
    ///     assert_eq!(a.pop().as_deref(), Some("bar"));
    ///     assert_eq!(a.pop().as_deref(), Some("foo"));
    ///     assert_eq!(a.pop(), None);
    /// });
    /// ```
    #[inline]
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }

        self.len -= 1;
        // SAFETY: We know that the buffer is initialized up to `len`.
        unsafe { Some(ptr::read(self.buf.as_ptr().add(self.len))) }
    }

    /// Clear the buffer vector.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::Vec;
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///
    ///     a.push(b'H');
    ///     a.push(b'e');
    ///     a.push(b'l');
    ///     a.push(b'l');
    ///     a.push(b'o');
    ///
    ///     assert_eq!(a.as_slice(), b"Hello");
    ///     a.clear();
    ///     assert_eq!(a.as_slice(), b"");
    /// });
    /// ```
    #[inline]
    pub fn clear(&mut self) {
        // SAFETY: We know that the buffer is initialized up to `len`.
        //
        // Set to zero in case dropping panics so we can't incidentally access
        // uninitialized data in case the panic is caught.
        unsafe {
            let data = ptr::slice_from_raw_parts_mut(self.buf.as_mut_ptr(), self.len);

            self.len = 0;
            ptr::drop_in_place(data);
        }
    }

    /// Get the initialized part of the buffer as a slice.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///     assert_eq!(a.as_slice(), b"");
    ///     a.extend_from_slice(b"Hello")?;
    ///     assert_eq!(a.as_slice(), b"Hello");
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn as_slice(&self) -> &[T] {
        // SAFETY: We know that the buffer is initialized up to `self.len`.
        unsafe { slice::from_raw_parts(self.buf.as_ptr(), self.len) }
    }

    /// Get the initialized part of the buffer as a slice.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///     assert_eq!(a.as_slice(), b"");
    ///     a.extend_from_slice(b"Hello")?;
    ///     assert_eq!(a.as_slice(), b"Hello");
    ///     a.as_mut_slice().make_ascii_uppercase();
    ///     assert_eq!(a.as_slice(), b"HELLO");
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: We know that the buffer is initialized up to `self.len`.
        unsafe { slice::from_raw_parts_mut(self.buf.as_mut_ptr(), self.len) }
    }

    /// Deconstruct a vector into its raw parts.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{Allocator, AllocError, Vec};
    ///
    /// fn operate<A>(alloc: A) -> Result<(), AllocError>
    /// where
    ///     A: Allocator
    /// {
    ///     let mut a = Vec::new_in(alloc);
    ///     a.extend_from_slice(b"abc")?;
    ///     let (buf, len) = a.into_raw_parts();
    ///
    ///     // SAFETY: The parts come from `into_raw_parts`.
    ///     let b = unsafe { Vec::<_, A>::from_raw_parts(buf, len) };
    ///     assert_eq!(b.as_slice(), b"abc");
    ///     Ok::<_, AllocError>(())
    /// }
    ///
    /// musli::alloc::default(|alloc| operate(alloc))?;
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[doc(hidden)]
    #[inline]
    pub fn into_raw_parts(self) -> (A::Alloc<T>, usize) {
        let this = ManuallyDrop::new(self);

        // SAFETY: The interior buffer is valid and will not be dropped thanks to `ManuallyDrop`.
        unsafe {
            let buf = ptr::addr_of!(this.buf).read();
            (buf, this.len)
        }
    }

    /// Construct a vector from raw parts.
    ///
    /// # Safety
    ///
    /// - `len` must be less than or equal to the capacity of `buf`.
    /// - The first `len` elements of `buf` must be initialized values of `T`.
    ///
    /// The vector takes ownership of these elements, so they will be dropped
    /// when the vector is dropped. The raw parts returned by
    /// [`Vec::into_raw_parts`] satisfy these requirements.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{Allocator, AllocError, Vec};
    ///
    /// fn operate<A>(alloc: A) -> Result<(), AllocError>
    /// where
    ///     A: Allocator
    /// {
    ///     let mut a = Vec::new_in(alloc);
    ///     a.extend_from_slice(b"abc")?;
    ///     let (buf, len) = a.into_raw_parts();
    ///
    ///     // SAFETY: The parts come from `into_raw_parts`.
    ///     let b = unsafe { Vec::<_, A>::from_raw_parts(buf, len) };
    ///     assert_eq!(b.as_slice(), b"abc");
    ///     Ok::<_, AllocError>(())
    /// }
    ///
    /// musli::alloc::default(|alloc| operate(alloc))?;
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    ///
    /// Since the length is trusted, constructing a vector from raw parts
    /// requires `unsafe`:
    ///
    /// ```compile_fail,E0133
    /// use musli::alloc::{Allocator, Global, Vec};
    ///
    /// let mut a = Vec::<String, Global>::new_in(Global::new());
    /// a.reserve(10)?;
    /// let (buf, _) = a.into_raw_parts();
    /// let b = Vec::<String, Global>::from_raw_parts(buf, 10);
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[doc(hidden)]
    #[inline]
    pub unsafe fn from_raw_parts(buf: A::Alloc<T>, len: usize) -> Self {
        debug_assert!(len <= buf.capacity());
        Self { buf, len }
    }

    /// Returns a raw pointer to the vector's buffer, or a dangling raw pointer
    /// valid for zero-sized reads if the vector didn't allocate.
    ///
    /// The caller must ensure that the vector outlives the pointer this
    /// function returns, or else it will end up dangling. Modifying the vector
    /// may cause its buffer to be reallocated, which would also make any
    /// pointers to it invalid.
    #[inline]
    pub fn as_ptr(&self) -> *const T {
        self.buf.as_ptr()
    }

    /// Returns an unsafe mutable pointer to the vector's buffer, or a dangling
    /// raw pointer valid for zero-sized reads if the vector didn't allocate.
    ///
    /// The caller must ensure that the vector outlives the pointer this
    /// function returns, or else it will end up dangling. Modifying the vector
    /// may cause its buffer to be reallocated, which would also make any
    /// pointers to it invalid.
    ///
    /// Unlike calling [`<[T]>::as_mut_ptr`](slice::as_mut_ptr) through
    /// [`DerefMut`], this preserves provenance over the entire allocated
    /// capacity, not just the initialized prefix.
    #[inline]
    pub fn as_mut_ptr(&mut self) -> *mut T {
        self.buf.as_mut_ptr()
    }

    /// Forces the length of the vector to `new_len`.
    ///
    /// This is a low-level operation that maintains none of the normal
    /// invariants of the type. Normally changing the length of a vector is done
    /// using one of the safe operations instead, such as [`extend`], or
    /// [`clear`].
    ///
    /// [`extend`]: Extend::extend
    /// [`clear`]: Vec::clear
    ///
    /// # Safety
    ///
    /// - `new_len` must be less than or equal to [`capacity()`].
    /// - The elements at `old_len..new_len` must be initialized.
    ///
    /// [`capacity()`]: Vec::capacity
    #[inline]
    pub unsafe fn set_len(&mut self, new_len: usize) {
        debug_assert!(new_len <= self.capacity());
        self.len = new_len;
    }

    /// Access a reference to the raw underlying allocation.
    #[doc(hidden)]
    pub const fn raw(&self) -> &A::Alloc<T> {
        &self.buf
    }
}

impl<T, A> Clone for Vec<T, A>
where
    T: Clone,
    A: GlobalAllocator,
{
    #[inline]
    fn clone(&self) -> Self {
        let mut this = Self {
            buf: <A as GlobalAllocator>::clone_alloc(&self.buf),
            len: 0,
        };

        let mut b = this.buf.as_mut_ptr();

        for item in self.as_slice() {
            // SAFETY: We know that the buffer is initialized up to `self.len`.
            unsafe {
                b.write(item.clone());
                b = b.add(1);
                // If cloning fails we don't want to drop interior items, so we
                // keep track of length *after* cloning.
                this.len += 1;
            }
        }

        this
    }
}

impl<T, A> Vec<T, A>
where
    A: Allocator,
    T: Copy,
{
    /// Write the given slice of items.
    ///
    /// Errors with [`AllocError`] if the allocator is out of memory.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::Vec;
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///     assert_eq!(a.len(), 0);
    ///     a.extend_from_slice(b"Hello");
    ///     assert_eq!(a.len(), 5);
    /// });
    /// ```
    #[inline]
    pub fn extend_from_slice(&mut self, items: &[T]) -> Result<(), AllocError> {
        let Some(len) = self.len.checked_add(items.len()) else {
            return Err(AllocError::new());
        };

        if size_of::<T>() != 0 {
            self.buf.resize(self.len, items.len())?;

            // SAFETY: The call to reserve ensures that we have enough capacity.
            unsafe {
                self.buf
                    .as_mut_ptr()
                    .add(self.len)
                    .copy_from_nonoverlapping(items.as_ptr(), items.len());
            }
        }

        self.len = len;
        Ok(())
    }

    /// Write a buffer of the same type onto the current buffer.
    ///
    /// This allows allocators to provide more efficient means of extending the
    /// current buffer with one provided from the same allocator.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Vec};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut a = Vec::new_in(alloc);
    ///     let mut b = Vec::new_in(alloc);
    ///
    ///     a.extend_from_slice(b"Hello")?;
    ///     b.extend_from_slice(b" World")?;
    ///
    ///     a.extend(b)?;
    ///     assert_eq!(a.as_slice(), b"Hello World");
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, AllocError>(())
    /// ```
    #[inline]
    pub fn extend(&mut self, other: Vec<T, A>) -> Result<(), AllocError> {
        let Some(len) = self.len.checked_add(other.len) else {
            return Err(AllocError::new());
        };

        let (other, other_len) = other.into_raw_parts();

        // Try to merge one buffer with another.
        if let Err(buf) = self.buf.try_merge(self.len, other, other_len) {
            // SAFETY: The buffer and length come from `into_raw_parts` above
            // and were handed back unmodified by `try_merge`.
            let other = unsafe { Vec::<T, A>::from_raw_parts(buf, other_len) };
            return self.extend_from_slice(other.as_slice());
        }

        self.len = len;
        Ok(())
    }
}

/// Try to write a format string into the buffer.
///
/// ## Examples
///
/// ```
/// use core::fmt::Write;
///
/// use musli::alloc::Vec;
///
/// musli::alloc::default(|alloc| {
///     let mut a = Vec::new_in(alloc);
///     let world = "World";
///
///     write!(a, "Hello {world}")?;
///
///     assert_eq!(a.as_slice(), b"Hello World");
///     Ok(())
/// })?;
/// # Ok::<_, core::fmt::Error>(())
/// ```
impl<A> fmt::Write for Vec<u8, A>
where
    A: Allocator,
{
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.extend_from_slice(s.as_bytes()).map_err(|_| fmt::Error)
    }
}

impl<T, A> Deref for Vec<T, A>
where
    A: Allocator,
{
    type Target = [T];

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl<T, A> DerefMut for Vec<T, A>
where
    A: Allocator,
{
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut_slice()
    }
}

impl<T, A> fmt::Debug for Vec<T, A>
where
    T: fmt::Debug,
    A: Allocator,
{
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.as_slice()).finish()
    }
}

impl<T, A> Drop for Vec<T, A>
where
    A: Allocator,
{
    fn drop(&mut self) {
        self.clear();
    }
}

impl<T, A> AsRef<[T]> for Vec<T, A>
where
    A: Allocator,
{
    #[inline]
    fn as_ref(&self) -> &[T] {
        self
    }
}

impl<T, A> AsMut<[T]> for Vec<T, A>
where
    A: Allocator,
{
    #[inline]
    fn as_mut(&mut self) -> &mut [T] {
        self
    }
}

macro_rules! impl_eq {
    ($lhs:ty, $rhs: ty) => {
        #[allow(unused_lifetimes)]
        impl<'a, 'b, T, A> PartialEq<$rhs> for $lhs
        where
            T: PartialEq,
            A: Allocator,
        {
            #[inline]
            fn eq(&self, other: &$rhs) -> bool {
                PartialEq::eq(&self[..], &other[..])
            }

            #[inline]
            #[allow(clippy::partialeq_ne_impl)]
            fn ne(&self, other: &$rhs) -> bool {
                PartialEq::ne(&self[..], &other[..])
            }
        }

        #[allow(unused_lifetimes)]
        impl<'a, 'b, T, A> PartialEq<$lhs> for $rhs
        where
            T: PartialEq,
            A: Allocator,
        {
            #[inline]
            fn eq(&self, other: &$lhs) -> bool {
                PartialEq::eq(&self[..], &other[..])
            }

            #[inline]
            #[allow(clippy::partialeq_ne_impl)]
            fn ne(&self, other: &$lhs) -> bool {
                PartialEq::ne(&self[..], &other[..])
            }
        }
    };
}

macro_rules! impl_eq_array {
    ($lhs:ty, $rhs: ty) => {
        #[allow(unused_lifetimes)]
        impl<'a, 'b, T, A, const N: usize> PartialEq<$rhs> for $lhs
        where
            T: PartialEq,
            A: Allocator,
        {
            #[inline]
            fn eq(&self, other: &$rhs) -> bool {
                PartialEq::eq(&self[..], &other[..])
            }

            #[inline]
            #[allow(clippy::partialeq_ne_impl)]
            fn ne(&self, other: &$rhs) -> bool {
                PartialEq::ne(&self[..], &other[..])
            }
        }

        #[allow(unused_lifetimes)]
        impl<'a, 'b, T, A, const N: usize> PartialEq<$lhs> for $rhs
        where
            T: PartialEq,
            A: Allocator,
        {
            #[inline]
            fn eq(&self, other: &$lhs) -> bool {
                PartialEq::eq(&self[..], &other[..])
            }

            #[inline]
            #[allow(clippy::partialeq_ne_impl)]
            fn ne(&self, other: &$lhs) -> bool {
                PartialEq::ne(&self[..], &other[..])
            }
        }
    };
}

impl_eq! { Vec<T, A>, [T] }
impl_eq! { Vec<T, A>, &'a [T] }
impl_eq_array! { Vec<T, A>, [T; N] }
impl_eq_array! { Vec<T, A>, &'a [T; N] }

impl<T, A, B> PartialEq<Vec<T, B>> for Vec<T, A>
where
    T: PartialEq,
    A: Allocator,
    B: Allocator,
{
    #[inline]
    fn eq(&self, other: &Vec<T, B>) -> bool {
        self.as_slice().eq(other.as_slice())
    }
}

impl<T, A> Eq for Vec<T, A>
where
    T: Eq,
    A: Allocator,
{
}

impl<T, A, B> PartialOrd<Vec<T, B>> for Vec<T, A>
where
    T: PartialOrd,
    A: Allocator,
    B: Allocator,
{
    #[inline]
    fn partial_cmp(&self, other: &Vec<T, B>) -> Option<Ordering> {
        self.as_slice().partial_cmp(other.as_slice())
    }
}

impl<T, A> Ord for Vec<T, A>
where
    T: Ord,
    A: Allocator,
{
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_slice().cmp(other.as_slice())
    }
}

/// This hashes the same as a slice, just like [`Borrow`] requires.
impl<T, A> Hash for Vec<T, A>
where
    T: Hash,
    A: Allocator,
{
    #[inline]
    fn hash<H>(&self, state: &mut H)
    where
        H: Hasher,
    {
        self.as_slice().hash(state);
    }
}

impl<T, A> Borrow<[T]> for Vec<T, A>
where
    A: Allocator,
{
    #[inline]
    fn borrow(&self) -> &[T] {
        self
    }
}

/// Conversion from a std [`Vec`][std-vec] to a Müsli-allocated [`Vec`] in the
/// [`GlobalAllocator`] allocator.
///
/// [std-vec]: rust_alloc::vec::Vec
///
/// # Examples
///
/// ```
/// use musli::alloc::{Vec, Global};
///
/// let values = vec![1, 2, 3, 4];
/// let values2 = Vec::<_, Global>::from(values);
/// ```
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
impl<T, A> From<rust_alloc::vec::Vec<T>> for Vec<T, A>
where
    A: GlobalAllocator,
{
    #[inline]
    fn from(value: rust_alloc::vec::Vec<T>) -> Self {
        use core::ptr::NonNull;

        // SAFETY: The standard vector was allocated by the global allocator
        // with a layout of `cap` elements, and its first `len` elements are
        // initialized. Ownership is transferred since it is never dropped.
        unsafe {
            let mut value = ManuallyDrop::new(value);
            let ptr = NonNull::new_unchecked(value.as_mut_ptr());
            let len = value.len();
            let cap = value.capacity();

            let buf = A::slice_from_raw_parts(ptr, cap);
            Vec::from_raw_parts(buf, len)
        }
    }
}

/// Encode implementation for a Müsli-allocated byte array stored in a [`Vec`].
///
/// # Examples
///
/// ```
/// use musli::alloc::Vec;
/// use musli::{Allocator, Encode};
///
/// #[derive(Encode)]
/// struct Struct<A> where A: Allocator {
///     #[musli(bytes)]
///     field: Vec<u8, A>
/// }
/// ```
impl<M, A> EncodeBytes<M> for Vec<u8, A>
where
    A: Allocator,
{
    type EncodeBytes = [u8];

    #[inline]
    fn encode_bytes<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        encoder.encode_bytes(self.as_slice())
    }

    #[inline]
    fn as_encode_bytes(&self) -> &Self::EncodeBytes {
        self
    }
}

/// Decode implementation for a Müsli-allocated byte array stored in a [`Vec`].
///
/// A `Vec<u8, B>` can be decoded by a decoder using any allocator `A` that `B`
/// can be obtained from through [`FromAllocator`].
///
/// # Examples
///
/// ```
/// use musli::alloc::Vec;
/// use musli::{Allocator, Decode};
///
/// #[derive(Decode)]
/// struct Struct<A> where A: Allocator {
///     #[musli(bytes)]
///     field: Vec<u8, A>
/// }
/// ```
///
/// Holding a `Vec<u8, Global>` requires no attributes on the container:
///
/// ```
/// use musli::alloc::{Global, Vec};
/// use musli::{Decode, Encode};
///
/// #[derive(Encode, Decode)]
/// struct Struct {
///     #[musli(bytes)]
///     field: Vec<u8, Global>,
/// }
/// ```
impl<'de, M, A, B> DecodeBytes<'de, M, A> for Vec<u8, B>
where
    A: Allocator,
    B: Allocator + FromAllocator<A>,
{
    #[inline]
    fn decode_bytes<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        struct Visitor<B>(PhantomData<B>);

        #[crate::trait_defaults(crate)]
        impl<C, B> UnsizedVisitor<'_, C, [u8]> for Visitor<B>
        where
            C: Context,
            B: Allocator + FromAllocator<C::Allocator>,
        {
            type Ok = Vec<u8, B>;

            #[inline]
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "bytes")
            }

            #[inline]
            fn visit_owned(
                self,
                cx: C,
                value: Vec<u8, Self::Allocator>,
            ) -> Result<Self::Ok, Self::Error> {
                match B::__from_vec(value) {
                    Ok(vec) => Ok(vec),
                    Err(vec) => self.visit_ref(cx, vec.as_slice()),
                }
            }

            #[inline]
            fn visit_ref(self, cx: C, bytes: &[u8]) -> Result<Self::Ok, Self::Error> {
                let mut buf = Vec::new_in(B::from_allocator(cx.alloc()));
                buf.extend_from_slice(bytes).map_err(cx.map())?;
                Ok(buf)
            }
        }

        decoder.decode_bytes(Visitor(PhantomData))
    }
}

crate::internal::macros::slice_sequence! {
    cx,
    Vec<T, B>,
    || Vec::new_in(B::from_allocator(cx.alloc())),
    |vec, value| vec.push(value).map_err(cx.map())?,
    |vec, capacity| vec.reserve(capacity).map_err(cx.map())?,
    |capacity| Vec::with_capacity_in(capacity, B::from_allocator(cx.alloc())).map_err(cx.map())?,
}
