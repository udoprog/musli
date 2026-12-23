use crate::{Allocator, Context};

/// Trait used to decode a slice into a type.
///
/// # Safety
///
/// Decoders write elements through the pointer returned by [`as_mut_ptr`], so
/// this is trusted by unsafe code even though implementing it does not require
/// `unsafe`. The implementations provided by Müsli are always safe to use. If an
/// implementation does not uphold all of the following, decoding into it is
/// undefined behavior:
///
/// * Elements are stored one after another, starting at the pointer returned by
///   [`as_mut_ptr`].
/// * Once [`reserve`] has returned `Ok` for a `capacity`, the pointer returned
///   by [`as_mut_ptr`] is aligned and valid for writes of the current length
///   plus `capacity` elements, until the collection is modified in some other
///   way than through [`set_len`].
/// * The current length is `0` for a new container, including one constructed
///   through [`with_capacity`]. It increases by one for each [`push`], and is
///   otherwise what was last given to [`set_len`].
/// * Elements up to the current length are kept when [`reserve`] moves them.
/// * Only elements up to the current length are read or dropped, since anything
///   past it might not be initialized. This includes when the container is
///   dropped because decoding failed.
/// * If `T` is zero-sized, [`set_len`] can be called with any length without
///   anything having been reserved.
///
/// [`as_mut_ptr`]: DecodeSliceBuilder::as_mut_ptr
/// [`push`]: DecodeSliceBuilder::push
/// [`reserve`]: DecodeSliceBuilder::reserve
/// [`set_len`]: DecodeSliceBuilder::set_len
/// [`with_capacity`]: DecodeSliceBuilder::with_capacity
pub trait DecodeSliceBuilder<T, A>: Sized
where
    A: Allocator,
{
    /// Construct a new empty container.
    fn new<C>(cx: C) -> Result<Self, C::Error>
    where
        C: Context<Allocator = A>;

    /// Construct a new container with the given capacity hint.
    fn with_capacity<C>(cx: C, capacity: usize) -> Result<Self, C::Error>
    where
        C: Context<Allocator = A>;

    /// Push a value into the container.
    fn push<C>(&mut self, cx: C, value: T) -> Result<(), C::Error>
    where
        C: Context<Allocator = A>;

    /// Reserve additional space for `capacity` elements in the collection.
    ///
    /// Once this returns `Ok`, [`as_mut_ptr`] must be valid for writes of that
    /// many elements past the current length.
    ///
    /// [`as_mut_ptr`]: DecodeSliceBuilder::as_mut_ptr
    fn reserve<C>(&mut self, cx: C, capacity: usize) -> Result<(), C::Error>
    where
        C: Context<Allocator = A>;

    /// Mark the given length as initialized.
    ///
    /// # Safety
    ///
    /// The caller must ensure that elements in `old_len..len` have been
    /// initialized, and that they have been reserved through [`reserve`] unless
    /// `T` is zero-sized.
    ///
    /// [`reserve`]: DecodeSliceBuilder::reserve
    unsafe fn set_len(&mut self, len: usize);

    /// Get a mutable pointer to the first element in the collection.
    ///
    /// This must be valid for writes of all elements which have been reserved,
    /// see [`reserve`].
    ///
    /// [`reserve`]: DecodeSliceBuilder::reserve
    fn as_mut_ptr(&mut self) -> *mut T;
}
