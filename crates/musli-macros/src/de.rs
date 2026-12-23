use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use syn::Token;
use syn::punctuated::Punctuated;

use crate::expander::{Name, NameMethod, StructKind, UnsizedMethod};
use crate::internals::attr::{EnumTagging, Packing};
use crate::internals::build::{self, Body, Build, BuildData, Enum, Field, FieldKind, Variant};
use crate::internals::{Only, Result, Tokens};

struct Ctxt<'a> {
    ctx_var: &'a Ident,
    decoder_var: &'a Ident,
    name_var: &'a Ident,
    d_param: &'a Ident,
    trace: bool,
    trace_body: bool,
}

pub(crate) fn expand_decode_entry(b: &Build<'_>) -> Result<TokenStream> {
    b.cx.reset();

    let ctx_var = b.cx.ident("ctx");
    let decoder_var = b.cx.ident("decoder");
    let tag_var = b.cx.ident("tag");
    let d_param = b.cx.type_with_span("D", Span::call_site());

    let cx = Ctxt {
        ctx_var: &ctx_var,
        decoder_var: &decoder_var,
        name_var: &tag_var,
        d_param: &d_param,
        trace: true,
        trace_body: true,
    };

    let Tokens {
        allocator_t,
        context_t,
        result,
        decode_t,
        decoder_t,
        try_fast_decode,
        ..
    } = b.tokens;

    let packed;

    let body = match &b.data {
        BuildData::Struct(st) => {
            packed = crate::internals::packed(b, st);
            decode_struct(&cx, b, st)?
        }
        BuildData::Enum(en) => {
            packed = crate::internals::never(Only::Decode);
            decode_enum(&cx, b, en)?
        }
    };

    if b.cx.has_errors() {
        return Err(());
    }

    // Figure out which lifetime to use for what. We use the first lifetime in
    // the type (if any is available) as the decoder lifetime. Else we generate
    // a new anonymous lifetime `'de` to use for the `Decode` impl.
    let mut generics = b.input.generics.clone();
    let type_ident = &b.input.ident;

    let lt = &b.p.lt;

    if !b.p.lt_exists {
        generics
            .params
            .push(syn::GenericParam::Lifetime(syn::LifetimeParam {
                attrs: Vec::new(),
                lifetime: lt.clone(),
                colon_token: None,
                bounds: Punctuated::new(),
            }));
    }

    let allocator_ident = &b.p.allocator_ident;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);

    if !b.p.allocator_fixed && !b.p.allocator_exists {
        generics
            .params
            .push(syn::GenericParam::Type(allocator_ident.clone().into()));

        generics
            .make_where_clause()
            .predicates
            .push(syn::parse_quote!(#allocator_ident: #allocator_t));
    }

    if !b.bounds.is_empty() || !b.decode_bounds.is_empty() {
        generics.make_where_clause().predicates.extend(
            b.bounds
                .iter()
                .chain(b.decode_bounds.iter())
                .flat_map(|(_, v)| v.as_predicate())
                .cloned(),
        );
    }

    let existing_bounds = build::existing_bounds(b.decode_bounds, b.p.extra_idents());

    for t in b.input.generics.type_params() {
        if existing_bounds.contains(&t.ident) {
            continue;
        }

        let bounds = b
            .param_modes(&t.ident)
            .into_iter()
            .map(|mode| -> syn::TypeParamBound {
                syn::parse_quote!(#decode_t<#lt, #mode, #allocator>)
            })
            .collect::<Punctuated<_, _>>();

        generics
            .make_where_clause()
            .predicates
            .push(syn::WherePredicate::Type(syn::PredicateType {
                attrs: Vec::new(),
                lifetimes: None,
                bounded_ty: syn::Type::Path(syn::TypePath {
                    attrs: Vec::new(),
                    qself: None,
                    path: syn::Path::from(syn::PathSegment::from(t.ident.clone())),
                }),
                colon_token: <Token![:]>::default(),
                bounds,
            }));
    }

    let (impl_generics, _, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    let mut attributes = Vec::<syn::Attribute>::new();

    if cfg!(not(feature = "verbose")) {
        attributes.push(syn::parse_quote!(#[allow(clippy::just_underscores_and_digits)]));
    }

    Ok(quote! {
        const _: () = {
            #[automatically_derived]
            #(#attributes)*
            impl #impl_generics #decode_t<#lt, #mode_ident, #allocator> for #type_ident #type_generics
            #where_clause
            {
                #packed

                #[inline]
                fn decode<#d_param>(#decoder_var: #d_param) -> #result<Self, <#d_param as #decoder_t<#lt>>::Error>
                where
                    #d_param: #decoder_t<#lt, Mode = #mode_ident, Allocator = #allocator>,
                {
                    let #ctx_var = #decoder_t::cx(&#decoder_var);

                    let #decoder_var = match #decoder_t::try_fast_decode(#decoder_var)? {
                        #try_fast_decode::Ok(value) => return #result::Ok(value),
                        #try_fast_decode::Unsupported(#decoder_var) => #decoder_var,
                        _ => return #result::Err(#context_t::message(#ctx_var, "Fast decoding failed")),
                    };

                    #body
                }
            }
        };
    })
}

fn decode_struct(cx: &Ctxt<'_>, b: &Build<'_>, st: &Body<'_>) -> Result<TokenStream> {
    let Tokens { result, .. } = b.tokens;

    let body = match (st.kind, st.packing) {
        (_, (_, Packing::Transparent)) => decode_transparent(cx, b, st)?,
        (_, (_, Packing::Packed)) => decode_packed(cx, b, st)?,
        (StructKind::Empty, _) => decode_empty(cx, b, st)?,
        (_, (_, Packing::Tagged)) => decode_tagged(cx, b, st, None, None)?,
        (_, (_, Packing::Untagged)) => return Err(()),
    };

    Ok(quote!(#result::Ok({ #body })))
}

fn decode_enum(cx: &Ctxt<'_>, b: &Build<'_>, en: &Enum<'_>) -> Result<TokenStream> {
    let Ctxt { ctx_var, .. } = *cx;

    let Tokens {
        messages, result, ..
    } = b.tokens;

    let type_name = en.name.value;

    // Trying to decode an uninhabitable type.
    if en.variants.is_empty() {
        return Ok(quote!(#result::Err(#messages::uninhabitable(#ctx_var, #type_name))));
    }

    match (&en.enum_tagging, en.packing) {
        (EnumTagging::Empty, (_, _)) => decode_empty_enum(cx, b, en),
        (EnumTagging::Default, (_, Packing::Untagged)) => decode_untagged_enum(cx, b, en),
        (EnumTagging::Default, (_, _)) => decode_default_enum(cx, b, en),
        (EnumTagging::Internal { tag }, (_, _)) => decode_internal(cx, b, en, tag),
        (EnumTagging::Adjacent { tag, content }, (_, _)) => {
            decode_adjacent(cx, b, en, tag, content)
        }
    }
}

fn decode_empty_enum(cx: &Ctxt<'_>, b: &Build<'_>, en: &Enum<'_>) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        decoder_t,
        messages,
        result,
        ..
    } = b.tokens;

    let type_name = en.name.value;

    let value_var = b.cx.ident("value");

    let mut arms = Vec::new();

    for v in &en.variants {
        let path = &v.st.path;
        let pat = sized_arm(b, v.pattern, &v.name);
        arms.push(quote!(#pat => #result::Ok(#path {})));
    }

    match en.fallback {
        Some(ident) => {
            arms.push(quote!(_ => #result::Ok(Self::#ident {})));
        }
        None => {
            arms.push(quote!(#value_var => #result::Err(#messages::invalid_variant_tag(#ctx_var, #type_name, &#value_var))));
        }
    }

    let decode;

    match en.name.method {
        NameMethod::Sized => {
            let decode_t_decode = &b.decode_t_decode;
            let name_type = &en.name.ty;

            decode = quote! {{
                let #value_var: #name_type = #decode_t_decode(#decoder_var)?;

                match #value_var { #(#arms,)* }
            }};
        }
        NameMethod::Unsized(method) => {
            let method = method.as_method_name();
            let visit_type = &en.name.ty;

            decode = quote! {
                #decoder_t::#method(#decoder_var, |#value_var: &#visit_type| {
                    match #value_var { #(#arms,)* }
                })
            };
        }
    }

    Ok(decode)
}

fn decode_untagged_enum(cx: &Ctxt<'_>, b: &Build<'_>, en: &Enum<'_>) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        d_param,
        ..
    } = *cx;

    let Tokens {
        context_t,
        result,
        option,
        messages,
        decoder_t,
        ..
    } = b.tokens;

    let lt = &b.p.lt;

    let output_var = b.cx.ident("output");
    let result_var = b.cx.ident("result");
    let mark_var = b.cx.ident("mark");

    let type_name = en.name.value;

    let enter = cx.trace.then(|| {
        quote! {
            #context_t::enter_enum(#ctx_var, #type_name);
        }
    });

    let leave = cx.trace.then(|| {
        quote! {
            #context_t::leave_enum(#ctx_var);
        }
    });

    let index_var = b.cx.ident("index");

    // Each variant is probed through a clone of the decoder, since a failed
    // attempt must not consume any input. Once the matching variant is known it
    // is decoded again through the original decoder, so that the input is
    // actually consumed by the value which was decoded.
    let mut probes = Vec::new();
    let mut commits = Vec::new();

    for (index, v) in en.variants.iter().enumerate() {
        let decode = decode_struct(cx, b, &v.st)?;
        let index = syn::Index::from(index);

        probes.push(quote! {
            if let #option::Some(#decoder_var) = #decoder_t::try_clone(&#decoder_var) {
                #context_t::restore(#ctx_var, &#mark_var);

                let #result_var: #result<_, <#d_param as #decoder_t<#lt>>::Error> = (|| #decode)();

                if #result::is_ok(&#result_var) {
                    break 'index #index;
                }
            }
        });

        commits.push(quote! {
            #index => {
                #context_t::restore(#ctx_var, &#mark_var);
                (|| #decode)()?
            }
        });
    }

    let decode = quote! {{
        #enter

        let #mark_var = #context_t::mark(#ctx_var);

        let #index_var: usize = 'index: {
            #(#probes)*

            return #result::Err(#messages::untagged_mismatch(#ctx_var, #type_name));
        };

        let #output_var: Self = match #index_var {
            #(#commits)*
            _ => return #result::Err(#messages::untagged_mismatch(#ctx_var, #type_name)),
        };

        #leave
        #result::Ok(#output_var)
    }};

    Ok(decode)
}

fn decode_default_enum(cx: &Ctxt<'_>, b: &Build<'_>, en: &Enum<'_>) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        context_t,
        decoder_t,
        result,
        variant_decoder_t,
        ..
    } = b.tokens;

    let body_decoder_var = b.cx.ident("body_decoder");
    let output_var = b.cx.ident("output");
    let variant_decoder_var = b.cx.ident("variant_decoder");
    let variant_tag_var = b.cx.ident("variant_tag");
    let tag_static = b.cx.ident("TAG");

    let content = quote!(#variant_decoder_t::decode_value(#variant_decoder_var)?);

    let (decode_name, output_enum, name_type, output_arms, fallback) =
        decode_variant_name(cx, b, en, &variant_decoder_var, &variant_tag_var, &content)?;

    let arms = output_arms.iter().flat_map(|(v, pat, tag_value)| {
        let name = v.st.name.value;

        let decode = decode_variant(cx, b, v, &body_decoder_var, &variant_tag_var, None).ok()?;

        let enter = cx.trace.then(|| {
            let formatted_tag = en.name.name_format(&tag_static);
            let tag_type = en.name.ty();

            quote! {
                static #tag_static: #tag_type = #tag_value;
                #context_t::enter_variant(#ctx_var, #name, #formatted_tag);
            }
        });

        let leave = cx.trace.then(|| {
            quote! {
                #context_t::leave_variant(#ctx_var);
            }
        });

        Some(quote! {
            #pat => {
                #enter

                let #body_decoder_var = #variant_decoder_t::decode_value(#variant_decoder_var)?;
                let #output_var = #decode;

                #leave
                #output_var
            }
        })
    });

    let enter = cx.trace.then(|| {
        let type_name = en.name.value;

        quote! {
            #context_t::enter_enum(#ctx_var, #type_name);
        }
    });

    let leave = cx.trace.then(|| {
        quote! {
            #context_t::leave_enum(#ctx_var);
        }
    });

    let decode = quote! {{
        #output_enum
        #enter

        let #output_var = #decoder_t::decode_variant(#decoder_var, move |#variant_decoder_var| {
            let #variant_tag_var: #name_type = {
                let mut #variant_decoder_var = #variant_decoder_t::decode_tag(#variant_decoder_var)?;
                #decode_name?
            };

            let #output_var = match #variant_tag_var {
                #(#arms,)*
                #fallback
            };

            #result::Ok(#output_var)
        })?;

        #leave
        #result::Ok(#output_var)
    }};

    Ok(decode)
}

fn decode_internal(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    en: &Enum<'_>,
    tag: &Name<'_, syn::Expr>,
) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        collect_string,
        context_t,
        decoder_t,
        entry_decoder_t,
        map_decoder_t,
        messages,
        option,
        result,
        skip_field,
        ..
    } = b.tokens;

    let type_name = en.name.value;

    let entry_var = b.cx.ident("entry");
    let field_name = b.cx.ident("field_name");
    let field_name_var = b.cx.ident("field_name");
    let field_var = b.cx.ident("field");
    let outcome_type = b.cx.type_with_span("Outcome", Span::call_site());
    let buf_type = b.cx.type_with_span("B", Span::call_site());
    let output_var = b.cx.ident("output");
    let struct_var = b.cx.ident("st");
    let value_var = b.cx.ident("value");
    let variant_decoder_var = b.cx.ident("variant_decoder");
    let variant_tag_var = b.cx.ident("variant_tag");
    let tag_static = b.cx.ident("TAG");
    let mark_var = b.cx.ident("mark");
    let tag_index_var = b.cx.ident("tag_index");

    let tag_entry = TagEntry {
        tag,
        index_var: &tag_index_var,
    };

    // Set if any variant has to know which entry the tag is.
    let mut uses_tag_index = false;

    let (decode_name, output_enum, name_type, output_arms, fallback) = decode_variant_name(
        cx,
        b,
        en,
        &variant_decoder_var,
        &variant_tag_var,
        decoder_var,
    )?;

    let tag_value = tag.value;

    let mut arms = Vec::with_capacity(output_arms.len());

    for (v, pat, tag_value) in &output_arms {
        let name = v.st.name.value;

        let is_tagged = matches!(
            (v.st.kind, v.st.packing),
            (
                StructKind::Indexed(..) | StructKind::Named,
                (_, Packing::Tagged)
            )
        );

        let tag_entry = (is_tagged && tag_entry.differs_from(&v.st)).then_some(&tag_entry);

        let Ok(decode) = decode_variant(cx, b, v, decoder_var, &variant_tag_var, tag_entry) else {
            continue;
        };

        uses_tag_index |= tag_entry.is_some();

        let enter = cx.trace.then(|| {
            let formatted_tag = en.name.name_format(&tag_static);
            let tag_type = en.name.ty();

            quote! {
                static #tag_static: #tag_type = #tag_value;
                #context_t::enter_variant(#ctx_var, #name, #formatted_tag);
            }
        });

        let leave = cx.trace.then(|| {
            quote! {
                #context_t::leave_variant(#ctx_var);
            }
        });

        arms.push(quote! {
            #pat => {
                #enter

                let #output_var = #decode;

                #leave
                #output_var
            }
        });
    }

    let outcome_enum;
    let decode_match;

    match tag.method {
        NameMethod::Sized => {
            let decode_t_decode = &b.decode_t_decode;

            outcome_enum = None;

            let tag_type = &tag.ty;
            let tag_arm = sized_arm(b, None, tag_value);

            decode_match = quote! {
                let #value_var: #tag_type = #decode_t_decode(#field_name_var)?;

                match #value_var {
                    #tag_arm => {
                        break #entry_decoder_t::decode_value(#entry_var)?;
                    }
                    #field_var => {
                        if #skip_field(#entry_var)? {
                            return #result::Err(#messages::invalid_field_tag(#ctx_var, #type_name, &#field_var));
                        }
                    }
                }
            };
        }
        NameMethod::Unsized(method) => {
            outcome_enum = Some(quote! {
                enum #outcome_type<#buf_type> { Tag, Skip(#buf_type) }
            });

            let visit_type = &tag.ty;
            let method = method.as_method_name();
            let format_value_var = tag.name_format(&value_var);
            let tag_arm = sized_arm(b, None, tag_value);

            let decode_outcome = quote! {
                #decoder_t::#method(#field_name_var, |#value_var: &#visit_type| {
                    #result::Ok(match #value_var {
                        #tag_arm => #outcome_type::Tag,
                        #value_var => {
                            #outcome_type::Skip(#collect_string(#ctx_var, #format_value_var)?)
                        }
                    })
                })?
            };

            decode_match = quote! {{
                let #field_name_var = #decode_outcome;

                match #field_name_var {
                    #outcome_type::Tag => {
                        break #entry_decoder_t::decode_value(#entry_var)?;
                    }
                    #outcome_type::Skip(#field_name) => {
                        if #skip_field(#entry_var)? {
                            return #result::Err(#messages::invalid_field_string_tag(#ctx_var, #type_name, #field_name));
                        }
                    }
                }
            }};
        }
    };

    let enter = cx.trace.then(|| {
        quote! {
            #context_t::enter_enum(#ctx_var, #type_name);
        }
    });

    let leave = cx.trace.then(|| {
        quote! {
            #context_t::leave_enum(#ctx_var);
        }
    });

    let tag_index = uses_tag_index.then(|| {
        quote! {
            let mut #tag_index_var = 0usize;
        }
    });

    let next_tag_index = uses_tag_index.then(|| {
        quote! {
            #tag_index_var = #tag_index_var.wrapping_add(1);
        }
    });

    let tag_static_value = tag.expr(tag_static.clone());
    let tag_type = tag.ty();

    let decode = quote! {{
        static #tag_static: #tag_type = #tag_value;

        #output_enum
        #outcome_enum

        #enter

        let #mark_var = #context_t::mark(#ctx_var);

        let #option::Some(#struct_var) = #decoder_t::try_clone(&#decoder_var) else {
            return #result::Err(#messages::tagged_enum_unsupported(#ctx_var, #type_name));
        };

        #tag_index

        let #variant_tag_var: #name_type = #decoder_t::decode_map(#struct_var, |#struct_var| {
            let #variant_decoder_var = loop {
                let #option::Some(mut #entry_var) = #map_decoder_t::decode_entry(#struct_var)? else {
                    return #result::Err(#messages::missing_variant_field(#ctx_var, #type_name, #tag_static_value));
                };

                let #field_name_var = #entry_decoder_t::decode_key(&mut #entry_var)?;

                #decode_match

                #next_tag_index
            };

            #decode_name
        })?;

        // The variant is decoded from the start of the map again.
        #context_t::restore(#ctx_var, &#mark_var);

        let #output_var = match #variant_tag_var {
            #(#arms,)*
            #fallback
        };

        #leave
        #result::Ok(#output_var)
    }};

    Ok(decode)
}

