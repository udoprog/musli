use super::AllocError;

/// A value allocated through [`Allocator::alloc`].
///
/// [`Allocator::alloc`]: super::Allocator::alloc
///
/// # Safety
///
/// This is not meant to be implemented outside of Müsli. Implementations are
/// trusted by unsafe code even though implementing it does not require
/// `unsafe`. The ones provided by Müsli are always safe to use. Using any other
/// implementation, which includes passing it to [`try_merge`], is undefined
/// behavior unless all of the following hold:
///
/// * [`as_ptr`] and [`as_mut_ptr`] return the same pointer, which is aligned and
///   not null even if the buffer does not own any memory. It stays the same until
///   the buffer is resized, merged or dropped, also if the buffer is moved.
/// * [`capacity`] returns no more than the number of elements which that pointer
///   is valid for reads and writes of, and `0` if the buffer does not own any
///   memory. If `T` is zero-sized there is never any memory, and the capacity can
///   be anything.
/// * If [`capacity`] is not `0` and `T` is not zero-sized, the pointer is to the
///   start of an allocation which is owned by the buffer as a whole, and by
///   nothing else.
/// * Once [`resize`] has returned `Ok`, the buffer has room for `len` plus
///   `additional` elements, and the first `len` are kept. If it returns an error
///   the buffer keeps its pointer and all of its elements.
/// * Once [`try_merge`] has returned `Ok`, the first `this_len` elements of the
///   buffer are followed by the first `other_len` elements of the other one. If
///   it returns an error, both buffers keep their pointers and elements.
/// * Dropping the buffer does not drop any elements, since it does not know how
///   many are initialized.
///
/// An implementation of [`try_merge`] can use the pointer and [`capacity`] of the
/// other buffer to recognize that it comes from the same allocator. It then takes
/// over the whole allocation, and forgets the other buffer instead of dropping
/// it.
///
/// [`as_mut_ptr`]: Alloc::as_mut_ptr
/// [`as_ptr`]: Alloc::as_ptr
/// [`capacity`]: Alloc::capacity
/// [`resize`]: Alloc::resize
/// [`try_merge`]: Alloc::try_merge
///
/// ## Examples
///
/// ```
/// use musli::alloc::{AllocError, Allocator, Alloc};
///
/// musli::alloc::default(|alloc| {
///     let mut buf = alloc.alloc(10u32)?;
///
///     unsafe {
///         buf.as_mut_ptr().write(20u32);
///         assert_eq!(buf.as_ptr().read(), 20u32);
///     }
///
///     Ok::<_, AllocError>(())
/// });
/// # Ok::<_, AllocError>(())
/// ```
///
/// Example of a correctly managed slice allocation:
///
/// ```
/// use core::slice;
/// use musli::alloc::{Alloc, AllocError, Allocator};
///
/// let values: [u32; 4] = [1, 2, 3, 4];
///
/// musli::alloc::default(|alloc| {
///     let mut buf = alloc.alloc_empty::<u32>();
///     let mut len = 0;
///
///     for value in values {
///         buf.resize(len, 1)?;
///
///         // SAFETY: We've just resized the above buffer.
///         unsafe {
///             buf.as_mut_ptr().add(len).write(value);
///         }
///
///         len += 1;
///     }
///
///     // SAFETY: Slice does not outlive the buffer it references.
///     let bytes = unsafe { slice::from_raw_parts(buf.as_ptr(), len) };
///     assert_eq!(bytes, values);
///     Ok::<_, AllocError>(())
/// });
/// # Ok::<_, AllocError>(())
/// ```
#[doc(hidden)]
pub trait Alloc<T>: Sized {
    /// Get a pointer into the allocation.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Allocator, Alloc};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut buf = alloc.alloc(10u32)?;
    ///
    ///     unsafe {
    ///         buf.as_mut_ptr().write(20u32);
    ///         assert_eq!(buf.as_ptr().read(), 20u32);
    ///     }
    ///
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, AllocError>(())
    /// ```
    fn as_ptr(&self) -> *const T;

    /// Get a mutable pointer into the allocation.
    ///
    /// ## Examples
    ///
    /// ```
    /// use musli::alloc::{AllocError, Allocator, Alloc};
    ///
    /// musli::alloc::default(|alloc| {
    ///     let mut buf = alloc.alloc(10u32)?;
    ///
    ///     unsafe {
    ///         buf.as_mut_ptr().write(20u32);
    ///         assert_eq!(buf.as_ptr().read(), 20u32);
    ///     }
    ///
    ///     Ok::<_, AllocError>(())
    /// });
    /// # Ok::<_, AllocError>(())
    /// ```
    fn as_mut_ptr(&mut self) -> *mut T;

    /// Returns the capacity of the buffer.
    fn capacity(&self) -> usize;

    /// Resize the buffer to fit at least `additional` elements beyond the first
    /// `len`, which are kept if the allocation is moved.
    ///
    /// If `len` is larger than the capacity of the buffer, this either errors or
    /// keeps every element the buffer has room for.
    fn resize(&mut self, len: usize, additional: usize) -> Result<(), AllocError>;

    /// Try to merge one buffer with another.
    ///
    /// The two length parameters refers to the initialized length of the two
    /// buffers.
    ///
    /// This might take over the memory which `other` claims to own, so see the
    /// [safety section] for what its implementation is trusted with.
    ///
    /// [safety section]: Alloc#safety
    ///
    /// Returns `Err(B)` with the other buffer if merging was not possible, such
    /// as when a length is larger than the capacity of its buffer.
    fn try_merge<B>(&mut self, this_len: usize, other: B, other_len: usize) -> Result<(), B>
    where
        B: Alloc<T>;
}
