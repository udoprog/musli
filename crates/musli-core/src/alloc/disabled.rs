use core::marker::PhantomData;
use core::mem::{forget, size_of};
use core::ptr::NonNull;

use super::{Alloc, AllocError, Allocator, FromAllocator, Vec};

/// An empty buffer.
pub struct EmptyBuf<T> {
    _marker: PhantomData<T>,
}

unsafe impl<T> Alloc<T> for EmptyBuf<T> {
    #[inline]
    fn as_ptr(&self) -> *const T {
        NonNull::dangling().as_ptr()
    }

    #[inline]
    fn as_mut_ptr(&mut self) -> *mut T {
        NonNull::dangling().as_ptr()
    }

    #[inline]
    fn capacity(&self) -> usize {
        if size_of::<T>() == 0 { usize::MAX } else { 0 }
    }

    #[inline]
    fn resize(&mut self, len: usize, additional: usize) -> Result<(), AllocError> {
        if size_of::<T>() == 0 || (len == 0 && additional == 0) {
            return Ok(());
        }

        Err(AllocError::new())
    }

    #[inline]
    fn try_merge<B>(&mut self, _: usize, other: B, _: usize) -> Result<(), B>
    where
        B: Alloc<T>,
    {
        Err(other)
    }
}

/// An allocator which cannot allocate anything.
///
/// Any operation which requires memory will error. Those which do not, such as
/// boxing a zero-sized value, succeed. This does not require the `alloc`
/// feature.
///
/// # Examples
///
/// ```
/// use musli::alloc::{Disabled, Vec};
///
/// let mut buf = Vec::new_in(Disabled::new());
/// assert!(buf.extend_from_slice(b"").is_ok());
/// assert!(buf.extend_from_slice(b"Hello").is_err());
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Disabled;

impl Disabled {
    /// Construct a new disabled allocator.
    #[inline]
    pub const fn new() -> Self {
        Self
    }
}

impl Default for Disabled {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl FromAllocator<Disabled> for Disabled {
    #[inline]
    fn from_allocator(alloc: Disabled) -> Self {
        alloc
    }

    #[inline]
    fn __from_vec<T>(vec: Vec<T, Self>) -> Result<Vec<T, Self>, Vec<T, Self>> {
        Ok(vec)
    }
}

unsafe impl Allocator for Disabled {
    #[inline]
    fn __do_not_implement() {}

    /// We can set this to `true` because the disabled allocator returns
    /// dangling pointers which are valid in a global allocation.
    const IS_GLOBAL: bool = true;

    type Alloc<T> = EmptyBuf<T>;

    #[inline]
    fn alloc<T>(self, value: T) -> Result<Self::Alloc<T>, AllocError> {
        if size_of::<T>() != 0 {
            return Err(AllocError::new());
        }

        // The allocation owns the value from here on.
        forget(value);
        Ok(self.alloc_empty())
    }

    #[inline]
    fn alloc_empty<T>(self) -> Self::Alloc<T> {
        EmptyBuf {
            _marker: PhantomData,
        }
    }
}
