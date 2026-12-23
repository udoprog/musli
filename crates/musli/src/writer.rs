//! Trait governing how to write bytes.
//!
//! To adapt [`std::io::Write`] types, see the [`wrap`] function.
//!
//! [`wrap`]: crate::wrap::wrap

mod slice_mut_writer;
pub use self::slice_mut_writer::SliceMutWriter;

use core::fmt;

use crate::alloc::Vec;
use crate::{Allocator, Context};

mod sealed {
    use super::Writer;

    pub trait Sealed {}
    impl<W> Sealed for &mut W where W: ?Sized + Writer {}
    #[cfg(feature = "std")]
    impl<W> Sealed for crate::wrap::Wrap<W> where W: std::io::Write {}
    impl Sealed for &mut [u8] {}
}

/// Coerce a type into a [`Writer`].
///
/// # Examples
///
/// ```
/// use musli::{Context, IntoWriter, Writer};
/// use musli::context;
///
/// let mut buffer = Vec::new();
/// let mut writer = (&mut buffer).into_writer();
/// let cx = context::new();
///
/// writer.write_bytes(&cx, b"Hello")?;
/// writer.finish(&cx)?;
///
/// assert_eq!(buffer, b"Hello");
/// # Ok::<_, musli::context::ErrorMarker>(())
/// ```
pub trait IntoWriter
where
    Self: self::sealed::Sealed,
{
    /// The output of the writer which will be returned after writing.
    type Ok;

    /// The writer type.
    type Writer: Writer<Ok = Self::Ok>;

    /// Convert the type into a writer.
    fn into_writer(self) -> Self::Writer;
}

/// The trait governing how a writer works.
///
/// # Examples
///
/// ```
/// use musli::{Context, Writer};
/// use musli::context;
///
/// // Example using Writer as a trait bound
/// fn write_greeting<W, C>(mut writer: W, cx: C) -> Result<W::Ok, C::Error>
/// where
///     W: Writer,
///     C: Context,
/// {
///     writer.write_bytes(cx, b"Hello")?;
///     writer.write_byte(cx, b' ')?;
///     writer.write_bytes(cx, b"World")?;
///     writer.finish(cx)
/// }
///
/// let mut writer = Vec::new();
/// let cx = context::new();
///
/// write_greeting(&mut writer, &cx)?;
/// assert_eq!(writer, b"Hello World");
/// # Ok::<_, context::ErrorMarker>(())
/// ```
pub trait Writer {
    /// The value returned from writing the value.
    type Ok;

    /// Reborrowed type.
    ///
    /// Why oh why would we want to do this over having a simple `&'this mut T`?
    ///
    /// We want to avoid recursive types, which will blow up the compiler. And
    /// the above is a typical example of when that can go wrong. This ensures
    /// that each call to `borrow_mut` dereferences the [`Reader`] at each step to
    /// avoid constructing a large muted type, like `&mut &mut &mut VecWriter`.
    ///
    /// [`Reader`]: crate::reader::Reader
    type Mut<'this>: Writer
    where
        Self: 'this;

    /// Finalize the writer and return the output.
    fn finish<C>(&mut self, cx: C) -> Result<Self::Ok, C::Error>
    where
        C: Context;

    /// Reborrow the current type.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::{Context, Writer};
    /// use musli::context;
    ///
    /// let mut writer = Vec::new();
    /// let cx = context::new();
    ///
    /// {
    ///     let mut borrowed = writer.borrow_mut();
    ///     borrowed.write_bytes(&cx, b"Hello")?;
    /// }
    ///
    /// writer.write_bytes(&cx, b" World")?;
    /// writer.finish(&cx)?;
    /// assert_eq!(writer, b"Hello World");
    /// # Ok::<_, musli::context::ErrorMarker>(())
    /// ```
    fn borrow_mut(&mut self) -> Self::Mut<'_>;

    /// A number which is different each time something has been written, if the
    /// writer has one at hand.
    #[doc(hidden)]
    #[inline]
    fn position(&self) -> Option<usize> {
        None
    }

    /// Write a buffer to the current writer.
    ///
    /// This method is used internally to write a musli Vec buffer to the writer.
    /// Most users will use [`write_bytes`] instead.
    ///
    /// [`write_bytes`]: Writer::write_bytes
    fn extend<C>(&mut self, cx: C, buffer: Vec<u8, C::Allocator>) -> Result<(), C::Error>
    where
        C: Context;

