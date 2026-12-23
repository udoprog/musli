use crate::Allocator;

use super::Decoder;

/// Trait governing how types are decoded.
///
/// This is typically implemented automatically using the [`Decode` derive].
///
/// [`Decode` derive]: https://docs.rs/musli/latest/musli/_help/derives/
///
/// # Examples
///
/// ```
/// use musli::Decode;
///
/// #[derive(Decode)]
/// struct MyType {
///     data: [u32; 8],
/// }
/// ```
///
/// Implementing manually:
///
/// ```
/// use musli::{Allocator, Decode, Decoder};
///
/// struct MyType {
///     data: [u32; 8],
/// }
///
/// impl<'de, M, A> Decode<'de, M, A> for MyType
/// where
///     A: Allocator,
/// {
///     #[inline]
///     fn decode<D>(decoder: D) -> Result<Self, D::Error>
///     where
///         D: Decoder<'de>,
///     {
///         Ok(Self {
///             data: decoder.decode()?,
///         })
///     }
/// }
/// ```
///
/// # Owned bounds
///
/// To require a value which doesn't borrow from its input, use
/// [`DecodeOwned`] instead of writing `for<'de> Decode<'de, M, A>`. See its
/// documentation for how to use it.
///
/// [`DecodeOwned`]: crate::de::DecodeOwned
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be decoded in the mode `{M}` with the allocator `{A}`",
    note = "`{Self}` has to derive or implement `Decode`, or the field has to specify how to decode it with `#[musli(with = <path>)]`",
    note = "a custom mode is only supported by types which mention it, use `#[musli(mode = <path>, as = Binary)]` on the field or its container to decode it in a default mode instead"
)]
pub trait Decode<'de, M, A>: Sized
where
    A: Allocator,
{
    /// Whether the type is packed. Packed types can be bitwise copied if the
    /// representation of the serialization format is identical to the memory
    /// layout of the type.
    ///
    /// # Safety
    ///
    /// This is trusted by unsafe code even though setting it does not require
    /// `unsafe`. Leaving it as the default `false` or deriving [`Decode`] is
    /// always safe. If it's set to `true` without all of the following being
    /// the case, decoding the type is undefined behavior:
    ///
    /// * Every bit pattern is a valid value, since the bytes come from the input
    ///   and are not checked. This rules out types such as [`bool`], [`char`],
    ///   references, most enums, and anything containing them.
    /// * Any value can be made up from bytes without breaking an invariant which
    ///   unsafe code relies on, such as a pointer being valid. The type should
    ///   not implement [`Drop`].
    ///
    /// The type must also have the same bytes as what [`decode`] reads when
    /// numbers have a fixed width and the native byte order, so it can't have
    /// any padding, or it will decode into the wrong value.
    ///
    /// [`decode`]: Decode::decode
    #[doc(hidden)]
    const IS_BITWISE_DECODE: bool = false;

    /// Whether the corresponding [`Encode`] implementation is bitwise.
    ///
    /// Types which add something to their bytes when they are not bitwise, like
    /// the length of an array, are only bitwise decoded if this is the case for
    /// what they contain.
    ///
    /// [`Encode`]: crate::Encode
    #[doc(hidden)]
    const IS_ENCODE_BITWISE: bool = Self::IS_BITWISE_DECODE;

    /// Whether the type can be bitwise decoded if all of it is present.
    ///
    /// This differs from [`IS_BITWISE_DECODE`] for a type with fields which have
    /// a default value, since they might be absent at the end of the input. If
    /// it is `true`, the same requirements apply.
    ///
    /// [`IS_BITWISE_DECODE`]: Decode::IS_BITWISE_DECODE
    #[doc(hidden)]
    const IS_BITWISE_DECODE_FULL: bool = Self::IS_BITWISE_DECODE;

    /// Whether [`decode`] reads the same bytes as when the type is bitwise
    /// decoded. This is not the case for an array, since it reads its length.
    ///
    /// [`decode`]: Decode::decode
    #[doc(hidden)]
    const IS_DECODE_VERBATIM: bool = true;

    /// Decode the current value.
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>;
}
