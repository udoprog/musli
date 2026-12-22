use core::any;
use core::cmp::Ordering;
use core::fmt;
use core::hash::Hash;
use core::marker::PhantomData;
use core::mem::size_of;
use core::ops::Range;

use crate::ZeroCopy;
use crate::buf::{Padder, Validator};
use crate::endian::{Big, ByteOrder, DefaultEndian, Little, Native};
use crate::error::{CoerceError, CoerceErrorKind, Error};
use crate::mem::PackedMaybeUninit;
use crate::pointer::Coerce;
use crate::pointer::{DefaultSize, Pointee, Size};

/// A stored reference to a type `T`.
///
/// A reference is made up of two components:
/// * An [`offset()`] indicating the absolute offset into a [`Buf`] where the
///   pointed-to (pointee) data is located.
/// * An optional [`metadata()`] components, which if set indicates that this
///   reference is a wide pointer. This is used when encoding types such as
///   `[T]` or `str` to include additional data necessary to handle the type.
///
/// [`Buf`]: crate::buf::Buf
/// [`offset()`]: Ref::offset
/// [`metadata()`]: Ref::metadata
///
/// # Examples
///
/// ```
/// use std::mem::align_of;
///
/// use musli_zerocopy::{Ref, OwnedBuf};
///
/// let mut buf = OwnedBuf::with_alignment::<u32>();
/// buf.extend_from_slice(&[1, 2, 3, 4])?;
///
/// let buf = buf.as_ref();
///
/// let number = Ref::<u32>::new(0u32);
/// assert_eq!(*buf.load(number)?, u32::from_ne_bytes([1, 2, 3, 4]));
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
#[repr(C)]
pub struct Ref<T, E = DefaultEndian, O = DefaultSize>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    offset: O,
    metadata: T::Stored<O>,
    _marker: PhantomData<E>,
}

unsafe impl<T, E, O> ZeroCopy for Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    // A `Ref` type cannot inhabit any bit pattern since it must represent a
    // validly sized reference.
    const ANY_BITS: bool = false;

    /// The `Ref` type is never padded.
    const PADDED: bool = const {
        debug_assert!(
            size_of::<Self>() == (size_of::<O>() + size_of::<T::Stored<O>>()),
            "Size of Ref should equal its fields"
        );
        debug_assert!(!O::PADDED, "Offset should not be padded");
        debug_assert!(!T::Stored::<O>::PADDED, "Metadata should not be padded");
        false
    };

    // Since the ref type statically encodes the byte order, it cannot be byte
    // swapped with retained meaning.
    const CAN_SWAP_BYTES: bool = false;

    #[inline]
    unsafe fn pad(padder: &mut Padder<'_, Self>) {
        unsafe {
            padder.pad::<O>();
            padder.pad::<T::Stored<O>>();
        }
    }

    #[inline]
    unsafe fn validate(validator: &mut Validator<'_, Self>) -> Result<(), Error> {
        unsafe {
            // NB: The `Ref` might be stored unaligned, such as inside of a
            // packed struct, so its fields have to be read unaligned.
            let offset = validator.read_field::<O>()?;
            let metadata = validator.read_field::<T::Stored<O>>()?;
            Self::try_from_parts(offset, metadata)?;
            Ok(())
        }
    }

    #[inline]
    fn swap_bytes<B: ByteOrder>(self) -> Self {
        self
    }
}