fn decode_adjacent(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    en: &Enum<'_>,
    tag: &Name<'_, syn::Expr>,
    content: &Name<'_, syn::Expr>,
) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        name_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        collect_string,
        context_t,
        decoder_t,
        entry_decoder_t,
        map_decoder_t,
        messages,
        option,
        result,
        skip_field,
        ..
    } = b.tokens;

    let body_decoder_var = b.cx.ident("body_decoder");
    let entry_var = b.cx.ident("entry");
    let field_name = b.cx.ident("field_name");
    let field_name_var = b.cx.ident("field_name");
    let field_var = b.cx.ident("field");
    let is_fallback_var = b.cx.ident("is_fallback");
    let outcome_type = b.cx.type_with_span("Outcome", Span::call_site());
    let buf_type = b.cx.type_with_span("B", Span::call_site());
    let outcome_var = b.cx.ident("outcome");
    let output_var = b.cx.ident("output");
    let struct_decoder_var = b.cx.ident("struct_decoder");
    let struct_hint_static = b.cx.ident("STRUCT_HINT");
    let value_var = b.cx.ident("value");
    let variant_decoder_var = b.cx.ident("variant_decoder");
    let variant_tag_var = b.cx.ident("variant_tag");
    let tag_static = b.cx.ident("TAG");
    let content_static = b.cx.ident("CONTENT");

    let type_name = en.name.value;

    let (decode_name, output_enum, name_type, output_arms, fallback) = decode_variant_name(
        cx,
        b,
        en,
        &variant_decoder_var,
        &variant_tag_var,
        &body_decoder_var,
    )?;

    // An unknown variant might not have any content, in which case there is
    // nothing to skip over.
    let missing_content = en.fallback.map(|ident| {
        let known = output_arms
            .iter()
            .filter(|(v, _, _)| v.ident != ident)
            .map(|(_, pat, _)| quote!(#pat => false));

        quote! {
            if let #option::Some(#variant_tag_var) = #name_var {
                let #is_fallback_var = match #variant_tag_var {
                    #(#known,)*
                    _ => true,
                };

                if #is_fallback_var {
                    break #result::Ok(Self::#ident {});
                }
            }
        }
    });

    let tag_value = tag.value;
    let content_value = content.value;

    let arms = output_arms.iter().flat_map(|(v, pat, tag_value)| {
        let name = v.st.name.value;

        let decode = decode_variant(cx, b, v, &body_decoder_var, &variant_tag_var, None).ok()?;

        let enter = cx.trace.then(|| {
            let formatted_tag = en.name.name_format(&tag_static);
            let tag_type = en.name.ty();

            quote! {
                static #tag_static: #tag_type = #tag_value;
                #context_t::enter_variant(#ctx_var, #name, #formatted_tag);
            }
        });

        let leave = cx.trace.then(|| {
            quote! {
                #context_t::leave_variant(#ctx_var);
            }
        });

        Some(quote! {
            #pat => {
                #enter
                let #output_var = #decode;
                #leave
                #output_var
            }
        })
    });

    let decode_t_decode = &b.decode_t_decode;

    let outcome_enum;
    let decode_match;

    match tag.method {
        NameMethod::Sized => {
            let value_type = &tag.ty;
            let tag_arm = sized_arm(b, None, tag_value);
            let content_arm = sized_arm(b, None, content_value);

            outcome_enum = None;

            decode_match = quote! {
                let #value_var: #value_type = #decode_t_decode(#field_name_var)?;

                match #value_var {
                    #tag_arm => {
                        let #variant_decoder_var = #entry_decoder_t::decode_value(#entry_var)?;
                        let #variant_tag_var: #name_type = #decode_name?;
                        #name_var = #option::Some(#variant_tag_var);
                    }
                    #content_arm => {
                        let #option::Some(#variant_tag_var) = #name_var else {
                            return #result::Err(#messages::missing_adjacent_tag(#ctx_var, #type_name, &#tag_value));
                        };

                        let #body_decoder_var = #entry_decoder_t::decode_value(#entry_var)?;

                        break #result::Ok(match #variant_tag_var {
                            #(#arms,)*
                            #fallback
                        });
                    }
                    #field_var => {
                        if #skip_field(#entry_var)? {
                            return #result::Err(#messages::invalid_field_tag(#ctx_var, #type_name, &#field_var));
                        }
                    }
                }
            };
        }
        NameMethod::Unsized(method) => {
            let visit_type = &tag.ty;
            let format_value_var = tag.name_format(&value_var);
            let method = method.as_method_name();
            let tag_arm = sized_arm(b, None, tag_value);
            let content_arm = sized_arm(b, None, content_value);

            outcome_enum = Some(quote! {
                enum #outcome_type<#buf_type> { Tag, Content, Skip(#buf_type) }
            });

            decode_match = quote! {
                let #outcome_var = #decoder_t::#method(#field_name_var, |#value_var: &#visit_type| {
                    #result::Ok(match #value_var {
                        #tag_arm => #outcome_type::Tag,
                        #content_arm => #outcome_type::Content,
                        #value_var => {
                            #outcome_type::Skip(#collect_string(#ctx_var, #format_value_var)?)
                        }
                    })
                })?;

                match #outcome_var {
                    #outcome_type::Tag => {
                        let #variant_decoder_var = #entry_decoder_t::decode_value(#entry_var)?;
                        #name_var = #option::Some(#decode_name?);
                    }
                    #outcome_type::Content => {
                        let #option::Some(#variant_tag_var) = #name_var else {
                            return #result::Err(#messages::missing_adjacent_tag(#ctx_var, #type_name, &#tag_value));
                        };

                        let #body_decoder_var = #entry_decoder_t::decode_value(#entry_var)?;

                        break #result::Ok(match #variant_tag_var {
                            #(#arms,)*
                            #fallback
                        });
                    }
                    #outcome_type::Skip(#field_name) => {
                        if #skip_field(#entry_var)? {
                            return #result::Err(#messages::invalid_field_string_tag(#ctx_var, #type_name, #field_name));
                        }
                    }
                }
            };
        }
    };

    let enter = cx.trace.then(|| {
        quote! {
            #context_t::enter_enum(#ctx_var, #type_name);
        }
    });

    let leave = cx.trace.then(|| {
        quote! {
            #context_t::leave_enum(#ctx_var);
        }
    });

    let tag_value_type = tag.ty();
    let content_value_type = content.ty();

    let decode = quote! {{
        static #tag_static: #tag_value_type = #tag_value;
        static #content_static: #content_value_type = #content_value;

        #output_enum
        #outcome_enum

        static #struct_hint_static: usize = 2;

        #enter

        #decoder_t::decode_map_hint(#decoder_var, #struct_hint_static, move |#struct_decoder_var| {
            let mut #name_var: #option<#name_type> = #option::None;

            let #output_var = loop {
                let #option::Some(mut #entry_var) = #map_decoder_t::decode_entry(#struct_decoder_var)? else {
                    #missing_content
                    return #result::Err(#messages::expected_field_adjacent(#ctx_var, #type_name, &#tag_static, &#content_static));
                };

                let #field_name_var = #entry_decoder_t::decode_key(&mut #entry_var)?;

                #decode_match
            };

            #leave
            #result::Ok(#output_var)
        })?
    }};

    Ok(decode)
}

