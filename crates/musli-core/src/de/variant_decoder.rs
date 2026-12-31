use crate::{Allocator, Context};

use super::Decoder;

/// Trait governing how to decode a variant.
pub trait VariantDecoder<'de> {
    /// Context associated with the decoder.
    type Cx: Context<Error = Self::Error, Allocator = Self::Allocator>;
    /// Error associated with decoding.
    type Error;
    /// The allocator associated with the decoder.
    type Allocator: Allocator;
    /// The mode of the decoder.
    type Mode: 'static;
    /// The decoder to use for the variant tag.
    type DecodeTag<'this>: Decoder<
            'de,
            Cx = Self::Cx,
            Error = Self::Error,
            Allocator = Self::Allocator,
            Mode = Self::Mode,
        >
    where
        Self: 'this;
    /// The decoder to use for the variant value.
    type DecodeValue<'this>: Decoder<
            'de,
            Cx = Self::Cx,
            Error = Self::Error,
            Allocator = Self::Allocator,
            Mode = Self::Mode,
        >
    where
        Self: 'this;

    /// This is a type argument used to hint to any future implementor that they
    /// should be using the `#[musli::trait_defaults]` attribute macro when
    /// implementing [`VariantDecoder`].
    #[doc(hidden)]
    type __UseMusliVariantDecoderAttributeMacro;

    /// Access the context associated with the decoder.
    fn cx(&self) -> Self::Cx;

    /// Return the decoder for the first value in the pair.
    ///
    /// If this is a map the first value would be the key of the map, if this is
    /// a struct the first value would be the field of the struct.
    #[must_use = "Decoders must be consumed"]
    fn decode_tag(&mut self) -> Result<Self::DecodeTag<'_>, Self::Error>;

    /// Decode the second value in the pair..
    #[must_use = "Decoders must be consumed"]
    fn decode_value(&mut self) -> Result<Self::DecodeValue<'_>, Self::Error>;
}
