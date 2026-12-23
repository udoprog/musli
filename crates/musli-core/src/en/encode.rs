use crate::en::{Encoder, TryFastEncode};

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

    /// Whether the corresponding [`Decode`] implementation can read the type
    /// when it is bitwise encoded, regardless of what it contains.
    ///
    /// Types which add something to their bytes when they are not bitwise, like
    /// the length of an array, are only bitwise encoded if this is the case for
    /// what they contain.
    ///
    /// [`Decode`]: crate::Decode
    #[doc(hidden)]
    const IS_DECODE_BITWISE: bool = Self::IS_BITWISE_ENCODE;

    /// Whether [`encode`] writes the same bytes as when the type is bitwise
    /// encoded. This is not the case for an array, since it writes its length.
    ///
    /// [`encode`]: Encode::encode
    #[doc(hidden)]
    const IS_ENCODE_VERBATIM: bool = true;

    /// The underlying type being encoded.
    ///
    /// This is used to "peek through" types like references being encoded.
    type Encode: ?Sized + Encode<M>;

    /// Encode the given output.
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>;

    /// Encode something which is nested in another value, when the encoder could
    /// not bitwise encode `Self`.
    ///
    /// This is the same as [`encode`], except that a reference bitwise encodes
    /// what it refers to if possible. This can't be done in [`encode`], since it
    /// is also used where the bytes are never copied.
    ///
    /// [`encode`]: Encode::encode
    #[doc(hidden)]
    #[inline]
    fn encode_nested<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        self.encode(encoder)
    }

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
    fn encode_nested<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        encode_pointee(&**self, encoder)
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
    fn encode_nested<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        encode_pointee(&**self, encoder)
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

#[inline]
fn encode_pointee<T, E>(value: &T, encoder: E) -> Result<(), E::Error>
where
    T: ?Sized + Encode<E::Mode>,
    E: Encoder,
{
    match encoder.try_fast_encode(value)? {
        TryFastEncode::Ok => Ok(()),
        TryFastEncode::Unsupported(value, encoder) => T::encode_nested(value, encoder),
    }
}