/// Decode the name of a variant.
///
/// The `content` expression is the decoder for the content of the variant, which
/// is skipped over if the fallback variant is used.
fn decode_variant_name<'a>(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    en: &'a Enum<'a>,
    variant_decoder_var: &syn::Ident,
    variant_tag_var: &syn::Ident,
    content: &dyn ToTokens,
) -> Result<(
    TokenStream,
    TokenStream,
    syn::Type,
    Vec<(&'a Variant<'a>, OutputArm<'a>, &'a syn::Expr)>,
    TokenStream,
)> {
    let Ctxt { ctx_var, .. } = *cx;

    let Tokens {
        fmt,
        option,
        result,
        messages,
        skip,
        ..
    } = b.tokens;

    let type_name = en.name.value;

    let decode_name;
    let output_enum;
    let name_type;
    let mut output_arms = Vec::new();

    let mut fallback = match en.fallback {
        Some(ident) => {
            quote! {{
                if #skip(#content)? {
                    return #result::Err(#messages::invalid_variant_tag(#ctx_var, #type_name, &#variant_tag_var));
                }

                Self::#ident {}
            }}
        }
        None => quote! {
            return #result::Err(#messages::invalid_variant_tag(#ctx_var, #type_name, &#variant_tag_var))
        },
    };

    match en.name.method {
        NameMethod::Sized => {
            for v in &en.variants {
                let arm = sized_arm(b, v.pattern, &v.name);
                output_arms.push((v, OutputArm::Sized(arm), &v.name));
            }

            let decode_t_decode = &b.decode_t_decode;

            decode_name = quote!(#decode_t_decode(#variant_decoder_var));
            output_enum = TokenStream::default();
            fallback = quote!(_ => #fallback);
            name_type = en.name.ty.clone();
        }
        NameMethod::Unsized(method) => {
            let mut variants = Vec::new();
            let output_type = b.cx.type_with_span("VariantTag", b.input.ident.span());

            for v in &en.variants {
                let (pat, variant) =
                    unsized_arm(b, v.span, v.index, &v.name, v.pattern, &output_type);

                output_arms.push((v, OutputArm::Unsized(pat), &v.name));
                variants.push(variant);
            }

            decode_name = decode_unsized(b, &variants, method, &en.name, variant_decoder_var);

            let fmt_debug = variants.iter().map(|o| {
                let variant = &o.variant;
                let name = o.name;
                quote!(#output_type::#variant => #fmt::Debug::fmt(&#name, f))
            });

            let variants = variants.iter().map(|o| &o.variant);

            output_enum = quote! {
                enum #output_type { #(#variants,)* }

                impl #fmt::Debug for #output_type {
                    #[inline]
                    fn fmt(&self, f: &mut #fmt::Formatter<'_>) -> #fmt::Result {
                        match *self { #(#fmt_debug,)* }
                    }
                }
            };

            fallback = quote!(#option::None => { #fallback });
            name_type = syn::parse_quote!(#option<#output_type>);
        }
    }

    Ok((decode_name, output_enum, name_type, output_arms, fallback))
}

/// The entry of an internally tagged enum which holds the tag.
struct TagEntry<'a> {
    /// The key of the entry.
    tag: &'a Name<'a, syn::Expr>,
    /// Variable holding the index of the entry.
    index_var: &'a Ident,
}

impl TagEntry<'_> {
    /// Test if the key has another type than the names of the fields in `st`,
    /// in which case it cannot be decoded as one of them.
    fn differs_from(&self, st: &Body<'_>) -> bool {
        self.tag.ty != st.name.ty
    }
}

/// Decode a variant.
///
/// If `tag_entry` is specified, the entry is stepped over when the fields of
/// the variant are decoded.
fn decode_variant(
    cx: &Ctxt<'_>,
    b: &Build,
    v: &Variant<'_>,
    decoder_var: &Ident,
    variant_tag: &Ident,
    tag_entry: Option<&TagEntry<'_>>,
) -> Result<TokenStream, ()> {
    let cx = Ctxt {
        decoder_var,
        trace_body: false,
        ..*cx
    };

    match (v.st.kind, v.st.packing) {
        (_, (_, Packing::Transparent)) => decode_transparent(&cx, b, &v.st),
        (_, (_, Packing::Packed)) => decode_packed(&cx, b, &v.st),
        (StructKind::Empty, _) => decode_empty(&cx, b, &v.st),
        (_, (_, Packing::Tagged)) => decode_tagged(&cx, b, &v.st, Some(variant_tag), tag_entry),
        (_, (_, Packing::Untagged)) => Err(()),
    }
}

/// Decode something empty.
fn decode_empty(cx: &Ctxt, b: &Build<'_>, st: &Body<'_>) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        context_t,
        decoder_t,
        result,
        ..
    } = b.tokens;

    let Body {
        path,
        name: name_type,
        ..
    } = st;

    let name = name_type.value;

    let output_var = b.cx.ident("output");
    let struct_hint_static = b.cx.ident("STRUCT_HINT");

    let enter = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::enter_struct(#ctx_var, #name);
        }
    });

    let leave = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::leave_struct(#ctx_var);
        }
    });

    Ok(quote! {{
        #enter
        static #struct_hint_static: usize = 0;
        let #output_var = #decoder_t::decode_map_hint(#decoder_var, #struct_hint_static, |_| #result::Ok(()))?;
        #leave
        #path
    }})
}

