use proc_macro2::TokenStream;
use quote::quote;

use super::attr::Packing;
use super::build::{Body, Build, Field, FieldKind};
use super::{Mode, Only, Tokens};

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
///
/// A field can use a different mode in each direction. Its bytes can then only
/// be copied in both directions if this is the case in both modes, which either
/// derive can determine through the one trait it has access to.
///
/// This does not apply to a field which is zero-sized. All that matters for an
/// empty array is if its elements are bitwise encoded, which `Decode` does not
/// know if they use `#[musli(decode_with)]`. So only the mode of the direction
/// being derived is used.
pub(crate) fn packed<'a>(e: &Build<'a>, st: &Body<'a>) -> TokenStream {
    let Tokens {
        offset_of,
        size_of,
        needs_drop,
        ..
    } = e.tokens;

    if !matches!(st.packing, (_, Packing::Packed)) {
        return never(e.mode.only);
    }

    if !st.uses_traits(e.mode.only) {
        return never(e.mode.only);
    }

    let supports_other = st.uses_traits(e.mode.only.other());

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

    let mode_const = |f: &Field<'_>, mode: Mode<'_>, name: &TokenStream| {
        let ty = f.ty;
        let trait_t = mode.as_trait_t(&e.p.allocator);
        quote!(<#ty as #trait_t>::#name)
    };

    let field_const = |f: &Field<'a>, only: Only, name: &TokenStream| {
        let own = mode_const(f, e.field_mode(f), name);

        match e.other_mode(f) {
            Some(mode) if only != e.mode.only => {
                let ty = f.ty;
                let other = mode_const(f, mode, name);
                quote!((if #size_of::<#ty>() == 0 { #own } else { #other }))
            }
            _ => own,
        }
    };

    let all = |only: Only, name: TokenStream| {
        let fields = st.all_fields.iter().map(|f| field_const(f, only, &name));
        quote!(true #(&& #fields)*)
    };

    // Whether every field can be copied in both directions, in every mode that
    // it uses.
    let both = |a: TokenStream, b: TokenStream| {
        if !supports_other {
            return quote!(false);
        }

        let fields = st.all_fields.iter().map(|f| {
            let in_mode = |mode| {
                let a = mode_const(f, mode, &a);
                let b = mode_const(f, mode, &b);
                quote!(#a && #b)
            };

            let own = in_mode(e.field_mode(f));

            let Some(other) = e.other_mode(f).map(in_mode) else {
                return own;
            };

            let ty = f.ty;
            quote!(#own && (#size_of::<#ty>() == 0 || #other))
        });

        quote!(true #(&& #fields)*)
    };

    // Whether copying the struct can leave out an empty field with a default value.
    //
    // If a field has a custom path, `Decode` can't determine that the struct was
    // copied. It expects the empty field to be encoded, and only uses the default
    // value at the end of the input. The struct still has to be copied if that
    // changes the bytes which are read by the custom path.
    let leave_out_empty = if st.uses_traits(Only::Decode) {
        quote!(true)
    } else {
        let custom = st
            .all_fields
            .iter()
            .filter(|f| f.decode_kind == FieldKind::Custom)
            .map(|f| field_const(f, Only::Encode, &quote!(IS_ENCODE_VERBATIM)));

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

            let verbatim = field_const(f, only, &name);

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
            let encode = all(Only::Encode, quote!(IS_BITWISE_ENCODE));
            let both = both(quote!(IS_BITWISE_ENCODE), quote!(IS_DECODE_BITWISE));
            let verbatim_encode = verbatim(Only::Encode, quote!(IS_ENCODE_VERBATIM));

            quote! {
                const IS_BITWISE_ENCODE: bool = const {
                    let layout = #layout;
                    let encode = #encode;
                    let both = #both;
                    let verbatim = #verbatim_encode;
                    layout && encode && (both || verbatim)
                };

                const IS_DECODE_BITWISE: bool = const {
                    let both = #both;
                    <Self as #self_t>::IS_BITWISE_ENCODE && both
                };
            }
        }
        Only::Decode => {
            let decode = all(Only::Decode, quote!(IS_BITWISE_DECODE));
            let decode_full = all(Only::Decode, quote!(IS_BITWISE_DECODE_FULL));
            let both = both(quote!(IS_BITWISE_DECODE_FULL), quote!(IS_ENCODE_BITWISE));
            let verbatim_encode = verbatim(Only::Encode, quote!(IS_DECODE_VERBATIM));
            let verbatim_decode = verbatim(Only::Decode, quote!(IS_DECODE_VERBATIM));

            let encode = if supports_other {
                all(Only::Encode, quote!(IS_ENCODE_BITWISE))
            } else {
                quote!(false)
            };

            // An array of the struct has its length encoded unless
            // `IS_DECODE_BITWISE` is set, which it only is if every mode agrees.
            let same_mode = st.all_fields.iter().filter_map(|f| {
                e.other_mode(f)?;
                let ty = f.ty;
                Some(quote!(#size_of::<#ty>() == 0))
            });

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
                    let decode = #decode_full;
                    let both = #both;
                    let verbatim = #verbatim_decode #(&& #same_mode)*;
                    layout && decode && (both || verbatim)
                };

                const IS_ENCODE_BITWISE: bool = const {
                    let layout = #layout;
                    let encode = #encode;
                    let both = #both;
                    let verbatim = #verbatim_encode;
                    layout && encode && (both || verbatim)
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
