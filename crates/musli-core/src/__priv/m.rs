//! Helper methods to report errors.

use core::fmt;

use crate::Context;

/// Report that an invalid variant tag was encountered.
#[inline]
pub fn invalid_variant_tag<C>(cx: C, type_name: &'static str, tag: impl fmt::Debug) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} received invalid variant tag {tag:?}"
        ))
    }

    inner(cx, type_name, &tag)
}

/// The value for the given tag could not be collected.
#[inline]
pub fn expected_tag<C>(cx: C, type_name: &'static str, tag: impl fmt::Debug) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
        cx.message(format_args!("Type {type_name} expected tag {tag:?}"))
    }

    inner(cx, type_name, &tag)
}

/// Trying to decode an uninhabitable type.
#[cold]
#[inline(never)]
pub fn uninhabitable<C>(cx: C, type_name: &'static str) -> C::Error
where
    C: Context,
{
    cx.message(format_args!(
        "Type {type_name} cannot be decoded since it's uninhabitable"
    ))
}

/// Encountered an unsupported field tag.
#[inline]
pub fn invalid_field_tag<C>(cx: C, type_name: &'static str, tag: impl fmt::Debug) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} received invalid field tag {tag:?}"
        ))
    }

    inner(cx, type_name, &tag)
}

/// Expected another field to decode.
#[inline]
pub fn expected_field_adjacent<C>(
    cx: C,
    type_name: &'static str,
    tag: impl fmt::Debug,
    content: impl fmt::Debug,
) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(
        cx: C,
        type_name: &'static str,
        tag: &dyn fmt::Debug,
        content: &dyn fmt::Debug,
    ) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} expected adjacent field {tag:?} or {content:?}"
        ))
    }

    inner(cx, type_name, &tag, &content)
}

/// Missing adjacent tag when decoding.
#[inline]
pub fn missing_adjacent_tag<C>(cx: C, type_name: &'static str, tag: impl fmt::Debug) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} is missing adjacent tag {tag:?}"
        ))
    }

    inner(cx, type_name, &tag)
}

/// Encountered an unsupported field tag.
#[inline]
pub fn invalid_field_string_tag<C>(
    cx: C,
    type_name: &'static str,
    field: impl fmt::Debug,
) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(cx: C, type_name: &'static str, field: &dyn fmt::Debug) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} received invalid field tag {field:?}"
        ))
    }

    inner(cx, type_name, &field)
}

/// Missing variant field required to decode.
#[cold]
#[inline(never)]
pub fn tagged_enum_unsupported<C>(cx: C, type_name: &'static str) -> C::Error
where
    C: Context,
{
    cx.message(format_args!(
        "Encoding format does not support decoding type {type_name} as a tagged enum"
    ))
}

/// Missing variant field required to decode.
#[inline]
pub fn missing_variant_field<C>(cx: C, type_name: &'static str, tag: impl fmt::Debug) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(cx: C, type_name: &'static str, tag: &dyn fmt::Debug) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} is missing variant field {tag:?}"
        ))
    }

    inner(cx, type_name, &tag)
}

/// Encountered an unsupported variant field.
#[inline]
pub fn invalid_variant_field_tag<C>(
    cx: C,
    type_name: &'static str,
    variant: impl fmt::Debug,
    tag: impl fmt::Debug,
) -> C::Error
where
    C: Context,
{
    #[cold]
    #[inline(never)]
    fn inner<C: Context>(
        cx: C,
        type_name: &'static str,
        variant: &dyn fmt::Debug,
        tag: &dyn fmt::Debug,
    ) -> C::Error {
        cx.message(format_args!(
            "Type {type_name} received invalid variant field tag {tag:?} for variant {variant:?}",
        ))
    }

    inner(cx, type_name, &variant, &tag)
}

/// Untagged enum could not be decoded.
#[cold]
#[inline(never)]
pub fn untagged_mismatch<C>(cx: C, type_name: &'static str) -> C::Error
where
    C: Context,
{
    cx.message(format_args!("No variant of {type_name} could be decoded"))
}

/// Flattened field decoding is not supported by the format.
#[cold]
#[inline(never)]
pub fn flatten_unsupported<C>(cx: C, type_name: &'static str) -> C::Error
where
    C: Context,
{
    cx.message(format_args!(
        "Encoding format does not support decoding flattened fields in type {type_name}"
    ))
}