impl<T, E, O> Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    /// Construct a new reference from raw representation.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the reference follows all layout
    /// requirements documented under the Errors section in
    /// [`Ref::with_metadata`].
    #[inline]
    pub(crate) const unsafe fn new_unchecked(offset: O, metadata: T::Stored<O>) -> Self {
        Self {
            offset,
            metadata,
            _marker: PhantomData,
        }
    }

    /// Convert this reference into a [`Big`]-endian [`ByteOrder`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::{endian, Ref};
    ///
    /// let r: Ref<u32> = Ref::new(10u32);
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Little> = Ref::new(10u32);
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Big> = r.to_be();
    /// assert_eq!(r.offset(), 10);
    /// ```
    #[inline]
    pub fn to_be(self) -> Ref<T, Big, O> {
        self.to_endian()
    }

    /// Convert this reference into a [`Little`]-endian [`ByteOrder`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::{endian, Ref};
    ///
    /// let r: Ref<u32> = Ref::new(10u32);
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Big> = Ref::new(10u32);
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Little> = r.to_le();
    /// assert_eq!(r.offset(), 10);
    /// ```
    #[inline]
    pub fn to_le(self) -> Ref<T, Little, O> {
        self.to_endian()
    }

    /// Convert this reference into a [`Native`]-endian [`ByteOrder`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::{endian, Ref};
    ///
    /// let r: Ref<u32, endian::Native> = Ref::<u32, endian::Big>::new(10u32).to_ne();
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Native> = Ref::<u32, endian::Little>::new(10u32).to_ne();
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Native> = Ref::<u32, endian::Native>::new(10u32).to_ne();
    /// assert_eq!(r.offset(), 10);
    /// ```
    #[inline]
    pub fn to_ne(self) -> Ref<T, Native, O> {
        self.to_endian()
    }

    /// Convert this reference into a `U`-endian [`ByteOrder`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::{endian, Ref};
    ///
    /// let r: Ref<u32, endian::Native> = Ref::<u32, endian::Big>::new(10u32).to_endian();
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Native> = Ref::<u32, endian::Little>::new(10u32).to_endian();
    /// assert_eq!(r.offset(), 10);
    ///
    /// let r: Ref<u32, endian::Native> = Ref::<u32, endian::Native>::new(10u32).to_endian();
    /// assert_eq!(r.offset(), 10);
    /// ```
    #[inline]
    pub fn to_endian<U: ByteOrder>(self) -> Ref<T, U, O> {
        Ref {
            offset: self.offset.swap_bytes::<E>().swap_bytes::<U>(),
            metadata: self.metadata.swap_bytes::<E>().swap_bytes::<U>(),
            _marker: PhantomData,
        }
    }
}