    /// Write bytes to the current writer.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::{Context, Writer};
    /// use musli::context;
    ///
    /// let mut writer = Vec::new();
    /// let cx = context::new();
    ///
    /// writer.write_bytes(&cx, b"Hello")?;
    /// writer.write_bytes(&cx, b" ")?;
    /// writer.write_bytes(&cx, b"World")?;
    /// writer.finish(&cx)?;
    /// assert_eq!(writer, b"Hello World");
    /// # Ok::<_, musli::context::ErrorMarker>(())
    /// ```
    fn write_bytes<C>(&mut self, cx: C, bytes: &[u8]) -> Result<(), C::Error>
    where
        C: Context;

    /// Write a single byte.
    #[inline]
    fn write_byte<C>(&mut self, cx: C, b: u8) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.write_bytes(cx, &[b])
    }

    /// Signal that an object is about to be written.
    ///
    /// This is called immediately before the structural character which opens
    /// the object is written by the encoder. Any bytes written here are
    /// inserted before it.
    ///
    /// All structural signals default to doing nothing, which is what binary
    /// formats want. A writer which pretty prints uses them to decide where to
    /// insert whitespace.
    #[inline]
    fn begin_object<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = cx;
        Ok(())
    }

    /// Signal that an object is about to be closed.
    ///
    /// This is called immediately before the structural character which closes
    /// the object is written by the encoder. The `empty` argument indicates
    /// that the object being closed did not contain any entries.
    #[inline]
    fn end_object<C>(&mut self, cx: C, empty: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = (cx, empty);
        Ok(())
    }

    /// Signal that the key of an object entry is about to be written.
    ///
    /// This is called after any separator preceding the key has been written.
    /// The `first` argument indicates that this is the first key in the object,
    /// which is exactly when no separator was written.
    #[inline]
    fn begin_object_key<C>(&mut self, cx: C, first: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = (cx, first);
        Ok(())
    }

    /// Signal that the value of an object entry is about to be written.
    ///
    /// This is called after the structural character separating the key from
    /// its value has been written.
    #[inline]
    fn begin_object_value<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = cx;
        Ok(())
    }

    /// Signal that an array is about to be written.
    ///
    /// This is called immediately before the structural character which opens
    /// the array is written by the encoder.
    #[inline]
    fn begin_array<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = cx;
        Ok(())
    }

    /// Signal that an array is about to be closed.
    ///
    /// This is called immediately before the structural character which closes
    /// the array is written by the encoder. The `empty` argument indicates that
    /// the array being closed did not contain any elements.
    #[inline]
    fn end_array<C>(&mut self, cx: C, empty: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = (cx, empty);
        Ok(())
    }

    /// Signal that an element of an array is about to be written.
    ///
    /// This is called after any separator preceding the element has been
    /// written. The `first` argument indicates that this is the first element
    /// in the array, which is exactly when no separator was written.
    #[inline]
    fn begin_array_element<C>(&mut self, cx: C, first: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        _ = (cx, first);
        Ok(())
    }
}

impl<'a, W> IntoWriter for &'a mut W
where
    W: ?Sized + Writer,
{
    type Ok = W::Ok;
    type Writer = &'a mut W;

    #[inline]
    fn into_writer(self) -> Self::Writer {
        self
    }
}

impl<W> Writer for &mut W
where
    W: ?Sized + Writer,
{
    type Ok = W::Ok;
    type Mut<'this>
        = &'this mut W
    where
        Self: 'this;

    #[inline]
    fn finish<C>(&mut self, cx: C) -> Result<Self::Ok, C::Error>
    where
        C: Context,
    {
        (*self).finish(cx)
    }

    #[inline]
    fn borrow_mut(&mut self) -> Self::Mut<'_> {
        self
    }

    #[inline]
    fn position(&self) -> Option<usize> {
        (**self).position()
    }

    #[inline]
    fn extend<C>(&mut self, cx: C, buffer: Vec<u8, C::Allocator>) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).extend(cx, buffer)
    }

    #[inline]
    fn write_bytes<C>(&mut self, cx: C, bytes: &[u8]) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).write_bytes(cx, bytes)
    }

    #[inline]
    fn write_byte<C>(&mut self, cx: C, b: u8) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).write_byte(cx, b)
    }

    #[inline]
    fn begin_object<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).begin_object(cx)
    }

    #[inline]
    fn end_object<C>(&mut self, cx: C, empty: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).end_object(cx, empty)
    }

    #[inline]
    fn begin_object_key<C>(&mut self, cx: C, first: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).begin_object_key(cx, first)
    }

    #[inline]
    fn begin_object_value<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).begin_object_value(cx)
    }

    #[inline]
    fn begin_array<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).begin_array(cx)
    }

    #[inline]
    fn end_array<C>(&mut self, cx: C, empty: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).end_array(cx, empty)
    }

    #[inline]
    fn begin_array_element<C>(&mut self, cx: C, first: bool) -> Result<(), C::Error>
    where
        C: Context,
    {
        (*self).begin_array_element(cx, first)
    }
}