/// Decode something tagged.
///
/// If `variant_tag` is specified it implies that a tagged enum is being
/// decoded. If `tag_entry` is specified, that entry is not decoded as a field.
fn decode_tagged(
    cx: &Ctxt,
    b: &Build<'_>,
    st: &Body<'_>,
    variant_tag: Option<&Ident>,
    tag_entry: Option<&TagEntry<'_>>,
) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        name_var,
        ..
    } = *cx;

    let Tokens {
        context_t,
        decoder_t,
        default_function,
        fmt,
        option,
        result,
        skip_field: skip_field_fn,
        map_decoder_t,
        entry_decoder_t,
        messages,
        ..
    } = b.tokens;

    let struct_decoder_var = b.cx.ident("struct_decoder");
    let struct_hint_static = b.cx.ident("STRUCT_HINT");
    let type_decoder_var = b.cx.ident("type_decoder");
    let static_name_var = b.cx.ident("FIELD_NAME");
    let static_name_type = st.name.ty();

    let type_name = st.name.value;

    let mut assigns = Vec::new();
    let mut fields_with = Vec::new();

    for f in &st.all_fields {
        let Field {
            ref name,
            ref var,
            decode_path: (_, ref decode_path),
            ref member,
            default_attr,
            ..
        } = *f;

        let expr = match f.init_default(b) {
            Some(init) => init,
            None => {
                let formatted_tag = st.name.name_format(&static_name_var);

                let enter = cx.trace.then(|| {
                    let (name, enter) = match member {
                        syn::Member::Named(name) => (
                            syn::Lit::Str(syn::LitStr::new(&name.to_string(), name.span())),
                            Ident::new("enter_named_field", Span::call_site()),
                        ),
                        syn::Member::Unnamed(index) => (
                            syn::Lit::Int(syn::LitInt::new(
                                &format!("{}u32", index.index),
                                index.span,
                            )),
                            Ident::new("enter_unnamed_field", Span::call_site()),
                        ),
                    };

                    quote! {
                        #context_t::#enter(#ctx_var, #name, #formatted_tag);
                    }
                });

                let leave = cx.trace.then(|| {
                    quote! {
                        #context_t::leave_field(#ctx_var);
                    }
                });

                let decoder = f.decoder(b.tokens, &struct_decoder_var);

                let decode = quote! {
                    #var = #option::Some(#decode_path(#decoder)?);
                };

                fields_with.push((f, decode, (enter, leave)));

                let fallback = match default_attr {
                    Some((span, None)) => quote_spanned!(span => #default_function()),
                    Some((_, Some(path))) => quote!(#path()),
                    None => quote! {{
                        static #static_name_var: #static_name_type = #name;
                        return #result::Err(#messages::expected_tag(#ctx_var, #type_name, #formatted_tag))
                    }},
                };

                quote! {
                    match #var {
                        #option::Some(#var) => #var,
                        #option::None => #fallback,
                    }
                }
            }
        };

        assigns.push(quote!(#member: #expr));
    }

    let decode_tag;
    let mut output_enum = quote!();

    let unsupported = match variant_tag {
        Some(variant_tag) => quote! {
            #messages::invalid_variant_field_tag(#ctx_var, #type_name, &#variant_tag, &#name_var)
        },
        None => quote! {
            #messages::invalid_field_tag(#ctx_var, #type_name, &#name_var)
        },
    };

    let skip_field = quote! {
        if #skip_field_fn(#struct_decoder_var)? {
            return #result::Err(#unsupported);
        }
    };

    let body;
    let name_type: syn::Type;

    match st.name.method {
        NameMethod::Sized => {
            let mut arms = Vec::with_capacity(fields_with.len());

            for (
                &Field {
                    pattern, ref name, ..
                },
                decode,
                (enter, leave),
            ) in fields_with
            {
                let arm = sized_arm(b, pattern, name);

                arms.push(quote! {
                    #arm => {
                        static #static_name_var: #static_name_type = #name;
                        #enter
                        let #struct_decoder_var = #entry_decoder_t::decode_value(#struct_decoder_var)?;
                        #decode
                        #leave
                    }
                });
            }

            body = quote!(match #name_var { #(#arms,)* _ => { #skip_field } });

            let decode_t_decode = &b.decode_t_decode;

            decode_tag = quote!(#decode_t_decode(#struct_decoder_var));
            name_type = st.name.ty.clone();
        }
        NameMethod::Unsized(method) => {
            let output_type =
                b.cx.type_with_span("TagVisitorOutput", b.input.ident.span());

            let mut outputs = Vec::with_capacity(fields_with.len());
            let mut name_arms = Vec::with_capacity(fields_with.len());

            for (f, decode, trace) in fields_with {
                let Field {
                    span,
                    index,
                    ref name,
                    pattern,
                    ..
                } = *f;

                let (name_pat, name_variant) =
                    unsized_arm(b, span, index, name, pattern, &output_type);

                outputs.push(name_variant);
                name_arms.push((name, name_pat, decode, trace));
            }

            if !name_arms.is_empty() {
                let arms = name_arms
                    .into_iter()
                    .map(|(tag, name_pat, decode, (enter, leave))| {
                        quote! {
                            #name_pat => {
                                static #static_name_var: #static_name_type = #tag;
                                #enter
                                let #struct_decoder_var = #entry_decoder_t::decode_value(#struct_decoder_var)?;
                                #decode
                                #leave
                            }
                        }
                    });

                body = quote! {
                    match #name_var { #(#arms,)* #name_var => { #skip_field } }
                }
            } else {
                body = skip_field;
            }

            decode_tag = decode_unsized(b, &outputs, method, &st.name, &struct_decoder_var);

            let fmt_debug = outputs.iter().map(|o| {
                let variant = &o.variant;
                let name = o.name;
                quote!(#output_type::#variant => #fmt::Debug::fmt(&#name, f))
            });

            let variants = outputs.iter().map(|o| &o.variant);

            output_enum = quote! {
                enum #output_type {
                    #(#variants,)*
                }

                impl #fmt::Debug for #output_type {
                    #[inline]
                    fn fmt(&self, f: &mut #fmt::Formatter<'_>) -> #fmt::Result {
                        match *self { #(#fmt_debug,)* }
                    }
                }
            };

            name_type = syn::parse_quote!(#option<#output_type>);
        }
    }

    let (entry_index, step_over_tag) = match tag_entry {
        Some(&TagEntry { tag, index_var }) => {
            let entry_index_var = b.cx.ident("entry_index");
            let is_tag_var = b.cx.ident("is_tag");
            let key_decoder_var = b.cx.ident("key_decoder");
            let tag_type = &tag.ty;
            let tag_value = tag.value;

            // The key is decoded the same way as when the tag was found.
            let decode_key = match tag.method {
                NameMethod::Sized => {
                    let decode_t_decode = &b.decode_t_decode;
                    quote!(let _: #tag_type = #decode_t_decode(#key_decoder_var)?;)
                }
                NameMethod::Unsized(method) => {
                    let method = method.as_method_name();
                    quote!(#decoder_t::#method(#key_decoder_var, |_: &#tag_type| #result::Ok(()))?;)
                }
            };

            let entry_index = quote! {
                let mut #entry_index_var = 0usize;
            };

            let step_over_tag = quote! {
                let #is_tag_var = #entry_index_var == #index_var;
                #entry_index_var = #entry_index_var.wrapping_add(1);

                if #is_tag_var {
                    let #key_decoder_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                    #decode_key

                    if #skip_field_fn(#struct_decoder_var)? {
                        return #result::Err(#messages::invalid_field_tag(#ctx_var, #type_name, &#tag_value));
                    }

                    continue;
                }
            };

            (Some(entry_index), Some(step_over_tag))
        }
        None => (None, None),
    };

    let path = &st.path;
    let fields_len = st.unskipped_fields().count();

    let decls = st
        .unskipped_fields()
        .map(|Field { var, ty, .. }| quote!(let mut #var: #option<#ty> = #option::None;));

    let enter = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::enter_struct(#ctx_var, #type_name);
        }
    });

    let leave = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::leave_struct(#ctx_var);
        }
    });

    Ok(quote! {{
        #output_enum
        #(#decls)*

        #enter

        static #struct_hint_static: usize = #fields_len;

        #decoder_t::decode_map_hint(#decoder_var, #struct_hint_static, move |#type_decoder_var| {
            #entry_index

            while let #option::Some(mut #struct_decoder_var) = #map_decoder_t::decode_entry(#type_decoder_var)? {
                #step_over_tag

                let #name_var: #name_type = {
                    let #struct_decoder_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                    #decode_tag?
                };

                #body
            }

            #leave
            #result::Ok(#path { #(#assigns,)* })
        })?
    }})
}

