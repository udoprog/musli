//! Type that describe a mode of encoding.

/// The binary encoding mode.
///
/// The key of fields and variants are encoded by their index, as if
/// `#[musli(name(type = usize))]` was specified.
///
/// See [modes] for more.
///
/// [modes]: https://docs.rs/musli/latest/musli/_help/derives/index.html#modes
pub enum Binary {}

/// The text encoding mode.
///
/// The key of fields and variants are encoded by their name, as if
/// `#[musli(name(type = str))]` was specified.
///
/// See [modes] for more.
///
/// [modes]: https://docs.rs/musli/latest/musli/_help/derives/index.html#modes
pub enum Text {}

/// One of the default modes [`Binary`] and [`Text`], which every type is
/// expected to support.
///
/// This is used by code which has to do different things depending on which of
/// them is in use, but has no answer for custom modes. To use it from a custom
/// mode, change the mode with [`Encoder::with_mode`], [`Decoder::with_mode`], or
/// `#[musli(as = <path>)]` on a field or its container.
///
/// [`Encoder::with_mode`]: crate::Encoder::with_mode
/// [`Decoder::with_mode`]: crate::Decoder::with_mode
///
/// # Examples
///
/// ```
/// use musli::mode::{Binary, DefaultMode, Text};
///
/// assert!(!Binary::IS_TEXT);
/// assert!(Text::IS_TEXT);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not one of the default modes `Binary` and `Text`",
    note = "use `#[musli(mode = <path>, as = Binary)]` on a field or its container to change which mode it uses"
)]
pub trait DefaultMode: 'static + self::sealed::Sealed {
    /// Whether this is the [`Text`] mode.
    const IS_TEXT: bool;
}

impl DefaultMode for Binary {
    const IS_TEXT: bool = false;
}

impl DefaultMode for Text {
    const IS_TEXT: bool = true;
}

mod sealed {
    pub trait Sealed {}

    impl Sealed for super::Binary {}
    impl Sealed for super::Text {}
}
