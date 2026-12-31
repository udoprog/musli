use core::alloc::{Allocator as StdAllocator, Layout};
use core::cmp;
#[cfg(feature = "alloc")]
use core::mem::forget;
use core::mem::size_of;
use core::ptr::NonNull;

use super::{Alloc, AllocError, Allocator, FromAllocator, Vec};

/// An adapter for allocators which implement the standard
/// [`Allocator`][std-allocator] trait.
///
/// The allocator has to be [`Copy`]. This is the case for a reference to any
/// allocator, so one which isn't can be used as `Std::new(&alloc)`.
///
/// Prefer [`Global`] over `Std<std::alloc::Global>`, since containers which use
/// it can be converted to and from the ones in the standard library without
/// knowing which allocator is in use.
///
/// This requires the `allocator-api` feature and Rust 1.100.
///
/// [std-allocator]: core::alloc::Allocator
/// [`Global`]: https://docs.rs/musli/latest/musli/alloc/struct.Global.html
///
/// # Examples
///
/// ```
/// use std::alloc::System;
///
/// use musli::alloc::{Std, Vec};
///
/// let alloc = Std::new(System);
///
/// let mut a = Vec::new_in(alloc);
/// a.extend_from_slice(b"Hello")?;
/// a.extend_from_slice(b" World")?;
/// assert_eq!(a.as_slice(), b"Hello World");
/// # Ok::<_, musli::alloc::AllocError>(())
/// ```
///
/// Decoding into containers which use the allocator:
///
/// ```
/// use std::alloc::System;
///
/// use musli::alloc::{Std, Vec};
/// use musli::context;
/// use musli::storage::Encoding;
///
/// const ENCODING: Encoding = Encoding::new();
///
/// let cx = context::new_in(Std::new(System));
///
/// let data = ENCODING.to_vec(&[1u32, 2, 3])?;
/// let values: Vec<u32, Std<System>> = ENCODING.from_slice_with(&cx, &data)?;
/// assert_eq!(values.as_slice(), [1, 2, 3]);
/// # Ok::<_, Box<dyn core::error::Error>>(())
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct Std<A> {
    alloc: A,
}

impl<A> Std<A> {
    /// Construct an adapter for the given allocator.
    #[inline]
    pub const fn new(alloc: A) -> Self {
        Self { alloc }
    }
}

#[cfg(feature = "alloc")]
impl<A> Std<A>
where
    A: StdAllocator + Copy,
{
    /// Convert a vector into one from the standard library which uses the same
    /// allocator, without copying it.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::alloc::System;
    ///
    /// use musli::alloc::{Std, Vec};
    ///
    /// let mut a = Vec::new_in(Std::new(System));
    /// a.extend_from_slice(b"Hello")?;
    ///
    /// let mut a: std::vec::Vec<u8, System> = Std::into_std_vec(a);
    /// a.extend_from_slice(b" World");
    /// assert_eq!(a, b"Hello World");
    /// # Ok::<_, musli::alloc::AllocError>(())
    /// ```
    #[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
    #[inline]
    pub fn into_std_vec<T>(vec: Vec<T, Self>) -> rust_alloc::vec::Vec<T, A> {
        let (buf, len) = vec.into_raw_parts();
        let StdAlloc { data, alloc, .. } = buf;
        let capacity = buf.capacity();
        forget(buf);

        // SAFETY: The region was allocated by `alloc` with the layout of an array
        // of `capacity` elements, or is dangling if that has a size of zero. The
        // first `len` elements are initialized. Forgetting the buffer above means
        // that the returned vector is the only owner.
        unsafe { rust_alloc::vec::Vec::from_raw_parts_in(data.as_ptr(), len, capacity, alloc) }
    }
}

impl<A> FromAllocator<Std<A>> for Std<A> {
    #[inline]
    fn from_allocator(alloc: Std<A>) -> Self {
        alloc
    }

    #[inline]
    fn __from_vec<T>(vec: Vec<T, Self>) -> Result<Vec<T, Self>, Vec<T, Self>>
    where
        Self: Allocator,
    {
        Ok(vec)
    }
}