fn decode_unsized(
    b: &Build<'_>,
    outputs: &[NameVariant<'_>],
    method: UnsizedMethod,
    name: &Name<'_, syn::LitStr>,
    decoder_var: &Ident,
) -> TokenStream {
    let arms = outputs.iter().map(|o| {
        let Tokens { option, .. } = b.tokens;

        let path = &o.path;
        let arm = sized_arm(b, o.pattern, o.name);

        let pat = &arm.pat;
        let binding = &arm.binding;

        let cond = arm.cond.map(|_| {
            let name = o.name;
            quote!(if *#binding == #name)
        });

        quote!(#pat #cond => #option::Some(#path))
    });

    let visit_type = &name.ty;
    let method = method.as_method_name();

    let Tokens {
        decoder_t,
        option,
        result,
        ..
    } = b.tokens;

    let value_var = b.cx.ident("value");

    quote! {
        #decoder_t::#method(#decoder_var, |#value_var: &#visit_type| {
            #result::Ok(match #value_var {
                #(#arms,)*
                _ => #option::None,
            })
        })
    }
}

/// Decode a transparent value.
fn decode_transparent(cx: &Ctxt<'_>, b: &Build<'_>, st: &Body<'_>) -> Result<TokenStream> {
    let Ctxt {
        decoder_var,
        ctx_var,
        ..
    } = *cx;

    let output_var = b.cx.ident("output");

    let Tokens { context_t, .. } = b.tokens;

    let type_name = st.name.value;
    let path = &st.path;

    let enter = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::enter_struct(#ctx_var, #type_name);
        }
    });

    let leave = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::leave_struct(#ctx_var);
        }
    });

    let fields = st.all_fields.iter().map(
        |f @ Field {
             decode_path: (_, decode_path),
             member,
             ..
         }| {
            let init = if let Some(init) = f.init_default(b) {
                init
            } else {
                let decoder = f.decoder(b.tokens, decoder_var);
                quote!(#decode_path(#decoder)?)
            };

            quote!(#member: #init)
        },
    );

    Ok(quote! {{
        #enter

        let #output_var = #path {
            #(#fields),*
        };

        #leave
        #output_var
    }})
}