impl<T, E, O> Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    #[inline]
    fn from_parts(offset: O, metadata: T::Stored<O>) -> Self {
        match Self::try_from_parts(offset, metadata) {
            Ok(ok) => ok,
            Err(error) => panic!("{error}"),
        }
    }

    #[inline]
    fn try_from_parts(offset: O, metadata: T::Stored<O>) -> Result<Self, CoerceError> {
        let native_offset = offset.swap_bytes::<E>().as_usize();
        let native_metadata = T::to_metadata(metadata.swap_bytes::<E>());

        T::check_layout(native_offset, native_metadata)?;
        T::check_offsets::<O>(native_offset, native_metadata)?;

        Ok(Self {
            offset,
            metadata,
            _marker: PhantomData,
        })
    }

    /// Construct a reference with custom metadata.
    ///
    /// # Panics
    ///
    /// This will panic if:
    /// * The `offset` or `metadata` can't be byte swapped as per
    ///   [`ZeroCopy::CAN_SWAP_BYTES`].
    /// * Packed [`offset()`] cannot be constructed from `U` (out of range).
    /// * Packed [`metadata()`] cannot be constructed from `T::Metadata` (reason
    ///   depends on the exact metadata).
    /// * The metadata does not describe a valid [`Layout`].
    /// * The `offset` plus this layout's size overflow `usize::MAX`.
    /// * The reference is to a slice, and the offset of its last element cannot
    ///   be represented by `O`.
    ///
    /// To guarantee that this constructor will never panic, [`Ref<T, E,
    /// usize>`] can be used. This also ensures that construction is a no-op.
    ///
    /// [`Layout`]: core::alloc::Layout
    /// [`offset()`]: Ref::offset
    /// [`metadata()`]: Ref::metadata
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    ///
    /// let reference = Ref::<[u64]>::with_metadata(42u32, 10);
    /// assert_eq!(reference.offset(), 42);
    /// assert_eq!(reference.len(), 10);
    /// ```
    ///
    /// Using maximally sized metadata with different byte orderings:
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    /// use musli_zerocopy::endian::{Big, Little};
    ///
    /// let o = usize::MAX - isize::MAX as usize;
    /// let l = isize::MAX as usize;
    ///
    /// let a = Ref::<[u8], Big, usize>::with_metadata(o, l);
    /// let b = Ref::<[u8], Little, usize>::with_metadata(o, l);
    ///
    /// assert_eq!(a.len(), l);
    /// assert_eq!(a.len(), b.len());
    /// ```
    #[inline]
    pub fn with_metadata<U>(offset: U, metadata: T::Metadata) -> Self
    where
        U: Size,
    {
        match Ref::try_with_metadata(offset, metadata) {
            Ok(ok) => ok,
            Err(error) => panic!("{error}"),
        }
    }

    /// Fallibly try to construct a reference with metadata.
    ///
    /// # Errors
    ///
    /// This will not compile through a constant assertion if the `offset` or
    ///   `metadata` can't be byte swapped as per [`ZeroCopy::CAN_SWAP_BYTES`].
    ///
    /// This will error if:
    /// * Packed [`offset()`] cannot be constructed from `U` (out of range).
    /// * Packed [`metadata()`] cannot be constructed from `T::Metadata` (reason
    ///   depends on the exact metadata).
    /// * The metadata does not describe a valid [`Layout`].
    /// * The `offset` plus this layout's overflows `usize::MAX`.
    /// * The reference is to a slice, and the offset of its last element cannot
    ///   be represented by `O`.
    ///
    /// To guarantee that this constructor will never error, [`Ref<T, Native,
    /// usize>`] can be used. This also ensures that construction is a no-op.
    ///
    /// [`Layout`]: core::alloc::Layout
    /// [`offset()`]: Ref::offset
    /// [`metadata()`]: Ref::metadata
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    ///
    /// let reference = Ref::<[u64]>::try_with_metadata(42u32, 10)?;
    /// assert_eq!(reference.offset(), 42);
    /// assert_eq!(reference.len(), 10);
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    ///
    /// Every element in a slice must have an offset which can be represented:
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    /// use musli_zerocopy::endian::Native;
    ///
    /// assert!(Ref::<[u32], Native, u8>::try_with_metadata(252u32, 1).is_ok());
    /// assert!(Ref::<[u32], Native, u8>::try_with_metadata(252u32, 2).is_err());
    /// ```
    ///
    /// Using maximally sized metadata with different byte orderings:
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    /// use musli_zerocopy::endian::{Big, Little};
    ///
    /// let o = usize::MAX - isize::MAX as usize;
    /// let l = isize::MAX as usize;
    ///
    /// let a = Ref::<[u8], Big, usize>::try_with_metadata(o, l)?;
    /// let b = Ref::<[u8], Little, usize>::try_with_metadata(o, l)?;
    ///
    /// assert_eq!(a.len(), l);
    /// assert_eq!(a.len(), b.len());
    ///
    /// assert!(Ref::<[u8], Big, usize>::try_with_metadata(o + 1, l).is_err());
    /// assert!(Ref::<[u8], Little, usize>::try_with_metadata(o + 1, l).is_err());
    /// # Ok::<_, musli_zerocopy::CoerceError>(())
    /// ```
    pub fn try_with_metadata<U>(offset: U, metadata: T::Metadata) -> Result<Self, CoerceError>
    where
        U: Size,
    {
        T::check_layout(offset.as_usize(), metadata)?;

        // SAFETY: We just checked that the layout of the type is valid.
        unsafe { Self::try_with_metadata_unchecked(offset, metadata) }
    }

    /// Construct a reference doing only the offset and metadata conversion and
    /// checks, trusting that the layout is valid.
    #[inline(always)]
    pub(crate) unsafe fn try_with_metadata_unchecked<U>(
        offset: U,
        metadata: T::Metadata,
    ) -> Result<Self, CoerceError>
    where
        U: Size,
    {
        let native_offset = O::try_from(offset)?;
        T::check_offsets::<O>(native_offset.as_usize(), metadata)?;

        Ok(Ref {
            offset: native_offset.swap_bytes::<E>(),
            metadata: T::try_from_metadata(metadata)?.swap_bytes::<E>(),
            _marker: PhantomData,
        })
    }
}

