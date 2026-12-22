use core::fmt;

use crate::mem::PackedMaybeUninit;
use crate::traits::ZeroCopy;

/// Mutable access to a value in a buffer which might not have been written yet.
///
/// This is returned by [`OwnedBuf::load_uninit_mut`] and
/// [`SliceMut::load_uninit_mut`]. It only allows for writing whole values, since
/// the bytes of a buffer must stay initialized.
///
/// [`OwnedBuf::load_uninit_mut`]: crate::buf::OwnedBuf::load_uninit_mut
/// [`SliceMut::load_uninit_mut`]: crate::buf::SliceMut::load_uninit_mut
///
/// # Examples
///
/// ```
/// use musli_zerocopy::OwnedBuf;
///
/// let mut buf = OwnedBuf::new();
/// let number = buf.store_uninit::<u32>()?;
/// buf.load_uninit_mut(number)?.write(&42);
///
/// assert_eq!(buf.load(number.assume_init())?, &42);
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
///
/// The value cannot be replaced with an uninitialized one:
///
/// ```compile_fail,E0614
/// use musli_zerocopy::OwnedBuf;
/// use musli_zerocopy::mem::PackedMaybeUninit;
///
/// let mut buf = OwnedBuf::new();
/// let number = buf.store_uninit::<u32>()?;
/// *buf.load_uninit_mut(number)? = PackedMaybeUninit::uninit();
/// # Ok::<_, musli_zerocopy::Error>(())
/// ```
pub struct UninitMut<'a, T> {
    // NB: This must never be exposed, since safe code can use it to move an
    // uninitialized value into the buffer.
    value: &'a mut PackedMaybeUninit<T>,
}

impl<'a, T> UninitMut<'a, T> {
    #[inline]
    pub(crate) fn new(value: &'a mut PackedMaybeUninit<T>) -> Self {
        Self { value }
    }

    /// Write a value to the location in the buffer.
    ///
    /// This returns the bytes that were written, since the location might not be
    /// aligned for `T`.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_zerocopy::OwnedBuf;
    ///
    /// let mut buf = OwnedBuf::new();
    /// let number = buf.store_uninit::<u32>()?;
    ///
    /// let bytes = buf.load_uninit_mut(number)?.write(&10u32.to_le());
    /// assert_eq!(bytes, &[10, 0, 0, 0]);
    /// # Ok::<_, musli_zerocopy::Error>(())
    /// ```
    #[inline]
    pub fn write(self, value: &T) -> &'a mut [u8]
    where
        T: ZeroCopy,
    {
        self.value.write(value)
    }
}

impl<T> fmt::Debug for UninitMut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UninitMut").finish_non_exhaustive()
    }
}