/// Decode something packed.
fn decode_packed(cx: &Ctxt<'_>, b: &Build<'_>, st: &Body<'_>) -> Result<TokenStream> {
    let Ctxt {
        decoder_var,
        ctx_var,
        ..
    } = *cx;

    let Tokens {
        context_t,
        decoder_t,
        default_function,
        pack_decoder_t,
        option,
        result,
        ..
    } = b.tokens;

    let type_name = st.name.value;
    let output_var = b.cx.ident("output");
    let field_decoder = b.cx.ident("field_decoder");
    let field_value = b.cx.ident("field_value");

    let is_bitwise = b.cx.ident("is_bitwise");

    let pack = b.cx.ident("pack");

    // If a struct had its bytes copied when it was encoded but can't be decoded
    // the same way, its fields still have to be read as they were copied.
    let is_struct = matches!(b.data, BuildData::Struct(..))
        && st
            .all_fields
            .iter()
            .any(|f| f.decode_kind == FieldKind::Default);

    let bitwise = is_struct.then(|| {
        let trait_t = b.mode.as_trait_t(&b.p.allocator);

        quote! {
            let #is_bitwise = <Self as #trait_t>::IS_ENCODE_BITWISE && #decoder_t::is_bitwise(&#decoder_var);
        }
    });

    let mut assign = Vec::with_capacity(st.all_fields.len());

    for f in &st.all_fields {
        let Field {
            decode_path: (_, decode_path),
            decode_kind,
            member,
            default_attr,
            ..
        } = f;

        if let Some(init) = f.init_default(b) {
            assign.push(quote!(#member: #init));
            continue;
        }

        let decoder = f.decoder(b.tokens, &field_decoder);

        let decode = if is_struct && *decode_kind == FieldKind::Default {
            quote! {
                if #is_bitwise {
                    #decoder_t::decode(#decoder)?
                } else {
                    #decode_path(#decoder)?
                }
            }
        } else {
            quote!(#decode_path(#decoder)?)
        };

        let Some((span, path)) = default_attr else {
            assign.push(quote! {
                #member: {
                    let #field_decoder = #pack_decoder_t::decode_next(#pack)?;
                    #decode
                }
            });

            continue;
        };

        let default = match path {
            Some(path) => quote!(#path()),
            None => quote_spanned!(*span => #default_function()),
        };

        assign.push(quote! {
            #member: {
                // Stored in a variable so that the borrow of the pack ends
                // before the next field is decoded.
                let #field_value = match #pack_decoder_t::try_decode_next(#pack)? {
                    #option::Some(#field_decoder) => { #decode }
                    #option::None => #default,
                };

                #field_value
            }
        });
    }

    let enter = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::enter_struct(#ctx_var, #type_name);
        }
    });

    let leave = (cx.trace && cx.trace_body).then(|| {
        quote! {
            #context_t::leave_struct(#ctx_var);
        }
    });

    let path = &st.path;

    Ok(quote! {{
        #enter
        #bitwise

        let #output_var = #decoder_t::decode_pack(#decoder_var, move |#pack| {
            #result::Ok(#path { #(#assign),* })
        })?;

        #leave
        #output_var
    }})
}