impl<T, E, O> Ref<T, E, O>
where
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    /// Reference the element at `index` in a slice of `T` stored at `offset`.
    ///
    /// Returns `None` if the reference cannot be represented.
    #[inline]
    pub(crate) fn element(offset: usize, index: usize) -> Option<Self> {
        let offset = size_of::<T>().checked_mul(index)?.checked_add(offset)?;
        Self::try_with_metadata(offset, ()).ok()
    }

    /// Reference the element at `index` in a slice of `T` stored at `offset`,
    /// using the largest valid offset if the element cannot be represented.
    #[inline]
    pub(crate) fn element_clamped(offset: usize, index: usize) -> Self {
        let max = O::MAX.min(usize::MAX - size_of::<T>());

        let offset = size_of::<T>()
            .saturating_mul(index)
            .saturating_add(offset)
            .min(max);

        Self {
            offset: O::from_usize(offset).swap_bytes::<E>(),
            metadata: (),
            _marker: PhantomData,
        }
    }
}

impl<T, E, O> Ref<[T], E, O>
where
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    /// Return the number of elements in the slice `[T]`.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::pointer::Ref;
    ///
    /// let slice = Ref::<[u32]>::with_metadata(0u32, 2);
    /// assert_eq!(slice.len(), 2);
    /// ```
    #[inline]
    pub fn len(self) -> usize {
        self.metadata.swap_bytes::<E>().as_usize()
    }

    /// Test if the slice `[T]` is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::pointer::Ref;
    ///
    /// let slice = Ref::<[u32]>::with_metadata(0u32, 0);
    /// assert!(slice.is_empty());
    ///
    /// let slice = Ref::<[u32]>::with_metadata(0u32, 2);
    /// assert!(!slice.is_empty());
    /// ```
    #[inline]
    pub fn is_empty(self) -> bool {
        self.metadata.is_zero()
    }

    /// Try to get a reference directly out of the slice without validation.
    ///
    /// This avoids having to validate every element in a slice in order to
    /// address them.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::OwnedBuf;
    ///
    /// let mut buf = OwnedBuf::new();
    /// let slice = buf.store_slice(&[1, 2, 3, 4])?;
    ///
    /// let two = slice.get(2).expect("Missing element 2");
    /// assert_eq!(buf.load(two)?, &3);
    ///
    /// assert!(slice.get(4).is_none());
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    #[inline]
    pub fn get(self, index: usize) -> Option<Ref<T, E, O>> {
        if index >= self.len() {
            return None;
        }

        Ref::element(self.offset(), index)
    }

    /// Get an unchecked reference directly out of the slice without validation.
    ///
    /// This avoids having to validate every element in a slice in order to
    /// address them.
    ///
    /// In contrast to [`get()`], this does not check that the index is within
    /// the bounds of the current slice, all though it's not unsafe since it
    /// cannot lead to anything inherently unsafe. Only garbled data.
    ///
    /// If the offset of the element cannot be represented, the returned
    /// reference uses the largest offset which can.
    ///
    /// [`get()`]: Ref::get
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::OwnedBuf;
    ///
    /// let mut buf = OwnedBuf::new();
    /// let slice = buf.store_slice(&[1, 2, 3, 4])?;
    ///
    /// let two = slice.get_unchecked(2);
    /// assert_eq!(buf.load(two)?, &3);
    ///
    /// let oob = slice.get_unchecked(4);
    /// assert!(buf.load(oob).is_err());
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    pub fn get_unchecked(self, index: usize) -> Ref<T, E, O> {
        Ref::element_clamped(self.offset(), index)
    }

    /// Split the slice reference at the given position `at`.
    ///
    /// # Panics
    ///
    /// This panics if the given range is out of bounds.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::OwnedBuf;
    ///
    /// let mut buf = OwnedBuf::new();
    /// let slice = buf.store_slice(&[1, 2, 3, 4])?;
    ///
    /// buf.align_in_place()?;
    ///
    /// let (a, b) = slice.split_at(3)?;
    /// let (c, d) = slice.split_at(4)?;
    ///
    /// assert_eq!(buf.load(a)?, &[1, 2, 3]);
    /// assert_eq!(buf.load(b)?, &[4]);
    /// assert_eq!(buf.load(c)?, &[1, 2, 3, 4]);
    /// assert_eq!(buf.load(d)?, &[]);
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    #[inline]
    pub fn split_at(self, at: usize) -> Result<(Self, Self), CoerceError> {
        let offset = self.offset();
        let len = self.len();

        let (split, rest) = split_offset::<T>(offset, len, at)?;

        // SAFETY: Since we are splitting from a valid slice we know that they are valid.
        unsafe {
            let a = Self::try_with_metadata_unchecked(offset, at)?;
            let b = Self::try_with_metadata_unchecked(split, rest)?;
            Ok((a, b))
        }
    }

    /// Perform an fetch like `get` which panics with diagnostics in case the
    /// index is out-of-bounds.
    #[inline]
    #[cfg(feature = "alloc")]
    pub(crate) fn at(self, index: usize) -> Ref<T, E, O> {
        let Some(r) = self.get(index) else {
            panic!("Index {index} out of bounds 0-{}", self.len());
        };

        r
    }

    /// Construct an iterator over this reference.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::OwnedBuf;
    ///
    /// let mut buf = OwnedBuf::new();
    /// buf.extend_from_slice(&[1, 2, 3, 4])?;
    ///
    /// let slice = buf.store_slice(&[1, 2, 3, 4])?;
    ///
    /// buf.align_in_place()?;
    ///
    /// let mut out = Vec::new();
    ///
    /// for r in slice.iter() {
    ///     out.push(*buf.load(r)?);
    /// }
    ///
    /// for r in slice.iter().rev() {
    ///     out.push(*buf.load(r)?);
    /// }
    ///
    /// assert_eq!(out, [1, 2, 3, 4, 4, 3, 2, 1]);
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    #[inline]
    pub fn iter(self) -> Iter<T, E, O> {
        Iter {
            offset: self.offset(),
            indexes: 0..self.len(),
            _marker: PhantomData,
        }
    }
}