#[cfg(feature = "alloc")]
impl Writer for rust_alloc::vec::Vec<u8> {
    type Ok = ();
    type Mut<'this>
        = &'this mut Self
    where
        Self: 'this;

    #[inline]
    fn finish<C>(&mut self, _: C) -> Result<Self::Ok, C::Error>
    where
        C: Context,
    {
        Ok(())
    }

    #[inline]
    fn borrow_mut(&mut self) -> Self::Mut<'_> {
        self
    }

    #[inline]
    fn position(&self) -> Option<usize> {
        Some(self.len())
    }

    #[inline]
    fn extend<C>(&mut self, cx: C, buffer: Vec<u8, C::Allocator>) -> Result<(), C::Error>
    where
        C: Context,
    {
        // SAFETY: the buffer never outlives this function call.
        self.write_bytes(cx, buffer.as_slice())
    }

    #[inline]
    fn write_bytes<C>(&mut self, cx: C, bytes: &[u8]) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.extend_from_slice(bytes);
        cx.advance(bytes.len());
        Ok(())
    }

    #[inline]
    fn write_byte<C>(&mut self, cx: C, b: u8) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.push(b);
        cx.advance(1);
        Ok(())
    }
}

impl<'a> IntoWriter for &'a mut [u8] {
    type Ok = usize;
    type Writer = SliceMutWriter<'a>;

    #[inline]
    fn into_writer(self) -> Self::Writer {
        SliceMutWriter::new(self)
    }
}

/// A writer that writes against an underlying [`Vec`].
///
/// Like any other writer this advances the [`Context`]. If the buffer is later
/// written to another writer, use [`Context::restore`] to go back to where the
/// buffer started so that its bytes are not counted twice.
pub struct BufWriter<A>
where
    A: Allocator,
{
    buf: Vec<u8, A>,
}

impl<A> BufWriter<A>
where
    A: Allocator,
{
    /// Construct a new buffer writer.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::writer::BufWriter;
    ///
    /// let writer = BufWriter::new(Global::new());
    /// ```
    pub fn new(alloc: A) -> Self {
        Self {
            buf: Vec::new_in(alloc),
        }
    }

    /// Coerce into inner buffer.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::alloc::Global;
    /// use musli::writer::BufWriter;
    ///
    /// let writer = BufWriter::new(Global::new());
    /// let buffer = writer.into_inner();
    /// assert!(buffer.is_empty());
    /// ```
    pub fn into_inner(self) -> Vec<u8, A> {
        self.buf
    }
}

impl<A> Writer for BufWriter<A>
where
    A: Allocator,
{
    type Ok = ();
    type Mut<'this>
        = &'this mut Self
    where
        Self: 'this;

    #[inline]
    fn finish<C>(&mut self, _: C) -> Result<Self::Ok, C::Error>
    where
        C: Context,
    {
        Ok(())
    }

    #[inline]
    fn borrow_mut(&mut self) -> Self::Mut<'_> {
        self
    }

    #[inline]
    fn position(&self) -> Option<usize> {
        Some(self.buf.len())
    }

    #[inline]
    fn extend<C>(&mut self, cx: C, buffer: Vec<u8, C::Allocator>) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.write_bytes(cx, buffer.as_slice())
    }

    #[inline]
    fn write_bytes<C>(&mut self, cx: C, bytes: &[u8]) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.buf.extend_from_slice(bytes).map_err(cx.map())?;
        cx.advance(bytes.len());
        Ok(())
    }
}

/// Overflow when trying to write to a slice.
#[derive(Debug)]
struct SliceOverflow {
    n: usize,
    capacity: usize,
}

impl fmt::Display for SliceOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let SliceOverflow { n, capacity } = self;

        write!(
            f,
            "Tried to write {n} bytes to slice, with a remaining capacity of {capacity}"
        )
    }
}
