use crate::Allocator;

use super::Decode;

/// Decode to an owned value.
///
/// This is a simpler bound to use than `for<'de> Decode<'de, M, A>`, and is
/// what you want when a function needs to decode a value which doesn't borrow
/// from the input, such as when it is decoded from a temporary buffer.
///
/// # Examples
///
/// ```
/// use musli::alloc::Global;
/// use musli::mode::Binary;
/// use musli::{Decode, DecodeOwned, Encode};
///
/// #[derive(Encode, Decode)]
/// struct Data {
///     value: u32,
/// }
///
/// fn roundtrip<T>(value: &T) -> T
/// where
///     T: Encode<Binary> + DecodeOwned<Binary, Global>,
/// {
///     let bytes = musli::storage::to_vec(value).unwrap();
///     musli::storage::from_slice(&bytes[..]).unwrap()
/// }
///
/// assert_eq!(roundtrip(&Data { value: 42 }).value, 42);
/// ```
pub trait DecodeOwned<M, A>: for<'de> Decode<'de, M, A>
where
    A: Allocator,
{
}

impl<M, D, A> DecodeOwned<M, A> for D
where
    D: for<'de> Decode<'de, M, A>,
    A: Allocator,
{
}