impl<E, O> Ref<str, E, O>
where
    E: ByteOrder,
    O: Size,
{
    /// Return the length of the string.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::pointer::Ref;
    ///
    /// let slice = Ref::<str>::with_metadata(0u32, 2);
    /// assert_eq!(slice.len(), 2);
    /// ```
    #[inline]
    pub fn len(self) -> usize {
        self.metadata.swap_bytes::<E>().as_usize()
    }

    /// Test if the slice `[T]` is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::pointer::Ref;
    ///
    /// let slice = Ref::<str>::with_metadata(0u32, 0);
    /// assert!(slice.is_empty());
    ///
    /// let slice = Ref::<str>::with_metadata(0u32, 2);
    /// assert!(!slice.is_empty());
    /// ```
    #[inline]
    pub fn is_empty(self) -> bool {
        self.metadata.is_zero()
    }
}

/// Calculate the offset and length of what follows `at` in a slice of `T` with
/// `len` elements stored at `offset`.
#[inline]
pub(crate) fn split_offset<T>(
    offset: usize,
    len: usize,
    at: usize,
) -> Result<(usize, usize), CoerceError> {
    let Some(rest) = len.checked_sub(at) else {
        return Err(CoerceError::new(CoerceErrorKind::SplitAt { at, len }));
    };

    let Some(size) = size_of::<T>().checked_mul(at) else {
        return Err(CoerceError::new(CoerceErrorKind::SliceLengthOverflow {
            item: at,
            len: size_of::<T>(),
        }));
    };

    let Some(split) = offset.checked_add(size) else {
        return Err(CoerceError::new(CoerceErrorKind::Overflow {
            at: offset,
            len: size,
        }));
    };

    Ok((split, rest))
}

