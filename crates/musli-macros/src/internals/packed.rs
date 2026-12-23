use proc_macro2::TokenStream;
use quote::quote;

use super::attr::Packing;
use super::build::{Body, Build, Field, FieldKind};
use super::{Only, Tokens};

/// Construct the constants which determine if a type is bitwise.
///
/// A field such as an array has its length encoded unless the struct is
/// bitwise, so encoding and decoding have to agree on whether it is. They are
/// derived separately, so both use what is known about the other direction to
/// come to the same conclusion:
///
/// * If the bytes of every field can be copied in both directions, the struct is
///   bitwise encoded.
/// * Otherwise it only is if every field has the same bytes either way, since
///   the fields are then decoded one by one.
pub(crate) fn packed(e: &Build<'_>, st: &Body<'_>) -> TokenStream {
    let Tokens {
        offset_of,
        size_of,
        needs_drop,
        ..
    } = e.tokens;

    if !matches!(st.packing, (_, Packing::Packed)) {
        return never(e.mode.only);
    }

    // Constants of a field can only be used if it is known to implement the
    // trait, which it doesn't have to if it uses a custom path.
    let supports = |only: Only| {
        st.all_fields.iter().all(|f| match only {
            Only::Encode => f.encode_kind != FieldKind::Custom,
            Only::Decode => f.decode_kind != FieldKind::Custom,
        })
    };

    if !supports(e.mode.only) {
        return never(e.mode.only);
    }

    // We check that one field *strictly* follow the other. This means that even
    // if we have sneakily introduced fields, they have to be zero-sized to pass
    // this test.
    let offsets = st.all_fields.windows(2).filter_map(|w| {
        let [a, b] = w else {
            return None;
        };

        let ty = a.ty;
        let a = &a.member;
        let b = &b.member;
        Some(quote!(#offset_of!(Self, #a) + #size_of::<#ty>() == #offset_of!(Self, #b)))
    });

    let sizes = st.all_fields.iter().map(|f| {
        let ty = f.ty;
        quote!(#size_of::<#ty>())
    });

    let layout = quote! {
        !#needs_drop::<Self>() && #size_of::<Self>() == (0 #(+ #sizes)*) #(&& #offsets)*
    };

    let field_const = |f: &Field<'_>, name: &TokenStream| {
        let ty = f.ty;

        let mode = match f.as_mode {
            Some(path) => e.mode.with_path(path),
            None => e.mode,
        };

        let trait_t = mode.as_trait_t(&e.p.allocator);
        quote!(<#ty as #trait_t>::#name)
    };

    let all = |name: TokenStream| {
        let fields = st.all_fields.iter().map(|f| field_const(f, &name));
        quote!(true #(&& #fields)*)
    };

    // Whether copying the struct can leave out an empty field with a default value.
    //
    // If a field has a custom path, `Decode` can't determine that the struct was
    // copied. It expects the empty field to be encoded, and only uses the default
    // value at the end of the input. The struct still has to be copied if that
    // changes the bytes which are read by the custom path.
    let leave_out_empty = if supports(Only::Decode) {
        quote!(true)
    } else {
        let custom = st
            .all_fields
            .iter()
            .filter(|f| f.decode_kind == FieldKind::Custom)
            .map(|f| field_const(f, &quote!(IS_ENCODE_VERBATIM)));

        quote!(!(true #(&& #custom)*))
    };

    // Whether every field is encoded into the same bytes if the struct is not
    // bitwise.
    let verbatim = |only: Only, name: TokenStream| {
        let fields = st.all_fields.iter().filter_map(|f| {
            let (kind, other_kind) = match only {
                Only::Encode => (f.encode_kind, f.decode_kind),
                Only::Decode => (f.decode_kind, f.encode_kind),
            };

            // The length of an array is not encoded with a field encoding, and
            // what a custom path does in the other direction is not known.
            if kind == FieldKind::Encoding || other_kind == FieldKind::Custom {
                return None;
            }

            let verbatim = field_const(f, &name);

            // If there is nothing to copy, a field at the end of the input takes
            // its default value.
            if matches!(only, Only::Encode) && f.decode_optional {
                let ty = f.ty;

                return Some(quote! {
                    && (#verbatim || (#size_of::<#ty>() == 0 && #leave_out_empty))
                });
            }

            Some(quote!(&& #verbatim))
        });

        quote!(true #(#fields)*)
    };

    let self_t = e.mode.as_trait_t(&e.p.allocator);

    match e.mode.only {
        Only::Encode => {
            let encode = all(quote!(IS_BITWISE_ENCODE));
            let verbatim_encode = verbatim(Only::Encode, quote!(IS_ENCODE_VERBATIM));

            let decode = if supports(Only::Decode) {
                all(quote!(IS_DECODE_BITWISE))
            } else {
                quote!(false)
            };

            quote! {
                const IS_BITWISE_ENCODE: bool = const {
                    let layout = #layout;
                    let encode = #encode;
                    let decode = #decode;
                    let verbatim = #verbatim_encode;
                    layout && encode && (decode || verbatim)
                };

                const IS_DECODE_BITWISE: bool = const {
                    let decode = #decode;
                    <Self as #self_t>::IS_BITWISE_ENCODE && decode
                };
            }
        }
        Only::Decode => {
            let decode = all(quote!(IS_BITWISE_DECODE));
            let decode_full = all(quote!(IS_BITWISE_DECODE_FULL));
            let verbatim_encode = verbatim(Only::Encode, quote!(IS_DECODE_VERBATIM));
            let verbatim_decode = verbatim(Only::Decode, quote!(IS_DECODE_VERBATIM));

            let encode = if supports(Only::Encode) {
                all(quote!(IS_ENCODE_BITWISE))
            } else {
                quote!(false)
            };

            // Fields with a default value might be absent from the input, so
            // they have to be decoded one by one.
            let is_optional = st.all_fields.iter().any(|f| f.decode_optional);

            quote! {
                const IS_BITWISE_DECODE: bool = const {
                    let decode = #decode;
                    let optional = #is_optional;
                    <Self as #self_t>::IS_BITWISE_DECODE_FULL && decode && !optional
                };

                const IS_BITWISE_DECODE_FULL: bool = const {
                    let layout = #layout;
                    let encode = #encode;
                    let decode = #decode_full;
                    let verbatim = #verbatim_decode;
                    layout && decode && (encode || verbatim)
                };

                const IS_ENCODE_BITWISE: bool = const {
                    let layout = #layout;
                    let encode = #encode;
                    let decode = #decode_full;
                    let verbatim = #verbatim_encode;
                    layout && encode && (decode || verbatim)
                };
            }
        }
    }
}

/// Construct constants for a type which is never bitwise.
pub(crate) fn never(only: Only) -> TokenStream {
    match only {
        Only::Encode => quote!(
            const IS_BITWISE_ENCODE: bool = false;
        ),
        Only::Decode => quote!(
            const IS_BITWISE_DECODE: bool = false;
        ),
    }
}