/// Output type used when indirectly encoding a variant or field as type which
/// might require special handling. Like a string.
pub(crate) struct NameVariant<'a> {
    /// The path of the variant this output should generate.
    path: syn::Path,
    /// The identified of the variant this path generates.
    variant: Ident,
    /// The tag this variant corresponds to.
    name: &'a syn::Expr,
    /// The pattern being matched.
    pattern: Option<&'a syn::Pat>,
}

fn unsized_arm<'a>(
    b: &Build<'_>,
    span: Span,
    index: usize,
    name: &'a syn::Expr,
    pattern: Option<&'a syn::Pat>,
    output: &Ident,
) -> (syn::Pat, NameVariant<'a>) {
    let option = &b.tokens.option;

    let variant = b.cx.type_with_span(format_args!("Variant{index}"), span);

    let mut path = syn::Path::from(output.clone());
    path.segments.push(syn::PathSegment::from(variant.clone()));

    let output = NameVariant {
        path: path.clone(),
        variant,
        name,
        pattern,
    };

    (syn::parse_quote!(#option::Some(#path)), output)
}

struct Condition<'a> {
    if_: Token![if],
    star: Token![*],
    ident: syn::Ident,
    equals: Token![==],
    expr: &'a syn::Expr,
}

impl ToTokens for Condition<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut TokenStream) {
        self.if_.to_tokens(tokens);
        self.star.to_tokens(tokens);
        self.ident.to_tokens(tokens);
        self.equals.to_tokens(tokens);
        self.expr.to_tokens(tokens);
    }
}