/// An iterator over a `Ref<[T]>` which produces `Ref<T>` values.
///
/// See [`Ref::iter`].
pub struct Iter<T, E, O> {
    offset: usize,
    indexes: Range<usize>,
    _marker: PhantomData<(T, E, O)>,
}

impl<T, E, O> Iterator for Iter<T, E, O>
where
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    type Item = Ref<T, E, O>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.indexes.next()?;
        Some(Ref::element_clamped(self.offset, index))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.indexes.size_hint()
    }
}

impl<T, E, O> DoubleEndedIterator for Iter<T, E, O>
where
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let index = self.indexes.next_back()?;
        Some(Ref::element_clamped(self.offset, index))
    }
}

impl<T, E, O> Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    /// Get the metadata of the reference in native byte order.
    ///
    /// For slices and strings this is their length, for sized types it's empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    /// use musli_zerocopy::endian::{Big, Little};
    ///
    /// let string = Ref::<str, Little>::with_metadata(0u32, 10);
    /// assert_eq!(string.metadata(), 10);
    ///
    /// let string = Ref::<str, Big>::with_metadata(0u32, 10);
    /// assert_eq!(string.metadata(), 10);
    /// ```
    #[inline]
    pub fn metadata(self) -> T::Stored<O> {
        self.metadata.swap_bytes::<E>()
    }

    /// Get the metadata as it is stored, in the byte order `E`.
    #[inline]
    pub(crate) fn stored_metadata(self) -> T::Stored<O> {
        self.metadata
    }
}

impl<T, E, O> Ref<T, E, O>
where
    T: Pointee<Metadata = (), Stored<O> = ()>,
    E: ByteOrder,
    O: Size,
{
    /// Construct a reference at the given offset.
    ///
    /// # Errors
    ///
    /// This will not compile through a constant assertion if the `offset` or
    /// can't be byte swapped as per [`ZeroCopy::CAN_SWAP_BYTES`].
    ///
    /// # Panics
    ///
    /// This will panic if:
    /// * Packed [`offset()`] cannot be constructed from `U` (out of range).
    ///
    /// [`offset()`]: Self::offset
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    ///
    /// let reference = Ref::<u64>::new(42u32);
    /// assert_eq!(reference.offset(), 42);
    /// ```
    ///
    /// Characters cannot be used as offsets:
    ///
    /// ```compile_fail
    /// use musli_zerocopy::Ref;
    ///
    /// let reference = Ref::<_, _, char>::new('a');
    /// ```
    #[inline]
    pub fn new<U>(offset: U) -> Self
    where
        U: Size,
    {
        const {
            assert!(
                O::CAN_SWAP_BYTES,
                "Offset cannot be byte-ordered since it would not inhabit valid types",
            );
        }

        let Ok(offset) = O::try_from(offset) else {
            panic!(
                "Offset {} not in the valid range 0-{}",
                offset.as_usize(),
                O::MAX
            );
        };

        Ref::from_parts(O::swap_bytes::<E>(offset), ())
    }

    /// Construct a typed reference to the zeroeth offset in a buffer.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    ///
    /// let reference = Ref::<u64>::zero();
    /// assert_eq!(reference.offset(), 0);
    /// ```
    #[inline]
    pub const fn zero() -> Self {
        Self {
            offset: O::ZERO,
            metadata: (),
            _marker: PhantomData,
        }
    }
}