unsafe impl<A> Allocator for Std<A>
where
    A: StdAllocator + Copy,
{
    #[inline]
    fn __do_not_implement() {}

    const IS_GLOBAL: bool = false;

    type Alloc<T> = StdAlloc<T, A>;

    #[inline]
    fn alloc<T>(self, value: T) -> Result<Self::Alloc<T>, AllocError> {
        let mut raw = self.alloc_empty::<T>();

        if size_of::<T>() != 0 {
            raw.grow(1)?;
        }

        // SAFETY: The above ensures that there is room for the value. If `T` is
        // zero-sized the write does nothing except take ownership of `value`.
        unsafe {
            raw.as_mut_ptr().write(value);
        }

        Ok(raw)
    }

    #[inline]
    fn alloc_empty<T>(self) -> Self::Alloc<T> {
        StdAlloc {
            data: NonNull::dangling(),
            size: 0,
            alloc: self.alloc,
        }
    }
}

/// An allocation made through [`Std`].
pub struct StdAlloc<T, A>
where
    A: StdAllocator,
{
    /// Pointer to the allocated region, which is dangling unless `layout`
    /// returns something.
    data: NonNull<T>,
    /// The size in number of `T` elements in the region.
    size: usize,
    /// The allocator which the region was allocated by.
    alloc: A,
}

// SAFETY: The allocation owns its elements and its allocator, and nothing else
// refers to the region.
unsafe impl<T, A> Send for StdAlloc<T, A>
where
    T: Send,
    A: StdAllocator + Send,
{
}

// SAFETY: Only the elements and the allocator can be accessed through a shared
// reference.
unsafe impl<T, A> Sync for StdAlloc<T, A>
where
    T: Sync,
    A: StdAllocator + Sync,
{
}

impl<T, A> StdAlloc<T, A>
where
    A: StdAllocator,
{
    const MIN_NON_ZERO_CAP: usize = if size_of::<T>() == 1 {
        8
    } else if size_of::<T>() <= 1024 {
        4
    } else {
        1
    };

    /// The layout of the region, if there is one.
    #[inline]
    fn layout(&self) -> Option<Layout> {
        if size_of::<T>() == 0 || self.size == 0 {
            return None;
        }

        Layout::array::<T>(self.size).ok()
    }

    /// Reallocate the region so that it fits exactly `size` elements, which must
    /// be more than it does now.
    fn grow(&mut self, size: usize) -> Result<(), AllocError> {
        let Ok(new_layout) = Layout::array::<T>(size) else {
            return Err(AllocError::new());
        };

        let data = match self.layout() {
            // SAFETY: The region was allocated by the same allocator using
            // `layout`, and the new layout is larger.
            Some(layout) => unsafe { self.alloc.grow(self.data.cast(), layout, new_layout) },
            None => self.alloc.allocate(new_layout),
        };

        let Ok(data) = data else {
            return Err(AllocError::new());
        };

        self.data = data.cast();
        self.size = size;
        Ok(())
    }
}

unsafe impl<T, A> Alloc<T> for StdAlloc<T, A>
where
    A: StdAllocator,
{
    #[inline]
    fn as_ptr(&self) -> *const T {
        self.data.as_ptr().cast_const()
    }

    #[inline]
    fn as_mut_ptr(&mut self) -> *mut T {
        self.data.as_ptr()
    }

    #[inline]
    fn capacity(&self) -> usize {
        if size_of::<T>() == 0 {
            usize::MAX
        } else {
            self.size
        }
    }

    #[inline]
    fn resize(&mut self, len: usize, additional: usize) -> Result<(), AllocError> {
        if size_of::<T>() == 0 {
            return Ok(());
        }

        let Some(required) = len.checked_add(additional) else {
            return Err(AllocError::new());
        };

        if self.size >= required {
            return Ok(());
        }

        let size = cmp::max(self.size.saturating_mul(2), required);
        let size = cmp::max(Self::MIN_NON_ZERO_CAP, size);

        // An allocator with a limited amount of memory might still have room for
        // what is actually needed.
        if self.grow(size).is_err() {
            if size == required {
                return Err(AllocError::new());
            }

            self.grow(required)?;
        }

        Ok(())
    }

    #[inline]
    fn try_merge<B>(&mut self, _: usize, other: B, _: usize) -> Result<(), B>
    where
        B: Alloc<T>,
    {
        if size_of::<T>() == 0 {
            return Ok(());
        }

        Err(other)
    }
}

impl<T, A> Drop for StdAlloc<T, A>
where
    A: StdAllocator,
{
    #[inline]
    fn drop(&mut self) {
        if let Some(layout) = self.layout() {
            // SAFETY: The region was allocated by the same allocator using
            // `layout`.
            unsafe {
                self.alloc.deallocate(self.data.cast(), layout);
            }
        }
    }
}
