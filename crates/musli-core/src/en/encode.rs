use crate::en::Encoder;

/// Trait governing how types are encoded.
///
/// This is typically implemented automatically using the [`Encode` derive].
///
/// [`Encode` derive]: https://docs.rs/musli/latest/musli/_help/derives/
///
/// # Examples
///
/// ```
/// use musli::Encode;
///
/// #[derive(Encode)]
/// struct MyType {
///     data: [u32; 8],
/// }
/// ```
///
/// Implementing manually:
///
/// ```
/// use musli::{Encode, Encoder};
///
/// struct MyType {
///     data: [u32; 8],
/// }
///
/// impl<M> Encode<M> for MyType {
///     type Encode = Self;
///
///     #[inline]
///     fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
///     where
///         E: Encoder<Mode = M>,
///     {
///         encoder.encode(&self.data)
///     }
///
///     #[inline]
///     fn as_encode(&self) -> &Self::Encode {
///         self
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be encoded in the mode `{M}`",
    note = "`{Self}` has to derive or implement `Encode`, or the field has to specify how to encode it with `#[musli(with = <path>)]`",
    note = "a custom mode is only supported by types which mention it, use `#[musli(mode = <path>, as = Binary)]` on the field or its container to encode it in a default mode instead"
)]
pub trait Encode<M> {
    /// Whether the type is packed. Packed types can be bitwise copied if the
    /// representation of the serialization format is identical to the memory
    /// layout of the type.
    ///
    /// # Safety
    ///
    /// This is trusted by unsafe code even though setting it does not require
    /// `unsafe`. Leaving it as the default `false` or deriving [`Encode`] is
    /// always safe. If it's set to `true` without all of the following being
    /// the case, encoding the type is undefined behavior:
    ///
    /// * Every byte of `Self` is initialized for every value of it, so it has no
    ///   padding between or after its fields.
    /// * `Self` has no interior mutability.
    ///
    /// This is about the bytes of `Self` and not those of [`Self::Encode`], since
    /// slices, arrays and packed structs containing the type are copied as they
    /// are, without calling [`as_encode`].
    ///
    /// The bytes must also be the same as what [`encode`] writes when numbers have
    /// a fixed width and the native byte order, or it will not decode into the
    /// same value.
    ///
    /// [`Self::Encode`]: Encode::Encode
    /// [`as_encode`]: Encode::as_encode
    /// [`encode`]: Encode::encode
    #[doc(hidden)]
    const IS_BITWISE_ENCODE: bool = false;

    /// The underlying type being encoded.
    ///
    /// This is used to "peek through" types like references being encoded.
    type Encode: ?Sized + Encode<M>;

    /// Encode the given output.
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>;

    /// The number of fields in the type.
    #[inline]
    fn size_hint(&self) -> Option<usize> {
        None
    }

    /// Coerce into the underlying value being encoded.
    fn as_encode(&self) -> &Self::Encode;
}

impl<T, M> Encode<M> for &T
where
    T: ?Sized + Encode<M>,
{
    type Encode = T;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        (**self).encode(encoder)
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        (**self).size_hint()
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<T, M> Encode<M> for &mut T
where
    T: ?Sized + Encode<M>,
{
    type Encode = T;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        (**self).encode(encoder)
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        (**self).size_hint()
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}