impl<T, E, O> Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    /// Get the offset the reference points to.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    /// use musli_zerocopy::endian::{Big, Little, Native};
    ///
    /// let reference = Ref::<u64, Native>::new(42u32);
    /// assert_eq!(reference.offset(), 42);
    ///
    /// let reference = Ref::<u64, Little>::new(42u32);
    /// assert_eq!(reference.offset(), 42);
    ///
    /// let reference = Ref::<u64, Big>::new(42u32);
    /// assert_eq!(reference.offset(), 42);
    /// ```
    #[inline]
    pub fn offset(self) -> usize {
        self.offset.swap_bytes::<E>().as_usize()
    }

    /// Coerce from one kind of reference to another ensuring that the
    /// destination type `U` is size-compatible.
    ///
    /// This performs metadata conversion if the destination metadata for `U`
    /// differs from `T`, such as for `[u32]` to `[u8]` it would multiply the
    /// length by 4 to ensure that the slice points to an appropriately sized
    /// region.
    ///
    /// If the metadata conversion would overflow, this will wrap around the
    /// numerical bounds or panic for debug builds.
    ///
    /// # Panics
    ///
    /// This will panic if the resulting reference is not valid, see
    /// [`Ref::with_metadata`].
    ///
    /// See [`try_coerce()`] for more documentation, which is also a checked
    /// variant of this method.
    ///
    /// [`try_coerce()`]: Self::try_coerce
    pub fn coerce<U>(self) -> Ref<U, E, O>
    where
        T: Coerce<U>,
        U: ?Sized + Pointee,
    {
        // NB: Since the metadata representation is byte-swapped, we need to
        // swap it back and forth to convert to native representation during
        // coercion.
        let metadata = T::coerce_metadata(self.metadata.swap_bytes::<E>()).swap_bytes::<E>();
        Ref::from_parts(self.offset, metadata)
    }

    /// Try to coerce from one kind of reference to another ensuring that the
    /// destination type `U` is size-compatible.
    ///
    /// This performs metadata conversion if the destination metadata for `U`
    /// differs from `T`, such as for `[u32]` to `[u8]` it would multiply the
    /// length by 4 to ensure that the slice points to an appropriately sized
    /// region.
    ///
    /// This returns `None` in case metadata would overflow due to the
    /// conversion.
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    ///
    /// let reference: Ref<u64> = Ref::zero();
    /// let reference2 = reference.coerce::<[u32]>();
    /// assert_eq!(reference2.len(), 2);
    /// ```
    ///
    /// This method ensures that coercions across inappropriate types are
    /// prohibited, such as coercing from a reference to a slice which is too
    /// large.
    ///
    /// ```compile_fail
    /// use musli_zerocopy::Ref;
    ///
    /// let reference: Ref<u32> = Ref::zero();
    /// let reference2 = reference.coerce::<[u64]>();
    /// ```
    ///
    /// If metadata needs to be adjusted for the destination type such as for
    /// slices, it will be:
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    ///
    /// let reference: Ref<[u32]> = Ref::with_metadata(0u32, 1);
    /// let reference2 = reference.try_coerce::<[u8]>()?;
    /// assert_eq!(reference2.len(), 4);
    ///
    /// let reference: Ref<str> = Ref::with_metadata(0u32, 12);
    /// let reference2 = reference.try_coerce::<[u8]>()?;
    /// assert_eq!(reference2.len(), 12);
    /// # Ok::<_, musli_zerocopy::CoerceError>(())
    /// ```
    ///
    /// This does mean that numerical overflow might occur if the packed
    /// metadata is too small:
    ///
    /// ```
    /// use musli_zerocopy::Ref;
    /// use musli_zerocopy::endian::Native;
    ///
    /// let reference = Ref::<[u32], Native, u8>::with_metadata(0u32, 64);
    /// let reference2 = reference.try_coerce::<[u8]>();
    /// assert!(reference2.is_err()); // 64 * 4 would overflow u8 packed metadata.
    /// ```
    ///
    /// Coercion of non-zero types are supported, but do not guarantee that the
    /// destination data is valid.
    pub fn try_coerce<U>(self) -> Result<Ref<U, E, O>, CoerceError>
    where
        T: Coerce<U>,
        U: ?Sized + Pointee,
    {
        // NB: Since the metadata representation is byte-swapped, we need to
        // swap it back and forth to convert to native representation during
        // coercion.
        let metadata = T::try_coerce_metadata(self.metadata.swap_bytes::<E>())?.swap_bytes::<E>();
        Ref::try_from_parts(self.offset, metadata)
    }

    #[cfg(test)]
    pub(crate) fn cast<U>(self) -> Ref<U, E, O>
    where
        U: ?Sized + Pointee<Stored<O> = T::Stored<O>>,
    {
        Ref::from_parts(self.offset, self.metadata)
    }
}