#[inline]
fn condition(ident: syn::Ident, expr: &syn::Expr) -> Condition<'_> {
    Condition {
        if_: <Token![if]>::default(),
        star: <Token![*]>::default(),
        ident,
        equals: <Token![==]>::default(),
        expr,
    }
}

fn sized_arm<'a>(
    b: &Build<'_>,
    pat: Option<&'a syn::Pat>,
    name: &'a syn::Expr,
) -> SizedOutputArm<'a> {
    let binding = b.cx.ident("binding");

    if let Some(pat) = pat {
        return SizedOutputArm {
            pat: pat.clone(),
            cond: None,
            binding,
        };
    }

    if let Some(pat) = expr_to_pat(name) {
        return SizedOutputArm {
            pat,
            cond: None,
            binding,
        };
    }

    SizedOutputArm {
        pat: syn::parse_quote!(ref #binding),
        cond: Some(condition(binding.clone(), name)),
        binding,
    }
}

fn expr_to_pat(expr: &syn::Expr) -> Option<syn::Pat> {
    match expr {
        syn::Expr::Lit(lit) => {
            let pat = syn::Pat::Lit(syn::PatLit {
                attrs: Vec::new(),
                lit: lit.lit.clone(),
            });

            Some(pat)
        }
        syn::Expr::Array(expr) => {
            let mut elems = Punctuated::new();

            for e in &expr.elems {
                elems.push(expr_to_pat(e)?);
            }

            Some(syn::Pat::Slice(syn::PatSlice {
                attrs: Vec::new(),
                bracket_token: expr.bracket_token,
                elems,
            }))
        }
        _ => None,
    }
}

enum OutputArm<'a> {
    Sized(SizedOutputArm<'a>),
    Unsized(syn::Pat),
}

impl ToTokens for OutputArm<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            OutputArm::Sized(arm) => arm.to_tokens(tokens),
            OutputArm::Unsized(pat) => pat.to_tokens(tokens),
        }
    }
}

struct SizedOutputArm<'a> {
    pat: syn::Pat,
    cond: Option<Condition<'a>>,
    binding: syn::Ident,
}

impl ToTokens for SizedOutputArm<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut TokenStream) {
        self.pat.to_tokens(tokens);

        if let Some(cond) = &self.cond {
            cond.to_tokens(tokens);
        }
    }
}