impl<T, const N: usize, E, O> Ref<[T; N], E, O>
where
    T: ZeroCopy,
    E: ByteOrder,
    O: Size,
{
    /// Coerce a reference to an array into a slice.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::OwnedBuf;
    ///
    /// let mut buf = OwnedBuf::new();
    ///
    /// let values = buf.store(&[1, 2, 3, 4])?;
    /// let slice = values.array_into_slice()?;
    ///
    /// assert_eq!(buf.load(slice)?, &[1, 2, 3, 4]);
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    #[inline]
    pub fn array_into_slice(self) -> Result<Ref<[T], E, O>, CoerceError> {
        Ref::try_with_metadata(self.offset(), N)
    }
}

impl<T, E, O> Ref<PackedMaybeUninit<T>, E, O>
where
    T: Pointee,
    E: ByteOrder,
    O: Size,
{
    /// Assume that the reference is initialized.
    ///
    /// Unlike the counterpart in Rust, this isn't actually unsafe. Because in
    /// order to load the reference again we'd have to validate it anyways.
    #[inline]
    pub const fn assume_init(self) -> Ref<T, E, O> {
        Ref {
            offset: self.offset,
            metadata: self.metadata,
            _marker: PhantomData,
        }
    }
}

impl<T, E, O> fmt::Debug for Ref<T, E, O>
where
    T: ?Sized + Pointee<Stored<O>: fmt::Debug>,
    E: ByteOrder,
    O: Size + fmt::Debug,
{
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Ref<{}, {}, {}> {{ offset: {:?}, metadata: {:?} }}",
            any::type_name::<T>(),
            E::NAME,
            any::type_name::<O>(),
            self.offset(),
            self.metadata.swap_bytes::<E>(),
        )
    }
}

impl<T, E, O> Clone for Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T, E, O> Copy for Ref<T, E, O>
where
    T: ?Sized + Pointee,
    E: ByteOrder,
    O: Size,
{
}

impl<T, E, O> PartialEq for Ref<T, E, O>
where
    T: ?Sized + Pointee<Stored<O>: PartialEq>,
    E: ByteOrder,
    O: PartialEq + Size,
{
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.offset == other.offset && self.metadata == other.metadata
    }
}

impl<T, E, O> Eq for Ref<T, E, O>
where
    T: ?Sized + Pointee<Stored<O>: Eq>,
    E: ByteOrder,
    O: Eq + Size,
{
}

impl<T, E, O> PartialOrd for Ref<T, E, O>
where
    T: ?Sized + Pointee<Stored<O>: PartialOrd>,
    E: ByteOrder,
    O: Ord + Size,
{
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match self.offset().cmp(&other.offset()) {
            Ordering::Equal => {}
            ord => return Some(ord),
        }

        let metadata = self.metadata.swap_bytes::<E>();
        metadata.partial_cmp(&other.metadata.swap_bytes::<E>())
    }
}

impl<T, E, O> Ord for Ref<T, E, O>
where
    T: ?Sized + Pointee<Stored<O>: Ord>,
    E: ByteOrder,
    O: Ord + Size,
{
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match self.offset().cmp(&other.offset()) {
            Ordering::Equal => {}
            ord => return ord,
        }

        let metadata = self.metadata.swap_bytes::<E>();
        metadata.cmp(&other.metadata.swap_bytes::<E>())
    }
}

impl<T, E, O> Hash for Ref<T, E, O>
where
    T: ?Sized + Pointee<Stored<O>: Hash>,
    E: ByteOrder,
    O: Hash + Size,
{
    #[inline]
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.offset.hash(state);
        self.metadata.hash(state);
    }
}
