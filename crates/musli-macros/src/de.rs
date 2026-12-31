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
        decode_fields_t,
        result,
        decode_t,
        decoder_t,
        try_fast_decode,
        ..
    } = b.tokens;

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

    for (ty, mode) in b.flattened_field_bounds(&existing_bounds) {
        generics
            .make_where_clause()
            .predicates
            .push(syn::parse_quote!(#ty: #decode_fields_t<#lt, #mode, #allocator>));
    }

    let packed;
    let decode_fields_impl;
    let is_packed;
    let needs_ctx;

    let body = match &b.data {
        BuildData::Struct(st) => {
            packed = crate::internals::packed(b, st);
            is_packed = matches!(st.packing, (_, Packing::Packed));
            let (body, extra, ctx_used) = decode_top_struct(&cx, b, st, &generics)?;
            decode_fields_impl = extra;
            needs_ctx = is_packed || ctx_used;
            body
        }
        BuildData::Enum(en) => {
            packed = crate::internals::never(Only::Decode);
            is_packed = false;
            needs_ctx = true;
            let mut extra = expand_decode_fields_replay(b, &generics);
            let (body, enum_extra) = decode_enum(&cx, b, en, &generics)?;
            extra.extend(enum_extra);
            decode_fields_impl = extra;
            body
        }
    };

    if b.cx.has_errors() {
        return Err(());
    }

    let (impl_generics, _, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    let mut attributes = Vec::<syn::Attribute>::new();

    if cfg!(not(feature = "verbose")) {
        attributes.push(syn::parse_quote!(#[allow(clippy::just_underscores_and_digits)]));
    }

    let bind_ctx = needs_ctx.then(|| quote!(let #ctx_var = #decoder_t::cx(&#decoder_var);));
    let fast_decode = is_packed.then(|| {
        quote! {
            let #decoder_var = match #decoder_t::try_fast_decode(#decoder_var)? {
                #try_fast_decode::Ok(value) => return #result::Ok(value),
                #try_fast_decode::Unsupported(#decoder_var) => #decoder_var,
                _ => return #result::Err(#context_t::message(#ctx_var, "Fast decoding failed")),
            };
        }
    });

    Ok(quote! {
        const _: () = {
            #decode_fields_impl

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
                    #bind_ctx
                    #fast_decode
                    #body
                }
            }
        };
    })
}

fn decode_top_struct(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    st: &Body<'_>,
    generics: &syn::Generics,
) -> Result<(TokenStream, TokenStream, bool)> {
    let Tokens { result, .. } = b.tokens;

    match (st.kind, st.packing) {
        (_, (_, Packing::Transparent)) => {
            let body = decode_transparent(cx, b, st)?;
            let extra = expand_decode_fields_transparent(b, st, generics);
            Ok((quote!(#result::Ok({ #body })), extra, true))
        }
        (_, (_, Packing::Packed)) => {
            let body = decode_packed(cx, b, st)?;
            Ok((quote!(#result::Ok({ #body })), TokenStream::new(), true))
        }
        (StructKind::Empty, _) => {
            let body = decode_empty(cx, b, st)?;
            let extra = expand_decode_fields_empty(b, generics);
            Ok((quote!(#result::Ok({ #body })), extra, true))
        }
        (_, (_, Packing::Tagged)) => {
            if !st.has_flattened_fields() {
                let extra = expand_decode_fields_tagged(cx, b, st, generics)?;
                let (body, needs_ctx) = decode_tagged_via_builder(cx, b, st)?;
                Ok((body, extra, needs_ctx))
            } else if all_flattened_default(st) {
                let extra = expand_decode_fields_tagged(cx, b, st, generics)?;
                let body = decode_tagged_flattened_struct(cx, b, st)?;
                Ok((body, extra, true))
            } else {
                let extra = expand_decode_fields_replay(b, generics);
                let body = decode_tagged_flattened_replay(cx, b, st, None, None)?;
                Ok((quote!(#result::Ok({ #body })), extra, true))
            }
        }
        (_, (_, Packing::Untagged)) => Err(()),
    }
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

fn decode_enum(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    en: &Enum<'_>,
    generics: &syn::Generics,
) -> Result<(TokenStream, TokenStream)> {
    let Ctxt { ctx_var, .. } = *cx;

    let Tokens {
        messages, result, ..
    } = b.tokens;

    let type_name = en.name.value;

    // Trying to decode an uninhabitable type.
    if en.variants.is_empty() {
        return Ok((
            quote!(#result::Err(#messages::uninhabitable(#ctx_var, #type_name))),
            TokenStream::new(),
        ));
    }

    match (&en.enum_tagging, en.packing) {
        (EnumTagging::Empty, (_, _)) => Ok((decode_empty_enum(cx, b, en)?, TokenStream::new())),
        (EnumTagging::Default, (_, Packing::Untagged)) => decode_untagged_enum(cx, b, en, generics),
        (EnumTagging::Default, (_, _)) => Ok((decode_default_enum(cx, b, en)?, TokenStream::new())),
        (EnumTagging::Internal { tag }, (_, _)) => {
            Ok((decode_internal(cx, b, en, tag)?, TokenStream::new()))
        }
        (EnumTagging::Adjacent { tag, content }, (_, _)) => Ok((
            decode_adjacent(cx, b, en, tag, content)?,
            TokenStream::new(),
        )),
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

fn decode_untagged_enum(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    en: &Enum<'_>,
    generics: &syn::Generics,
) -> Result<(TokenStream, TokenStream)> {
    let Ctxt {
        ctx_var,
        decoder_var,
        d_param,
        ..
    } = *cx;

    let Tokens {
        allocator_t,
        context_t,
        result,
        option,
        messages,
        decoder_t,
        ..
    } = b.tokens;

    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let type_ident = &b.input.ident;
    let (impl_generics, _, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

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
    // actually consumed by the value which was decoded. Each variant's decode
    // body is emitted once on a private helper trait so the AST/MIR is not
    // duplicated across the probe and commit sites.
    let mut trait_sigs = Vec::with_capacity(en.variants.len());
    let mut trait_impls = Vec::with_capacity(en.variants.len());
    let mut probes = Vec::with_capacity(en.variants.len());
    let mut commits = Vec::with_capacity(en.variants.len());

    for (index, v) in en.variants.iter().enumerate() {
        let decode = decode_struct(cx, b, &v.st)?;
        let fn_ident = Ident::new(&format!("__decode_v{index}"), v.span);
        let index = syn::Index::from(index);

        trait_sigs.push(quote! {
            fn #fn_ident<#d_param>(#decoder_var: #d_param) -> #result<Self, <#d_param as #decoder_t<#lt>>::Error>
            where
                Self: ::core::marker::Sized,
                #d_param: #decoder_t<#lt, Mode = #mode_ident, Allocator = #allocator>;
        });

        trait_impls.push(quote! {
            #[inline]
            fn #fn_ident<#d_param>(#decoder_var: #d_param) -> #result<Self, <#d_param as #decoder_t<#lt>>::Error>
            where
                #d_param: #decoder_t<#lt, Mode = #mode_ident, Allocator = #allocator>,
            {
                let #ctx_var = #decoder_t::cx(&#decoder_var);
                #decode
            }
        });

        probes.push(quote! {
            if let #option::Some(#decoder_var) = #decoder_t::try_clone(&#decoder_var) {
                #context_t::restore(#ctx_var, &#mark_var);

                let #result_var = <Self as __DecodeUntagged<#lt, #allocator>>::#fn_ident(#decoder_var);

                if #result::is_ok(&#result_var) {
                    break 'index #index;
                }
            }
        });

        commits.push(quote! {
            #index => {
                #context_t::restore(#ctx_var, &#mark_var);
                <Self as __DecodeUntagged<#lt, #allocator>>::#fn_ident(#decoder_var)?
            }
        });
    }

    let helper_trait = quote! {
        #[automatically_derived]
        #[allow(clippy::just_underscores_and_digits, unused_variables)]
        trait __DecodeUntagged<#lt, __A>
        where
            __A: #allocator_t,
        {
            #(#trait_sigs)*
        }

        #[automatically_derived]
        #[allow(clippy::just_underscores_and_digits, unused_variables)]
        impl #impl_generics __DecodeUntagged<#lt, #allocator> for #type_ident #type_generics
        #where_clause
        {
            #(#trait_impls)*
        }
    };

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

    Ok((decode, helper_trait))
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

        let tag_entry = (is_tagged
            && (tag_entry.differs_from(&v.st) || v.st.has_flattened_fields()))
        .then_some(&tag_entry);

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
        self.tag.ty.to_token_stream().to_string() != st.name.ty.to_token_stream().to_string()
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
    if st.has_flattened_fields() {
        return decode_tagged_flattened(cx, b, st, variant_tag, tag_entry);
    }

    let Ctxt {
        ctx_var,
        decoder_var,
        name_var,
        ..
    } = *cx;

    let Tokens {
        begin_decode_named_field,
        begin_decode_unnamed_field,
        context_t,
        decoder_t,
        default_function,
        option,
        require_field,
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
    let name_ty = &st.name.ty;
    let can_use_decode_helper = cx.trace && !st.name.is_bytes() && st.name.format_with.is_none();
    let can_use_require_helper = st.name.format_with.is_none();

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
                let arm_body = if can_use_decode_helper {
                    let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
                    let key_arg = match st.name.method {
                        NameMethod::Unsized(..) => quote!(#name),
                        NameMethod::Sized => quote!(&#name),
                    };

                    let begin = match member {
                        syn::Member::Named(ident) => {
                            let ident = syn::LitStr::new(&ident.to_string(), ident.span());
                            quote!(#begin_decode_named_field::<#field_mode, _, #name_ty>(#struct_decoder_var, #ident, #key_arg)?)
                        }
                        syn::Member::Unnamed(index) => {
                            let index = index.index;
                            quote!(#begin_decode_unnamed_field::<#field_mode, _, #name_ty>(#struct_decoder_var, #index, #key_arg)?)
                        }
                    };

                    quote! {
                        #var = #option::Some(#decode_path(#begin)?);
                        #context_t::leave_field(#ctx_var);
                    }
                } else {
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

                    quote! {
                        static #static_name_var: #static_name_type = #name;
                        #enter
                        let #struct_decoder_var = #entry_decoder_t::decode_value(#struct_decoder_var)?;
                        #var = #option::Some(#decode_path(#decoder)?);
                        #leave
                    }
                };

                fields_with.push((f, arm_body));

                match default_attr {
                    Some((span, None)) => {
                        let fallback = quote_spanned!(span => #default_function());
                        quote! {
                            match #var {
                                #option::Some(#var) => #var,
                                #option::None => #fallback,
                            }
                        }
                    }
                    Some((_, Some(path))) => quote! {
                        match #var {
                            #option::Some(#var) => #var,
                            #option::None => #path(),
                        }
                    },
                    None if can_use_require_helper => {
                        let key_arg = match st.name.method {
                            NameMethod::Unsized(..) => quote!(#name),
                            NameMethod::Sized => quote!(&#name),
                        };
                        quote!(#require_field::<_, _, #name_ty>(#var, #ctx_var, #type_name, #key_arg)?)
                    }
                    None => {
                        let formatted_tag = st.name.name_format(&static_name_var);
                        quote! {
                            match #var {
                                #option::Some(#var) => #var,
                                #option::None => {
                                    static #static_name_var: #static_name_type = #name;
                                    return #result::Err(#messages::expected_tag(#ctx_var, #type_name, #formatted_tag))
                                }
                            }
                        }
                    }
                }
            }
        };

        assigns.push(quote!(#member: #expr));
    }

    let decode_tag;
    let mut output_enum = quote!();

    let unsupported_tag = match st.name.method {
        NameMethod::Sized => quote!(&#name_var),
        NameMethod::Unsized(_) => quote!(&#option::<()>::None),
    };

    let unsupported = match variant_tag {
        Some(variant_tag) => quote! {
            #messages::invalid_variant_field_tag(#ctx_var, #type_name, &#variant_tag, #unsupported_tag)
        },
        None => quote! {
            #messages::invalid_field_tag(#ctx_var, #type_name, #unsupported_tag)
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
                arm_body,
            ) in fields_with
            {
                let arm = sized_arm(b, pattern, name);

                arms.push(quote! {
                    #arm => {
                        #arm_body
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

            for (f, arm_body) in fields_with {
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
                name_arms.push((name_pat, arm_body));
            }

            if !name_arms.is_empty() {
                let arms = name_arms.into_iter().map(|(name_pat, arm_body)| {
                    quote! {
                        #name_pat => {
                            #arm_body
                        }
                    }
                });

                body = quote! {
                    match #name_var { #(#arms,)* _ => { #skip_field } }
                }
            } else {
                body = skip_field;
            }

            decode_tag = decode_unsized(b, &outputs, method, &st.name, &struct_decoder_var);

            let variants = outputs.iter().map(|o| &o.variant);

            output_enum = quote! {
                enum #output_type {
                    #(#variants,)*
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

/// Decode a tagged struct or variant that contains one or more `#[musli(flatten)]` fields.
fn decode_tagged_flattened(
    cx: &Ctxt,
    b: &Build<'_>,
    st: &Body<'_>,
    variant_tag: Option<&Ident>,
    tag_entry: Option<&TagEntry<'_>>,
) -> Result<TokenStream> {
    if !all_flattened_default(st) {
        return decode_tagged_flattened_replay(cx, b, st, variant_tag, tag_entry);
    }

    let single_pass =
        decode_tagged_flattened_variant_single_pass(cx, b, st, variant_tag, tag_entry)?;
    let replay = decode_tagged_flattened_replay(cx, b, st, variant_tag, tag_entry)?;

    let Tokens {
        decode_fields_t, ..
    } = b.tokens;

    let lt = &b.p.lt;
    let allocator = &b.p.allocator;

    let incremental_exprs: Vec<_> = st
        .unskipped_fields()
        .filter(|f| f.flatten.is_some())
        .map(|f| {
            let ty = f.ty;
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::IS_INCREMENTAL)
        })
        .collect();

    Ok(quote! {{
        if #(#incremental_exprs)&&* {
            #single_pass
        } else {
            #replay
        }
    }})
}

/// Replay-based decoding for a tagged struct or variant with `#[musli(flatten)]`
/// fields (used when any flattened field has `IS_INCREMENTAL == false` or custom
/// decoding).
fn decode_tagged_flattened_replay(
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
        d_param,
        ..
    } = *cx;

    let Tokens {
        claimed_t,
        context_t,
        decoder_t,
        default_function,
        entry_decoder_t,
        flat_decoder_t,
        map_decoder_t,
        messages,
        option,
        result,
        skip_field: skip_field_fn,
        ..
    } = b.tokens;

    let lt = &b.p.lt;
    let type_name = st.name.value;
    let path = &st.path;

    let struct_decoder_var = b.cx.ident("struct_decoder");
    let type_decoder_var = b.cx.ident("type_decoder");
    let static_name_var = b.cx.ident("FIELD_NAME");
    let static_name_type = st.name.ty();

    let start_mark_var = b.cx.ident("start_mark");
    let end_mark_var = b.cx.ident("end_mark");
    let saved_var = b.cx.ident("saved");
    let claimed_var = b.cx.ident("claimed");
    let entry_index_var = b.cx.ident("entry_index");
    let current_index_var = b.cx.ident("current_index");
    let key_mark_var = b.cx.ident("key_mark");
    let key_decoder_var = b.cx.ident("key_decoder");
    let cp_var = b.cx.ident("cp");
    let key_result_var = b.cx.ident("key_result");
    let clone_var = b.cx.ident("clone");
    let snapshot_var = b.cx.ident("snapshot");
    let flat_decoder_var = b.cx.ident("flat_decoder");
    let err_var = b.cx.ident("err");

    let mut assigns = Vec::new();
    let mut fields_with = Vec::new();
    let mut regular_decls = Vec::new();
    let mut flattened_decodes = Vec::new();

    for f in &st.all_fields {
        let Field {
            ref name,
            ref var,
            decode_path: (_, ref decode_path),
            ref member,
            default_attr,
            ty,
            ..
        } = *f;

        if let Some(init) = f.init_default(b) {
            assigns.push(quote!(#member: #init));
            continue;
        }

        if f.flatten.is_some() {
            let flat_decoder = f.decoder(b.tokens, &flat_decoder_var);

            flattened_decodes.push(quote! {
                let #var: #ty = {
                    let #option::Some(#clone_var) = #decoder_t::try_clone(&#saved_var) else {
                        return #result::Err(#messages::flatten_unsupported(#ctx_var, #type_name));
                    };

                    let #snapshot_var = match #claimed_t::snapshot(&#claimed_var) {
                        #result::Ok(#snapshot_var) => #snapshot_var,
                        #result::Err(#err_var) => return #result::Err(#context_t::custom(#ctx_var, #err_var)),
                    };

                    #context_t::restore(#ctx_var, &#start_mark_var);

                    let #flat_decoder_var = #flat_decoder_t::new(#clone_var, &#snapshot_var, &#claimed_var);
                    let #flat_decoder_var = #flat_decoder;
                    #decode_path(#flat_decoder_var)?
                };
            });

            assigns.push(quote!(#member: #var));
            continue;
        }

        regular_decls.push(quote!(let mut #var: #option<#ty> = #option::None;));

        let formatted_tag = st.name.name_format(&static_name_var);

        let enter = cx.trace.then(|| {
            let (name, enter) = match member {
                syn::Member::Named(name) => (
                    syn::Lit::Str(syn::LitStr::new(&name.to_string(), name.span())),
                    Ident::new("enter_named_field", Span::call_site()),
                ),
                syn::Member::Unnamed(index) => (
                    syn::Lit::Int(syn::LitInt::new(&format!("{}u32", index.index), index.span)),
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
            if let #result::Err(#err_var) = #claimed_t::claim(&#claimed_var, #current_index_var) {
                return #result::Err(#context_t::custom(#ctx_var, #err_var));
            }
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

        assigns.push(quote! {
            #member: match #var {
                #option::Some(#var) => #var,
                #option::None => #fallback,
            }
        });
    }

    let step_over_tag = match tag_entry {
        Some(&TagEntry { tag, index_var }) => {
            let tag_type = &tag.ty;
            let tag_value = tag.value;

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

            Some(quote! {
                if #current_index_var == #index_var {
                    let #key_decoder_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                    #decode_key

                    if #skip_field_fn(#struct_decoder_var)? {
                        return #result::Err(#messages::invalid_field_tag(#ctx_var, #type_name, &#tag_value));
                    }

                    if let #result::Err(#err_var) = #claimed_t::claim(&#claimed_var, #current_index_var) {
                        return #result::Err(#context_t::custom(#ctx_var, #err_var));
                    }

                    continue;
                }
            })
        }
        None => None,
    };

    let mut output_enum = quote!();
    let handle_entry;

    if fields_with.is_empty() {
        handle_entry = quote! {
            let #key_decoder_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
            #decoder_t::skip(#key_decoder_var)?;

            if #skip_field_fn(#struct_decoder_var)? {
                return #result::Err(#messages::flatten_unsupported(#ctx_var, #type_name));
            }
        };
    } else {
        let unsupported_tag = match st.name.method {
            NameMethod::Sized => quote!(&#name_var),
            NameMethod::Unsized(_) => quote!(&#option::<()>::None),
        };

        let unsupported = match variant_tag {
            Some(variant_tag) => quote! {
                #messages::invalid_variant_field_tag(#ctx_var, #type_name, &#variant_tag, #unsupported_tag)
            },
            None => quote! {
                #messages::invalid_field_tag(#ctx_var, #type_name, #unsupported_tag)
            },
        };

        let skip_field = quote! {
            if #skip_field_fn(#struct_decoder_var)? {
                return #result::Err(#unsupported);
            }
        };

        let body;
        let name_type: syn::Type;
        let decode_tag_direct;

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
                decode_tag_direct = quote!(#decode_t_decode(#key_decoder_var));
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
                    match #name_var { #(#arms,)* _ => { #skip_field } }
                };

                decode_tag_direct = decode_unsized(b, &outputs, method, &st.name, &key_decoder_var);

                let variants = outputs.iter().map(|o| &o.variant);

                output_enum = quote! {
                    enum #output_type {
                        #(#variants,)*
                    }
                };

                name_type = syn::parse_quote!(#option<#output_type>);
            }
        }

        handle_entry = quote! {
            let #name_var: #option<#name_type> = {
                let #key_mark_var = #context_t::mark(#ctx_var);
                let #cp_var = #entry_decoder_t::checkpoint(&#struct_decoder_var);
                let #key_decoder_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                let #key_result_var: #result<#name_type, <#d_param as #decoder_t<#lt>>::Error> = #decode_tag_direct;

                match #key_result_var {
                    #result::Ok(#name_var) => #option::Some(#name_var),
                    #result::Err(#err_var) => match #cp_var {
                        #option::Some(#cp_var) => {
                            #context_t::restore(#ctx_var, &#key_mark_var);
                            #entry_decoder_t::restore(&mut #struct_decoder_var, #cp_var);
                            let #key_decoder_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                            #decoder_t::skip(#key_decoder_var)?;
                            #option::None
                        }
                        #option::None => return #result::Err(#err_var),
                    },
                }
            };

            let #option::Some(#name_var) = #name_var else {
                if #skip_field_fn(#struct_decoder_var)? {
                    return #result::Err(#messages::flatten_unsupported(#ctx_var, #type_name));
                }

                continue;
            };

            #body
        };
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

    Ok(quote! {{
        #output_enum
        #(#regular_decls)*

        #enter

        let #start_mark_var = #context_t::mark(#ctx_var);

        let #option::Some(#saved_var) = #decoder_t::try_clone(&#decoder_var) else {
            return #result::Err(#messages::flatten_unsupported(#ctx_var, #type_name));
        };

        let #claimed_var = #claimed_t::new_in(#context_t::alloc(#ctx_var));

        #decoder_t::decode_map(#decoder_var, |#type_decoder_var| {
            let mut #entry_index_var = 0usize;

            while let #option::Some(mut #struct_decoder_var) = #map_decoder_t::decode_entry(#type_decoder_var)? {
                let #current_index_var = #entry_index_var;
                #entry_index_var = #entry_index_var.wrapping_add(1);

                #step_over_tag
                #handle_entry
            }

            #result::Ok(())
        })?;

        let #end_mark_var = #context_t::mark(#ctx_var);

        #(#flattened_decodes)*

        #context_t::restore(#ctx_var, &#end_mark_var);

        #leave
        #path { #(#assigns,)* }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnKeyKind {
    Str,
    Usize,
    Other,
}

fn own_key_kind(st: &Body<'_>) -> OwnKeyKind {
    match st.name.method {
        NameMethod::Unsized(UnsizedMethod::Default) if is_ident_ty(&st.name.ty, "str") => {
            OwnKeyKind::Str
        }
        NameMethod::Sized if is_ident_ty(&st.name.ty, "usize") => OwnKeyKind::Usize,
        _ => OwnKeyKind::Other,
    }
}

fn is_ident_ty(ty: &syn::Type, ident: &str) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };

    path.qself.is_none() && path.path.is_ident(ident)
}

fn all_flattened_default(st: &Body<'_>) -> bool {
    st.unskipped_fields()
        .filter(|f| f.flatten.is_some())
        .all(|f| f.decode_kind == FieldKind::Default)
}

fn field_trace_hooks(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    st: &Body<'_>,
    f: &Field<'_>,
    static_name_var: &Ident,
) -> (Option<TokenStream>, Option<TokenStream>) {
    let Ctxt { ctx_var, .. } = *cx;
    let Tokens { context_t, .. } = b.tokens;
    let formatted_tag = st.name.name_format(static_name_var);

    let enter = cx.trace.then(|| {
        let (name, enter) = match &f.member {
            syn::Member::Named(name) => (
                syn::Lit::Str(syn::LitStr::new(&name.to_string(), name.span())),
                Ident::new("enter_named_field", Span::call_site()),
            ),
            syn::Member::Unnamed(index) => (
                syn::Lit::Int(syn::LitInt::new(&format!("{}u32", index.index), index.span)),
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

    (enter, leave)
}

fn expand_decode_fields_replay(b: &Build<'_>, generics: &syn::Generics) -> TokenStream {
    let Tokens {
        context_t,
        decode_fields_t,
        replay_fields_builder_t,
        result,
        size_hint_t,
        ..
    } = b.tokens;

    let type_ident = &b.input.ident;
    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let (impl_generics, _, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    quote! {
        #[automatically_derived]
        impl #impl_generics #decode_fields_t<#lt, #mode_ident, #allocator> for #type_ident #type_generics
        #where_clause
        {
            const IS_INCREMENTAL: bool = false;
            type Builder = #replay_fields_builder_t<Self>;

            #[inline]
            fn build_fields<__C>(__cx: __C, _: #size_hint_t) -> #result<Self::Builder, __C::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Err(#context_t::message(__cx, "Type does not support incremental field decoding"))
            }
        }
    }
}

fn expand_decode_fields_empty(b: &Build<'_>, generics: &syn::Generics) -> TokenStream {
    let Tokens {
        context_t,
        decode_fields_t,
        entry_decoder_t,
        fields_builder_t,
        option,
        phantom_data,
        result,
        size_hint_t,
        ..
    } = b.tokens;

    let vis = &b.input.vis;
    let type_ident = &b.input.ident;
    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let (impl_generics, builder_ty_generics, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    quote! {
        #[automatically_derived]
        #[allow(dead_code, unreachable_pub)]
        #vis enum __Field {}

        #[automatically_derived]
        #[allow(dead_code, unreachable_pub, clippy::type_complexity)]
        #vis struct __FieldsBuilder #impl_generics
        #where_clause
        {
            _marker: #phantom_data<(fn() -> #type_ident #type_generics, &#lt (), fn() -> #allocator)>,
        }

        #[automatically_derived]
        impl #impl_generics #fields_builder_t<#lt, #mode_ident, #allocator> for __FieldsBuilder #builder_ty_generics
        #where_clause
        {
            type Output = #type_ident #type_generics;
            type Field = __Field;

            #[inline]
            fn match_key<__E>(&mut self, _: &mut __E) -> #result<#option<Self::Field>, <__E as #entry_decoder_t<#lt>>::Error>
            where
                __E: #entry_decoder_t<#lt, Allocator = #allocator>,
            {
                #result::Ok(#option::None)
            }

            #[inline]
            fn decode_field<__E>(&mut self, __field: Self::Field, _: __E) -> #result<(), <__E as #entry_decoder_t<#lt>>::Error>
            where
                __E: #entry_decoder_t<#lt, Allocator = #allocator>,
            {
                match __field {}
            }

            #[inline]
            fn finish<__C>(self, _: __C) -> #result<Self::Output, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(#type_ident)
            }
        }

        #[automatically_derived]
        impl #impl_generics #decode_fields_t<#lt, #mode_ident, #allocator> for #type_ident #type_generics
        #where_clause
        {
            const MATCHES_STR: bool = true;
            const MATCHES_USIZE: bool = true;
            type Builder = __FieldsBuilder #builder_ty_generics;

            #[inline]
            fn build_fields<__C>(_: __C, _: #size_hint_t) -> #result<Self::Builder, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(__FieldsBuilder {
                    _marker: #phantom_data,
                })
            }
        }
    }
}

/// Define the `__FieldToken` which wraps `inner`.
///
/// The token is named by a public associated type, so it has to hide any private
/// types which are part of `inner`.
fn field_token_def(b: &Build<'_>, generics: &syn::Generics, inner: &TokenStream) -> TokenStream {
    let Tokens { phantom_data, .. } = b.tokens;

    let vis = &b.input.vis;
    let type_ident = &b.input.ident;
    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let (impl_generics, _, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    quote! {
        #[automatically_derived]
        #[allow(dead_code, unreachable_pub, clippy::type_complexity)]
        #vis struct __FieldToken #impl_generics
        #where_clause
        {
            inner: #inner,
            _marker: #phantom_data<(fn() -> #type_ident #type_generics, &#lt (), fn() -> #allocator)>,
        }
    }
}

fn wrap_field_token(b: &Build<'_>, inner: TokenStream) -> TokenStream {
    let Tokens { phantom_data, .. } = b.tokens;
    quote!(__FieldToken { inner: #inner, _marker: #phantom_data })
}

fn expand_decode_fields_transparent(
    b: &Build<'_>,
    st: &Body<'_>,
    generics: &syn::Generics,
) -> TokenStream {
    let Some(inner_f) = st.unskipped_fields().next() else {
        return expand_decode_fields_replay(b, generics);
    };

    if inner_f.decode_kind != FieldKind::Default {
        return expand_decode_fields_replay(b, generics);
    }

    let Tokens {
        context_t,
        decode_fields_t,
        entry_decoder_t,
        fields_builder_t,
        option,
        phantom_data,
        result,
        size_hint_t,
        ..
    } = b.tokens;

    let vis = &b.input.vis;
    let type_ident = &b.input.ident;
    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let inner_ty = inner_f.ty;
    let inner_mode = inner_f.as_mode.unwrap_or(b.mode.mode_path);

    let mut df_generics = generics.clone();
    df_generics
        .make_where_clause()
        .predicates
        .push(syn::parse_quote!(#inner_ty: #decode_fields_t<#lt, #inner_mode, #allocator>));

    let (df_impl_generics, df_ty_generics, df_where_clause) = df_generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    let fields = st.all_fields.iter().map(|f| {
        let member = &f.member;

        let init = if let Some(init) = f.init_default(b) {
            init
        } else {
            quote!(<_ as #fields_builder_t<#lt, #inner_mode, #allocator>>::finish(self.inner, __cx)?)
        };

        quote!(#member: #init)
    });

    let field_token = quote!(<<#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::Builder as #fields_builder_t<#lt, #inner_mode, #allocator>>::Field);
    let field_token_def = field_token_def(b, &df_generics, &field_token);
    let wrap_inner = wrap_field_token(b, quote!(__inner));

    quote! {
        #field_token_def

        #[automatically_derived]
        #[allow(dead_code, unreachable_pub, clippy::type_complexity)]
        #vis struct __FieldsBuilder #df_impl_generics
        #df_where_clause
        {
            inner: <#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::Builder,
            _marker: #phantom_data<(fn() -> #type_ident #type_generics, &#lt (), fn() -> #allocator)>,
        }

        #[automatically_derived]
        impl #df_impl_generics #fields_builder_t<#lt, #mode_ident, #allocator> for __FieldsBuilder #df_ty_generics
        #df_where_clause
        {
            type Output = #type_ident #type_generics;
            type Field = __FieldToken #df_ty_generics;

            #[inline]
            fn match_str<__C>(&mut self, __cx: __C, __key: &str) -> #result<#option<Self::Field>, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(match <_ as #fields_builder_t<#lt, #inner_mode, #allocator>>::match_str(&mut self.inner, __cx, __key)? {
                    #option::Some(__inner) => #option::Some(#wrap_inner),
                    #option::None => #option::None,
                })
            }

            #[inline]
            fn match_usize<__C>(&mut self, __cx: __C, __key: usize) -> #result<#option<Self::Field>, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(match <_ as #fields_builder_t<#lt, #inner_mode, #allocator>>::match_usize(&mut self.inner, __cx, __key)? {
                    #option::Some(__inner) => #option::Some(#wrap_inner),
                    #option::None => #option::None,
                })
            }

            #[inline]
            fn match_key<__E>(&mut self, __entry: &mut __E) -> #result<#option<Self::Field>, <__E as #entry_decoder_t<#lt>>::Error>
            where
                __E: #entry_decoder_t<#lt, Allocator = #allocator>,
            {
                #result::Ok(match <_ as #fields_builder_t<#lt, #inner_mode, #allocator>>::match_key(&mut self.inner, __entry)? {
                    #option::Some(__inner) => #option::Some(#wrap_inner),
                    #option::None => #option::None,
                })
            }

            #[inline]
            fn decode_field<__E>(&mut self, __field: Self::Field, __entry: __E) -> #result<(), <__E as #entry_decoder_t<#lt>>::Error>
            where
                __E: #entry_decoder_t<#lt, Allocator = #allocator>,
            {
                <_ as #fields_builder_t<#lt, #inner_mode, #allocator>>::decode_field(&mut self.inner, __field.inner, __entry)
            }

            #[inline]
            fn finish<__C>(self, __cx: __C) -> #result<Self::Output, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(#type_ident { #(#fields,)* })
            }
        }

        #[automatically_derived]
        impl #df_impl_generics #decode_fields_t<#lt, #mode_ident, #allocator> for #type_ident #type_generics
        #df_where_clause
        {
            const IS_INCREMENTAL: bool = <#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::IS_INCREMENTAL;
            const IS_CATCH_ALL: bool = <#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::IS_CATCH_ALL;
            const MATCHES_STR: bool = <#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::MATCHES_STR;
            const MATCHES_USIZE: bool = <#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::MATCHES_USIZE;
            type Builder = __FieldsBuilder #df_ty_generics;

            #[inline]
            fn build_fields<__C>(__cx: __C, __hint: #size_hint_t) -> #result<Self::Builder, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(__FieldsBuilder {
                    inner: <#inner_ty as #decode_fields_t<#lt, #inner_mode, #allocator>>::build_fields(__cx, __hint)?,
                    _marker: #phantom_data,
                })
            }
        }
    }
}

fn expand_decode_fields_tagged(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    st: &Body<'_>,
    generics: &syn::Generics,
) -> Result<TokenStream> {
    let Tokens {
        begin_decode_named_field,
        begin_decode_unnamed_field,
        context_t,
        decode_fields_t,
        decoder_t,
        default_function,
        entry_decoder_t,
        fields_builder_t,
        messages,
        option,
        phantom_data,
        require_field,
        result,
        size_hint_t,
        ..
    } = b.tokens;

    let vis = &b.input.vis;
    let type_ident = &b.input.ident;
    let type_name = st.name.value;
    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let (impl_generics, builder_ty_generics, where_clause) = generics.split_for_impl();
    let (_, type_generics, _) = b.input.generics.split_for_impl();

    let key_kind = own_key_kind(st);
    let static_name_var = b.cx.ident("FIELD_NAME");
    let static_name_type = st.name.ty();
    let name_ty = &st.name.ty;
    let can_use_decode_helper = cx.trace && !st.name.is_bytes() && st.name.format_with.is_none();
    let can_use_require_helper = st.name.format_with.is_none();
    let ctx_var = cx.ctx_var;
    let decoder_ident = Ident::new("__decoder", Span::call_site());
    let entry_ident = Ident::new("__entry", Span::call_site());
    let hint_ident = Ident::new("__hint", Span::call_site());
    let key_ident = Ident::new("__key", Span::call_site());
    let field_ident = Ident::new("__field", Span::call_site());

    let reg_fields: Vec<&Field<'_>> = st.regular_fields().collect();
    let flat_fields: Vec<&Field<'_>> = st
        .unskipped_fields()
        .filter(|f| f.flatten.is_some())
        .collect();

    let mut field_enum_variants = Vec::new();
    let mut field_enum_params = Vec::new();
    let mut field_enum_args = Vec::new();
    let mut builder_struct_fields = Vec::new();
    let mut builder_inits = Vec::new();
    let mut decode_field_arms = Vec::new();
    let mut own_match_arms = Vec::new();
    let mut flat_match_str = Vec::new();
    let mut flat_match_usize = Vec::new();

    for (idx, f) in reg_fields.iter().enumerate() {
        let variant = Ident::new(&format!("Reg{idx}"), f.span);
        let var = &f.var;
        let ty = f.ty;
        let decode_path = &f.decode_path.1;
        let name = &f.name;

        field_enum_variants.push(quote!(#variant));
        builder_struct_fields.push(quote!(#var: #option<#ty>));
        builder_inits.push(quote!(#var: #option::None));

        let arm = sized_arm(b, f.pattern, name);
        own_match_arms.push(quote!(#arm => #option::Some(__Field::#variant)));

        let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);

        if can_use_decode_helper {
            let key_arg = match st.name.method {
                NameMethod::Unsized(..) => quote!(#name),
                NameMethod::Sized => quote!(&#name),
            };

            let begin = match &f.member {
                syn::Member::Named(ident) => {
                    let ident = syn::LitStr::new(&ident.to_string(), ident.span());
                    quote!(#begin_decode_named_field::<#field_mode, _, #name_ty>(#entry_ident, #ident, #key_arg)?)
                }
                syn::Member::Unnamed(index) => {
                    let index = index.index;
                    quote!(#begin_decode_unnamed_field::<#field_mode, _, #name_ty>(#entry_ident, #index, #key_arg)?)
                }
            };

            decode_field_arms.push(quote! {
                __Field::#variant => {
                    self.#var = #option::Some(#decode_path(#begin)?);
                }
            });
        } else {
            let (enter, _) = field_trace_hooks(cx, b, st, f, &static_name_var);

            decode_field_arms.push(quote! {
                __Field::#variant => {
                    static #static_name_var: #static_name_type = #name;
                    #enter
                    let #decoder_ident = #decoder_t::with_mode::<#field_mode>(#entry_decoder_t::decode_value(#entry_ident)?);
                    self.#var = #option::Some(#decode_path(#decoder_ident)?);
                }
            });
        }
    }

    for (idx, f) in flat_fields.iter().enumerate() {
        let variant = Ident::new(&format!("Flat{idx}"), f.span);
        let param = Ident::new(&format!("__F{idx}"), f.span);
        let var = &f.var;
        let ty = f.ty;
        let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);

        field_enum_params.push(param.clone());
        field_enum_variants.push(quote!(#variant(#param)));
        field_enum_args.push(quote!(<<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::Builder as #fields_builder_t<#lt, #field_mode, #allocator>>::Field));

        builder_struct_fields
            .push(quote!(#var: <#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::Builder));
        builder_inits.push(quote!(#var: <#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::build_fields(#ctx_var, #hint_ident)?));

        decode_field_arms.push(quote! {
            __Field::#variant(__inner) => {
                return <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::decode_field(&mut self.#var, __inner, #entry_ident);
            }
        });

        let wrap_inner = wrap_field_token(b, quote!(__Field::#variant(__inner)));

        flat_match_str.push(quote! {
            if let #option::Some(__inner) = <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_str(&mut self.#var, #ctx_var, #key_ident)? {
                return #result::Ok(#option::Some(#wrap_inner));
            }
        });

        flat_match_usize.push(quote! {
            if let #option::Some(__inner) = <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_usize(&mut self.#var, #ctx_var, #key_ident)? {
                return #result::Ok(#option::Some(#wrap_inner));
            }
        });
    }

    let mut assigns = Vec::with_capacity(st.all_fields.len());

    for f in &st.all_fields {
        let member = &f.member;
        let var = &f.var;

        if let Some(init) = f.init_default(b) {
            assigns.push(quote!(#member: #init));
            continue;
        }

        if f.flatten.is_some() {
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            assigns.push(quote!(#member: <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::finish(self.#var, #ctx_var)?));
            continue;
        }

        let name = &f.name;

        match f.default_attr {
            Some((span, None)) => {
                let fallback = quote_spanned!(span => #default_function());
                assigns.push(quote! {
                    #member: match self.#var {
                        #option::Some(#var) => #var,
                        #option::None => #fallback,
                    }
                });
            }
            Some((_, Some(path))) => {
                assigns.push(quote! {
                    #member: match self.#var {
                        #option::Some(#var) => #var,
                        #option::None => #path(),
                    }
                });
            }
            None if can_use_require_helper => {
                let key_arg = match st.name.method {
                    NameMethod::Unsized(..) => quote!(#name),
                    NameMethod::Sized => quote!(&#name),
                };
                assigns.push(quote! {
                    #member: #require_field::<_, _, #name_ty>(self.#var, #ctx_var, #type_name, #key_arg)?
                });
            }
            None => {
                let formatted_tag = st.name.name_format(&static_name_var);
                assigns.push(quote! {
                    #member: match self.#var {
                        #option::Some(#var) => #var,
                        #option::None => {
                            static #static_name_var: #static_name_type = #name;
                            return #result::Err(#messages::expected_tag(#ctx_var, #type_name, #formatted_tag))
                        }
                    }
                });
            }
        }
    }

    let field_enum_def = if field_enum_params.is_empty() {
        quote! {
            #[automatically_derived]
            #[allow(dead_code, unreachable_pub)]
            #vis enum __Field {
                #(#field_enum_variants,)*
            }
        }
    } else {
        quote! {
            #[automatically_derived]
            #[allow(dead_code, unreachable_pub)]
            #vis enum __Field<#(#field_enum_params),*> {
                #(#field_enum_variants,)*
            }
        }
    };

    let field_token_def = (!flat_fields.is_empty())
        .then(|| field_token_def(b, generics, &quote!(__Field<#(#field_enum_args),*>)));

    let (field_type_expr, field_expr) = if flat_fields.is_empty() {
        (quote!(__Field), quote!(#field_ident))
    } else {
        (
            quote!(__FieldToken #builder_ty_generics),
            quote!(#field_ident.inner),
        )
    };

    let is_incremental_const = (!flat_fields.is_empty()).then(|| {
        let exprs = flat_fields.iter().map(|f| {
            let ty = f.ty;
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::IS_INCREMENTAL)
        });
        quote!(const IS_INCREMENTAL: bool = #(#exprs)&&*;)
    });

    let is_catch_all_const = (!flat_fields.is_empty()).then(|| {
        let exprs = flat_fields.iter().map(|f| {
            let ty = f.ty;
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::IS_CATCH_ALL)
        });
        quote!(const IS_CATCH_ALL: bool = #(#exprs)||*;)
    });

    let own_matches_str = reg_fields.is_empty() || matches!(key_kind, OwnKeyKind::Str);
    let own_matches_usize = reg_fields.is_empty() || matches!(key_kind, OwnKeyKind::Usize);

    let matches_str_const = own_matches_str.then(|| {
        if flat_fields.is_empty() {
            quote!(
                const MATCHES_STR: bool = true;
            )
        } else {
            let exprs = flat_fields.iter().map(|f| {
                let ty = f.ty;
                let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
                quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::MATCHES_STR)
            });
            quote!(const MATCHES_STR: bool = #(#exprs)&&*;)
        }
    });

    let matches_usize_const = own_matches_usize.then(|| {
        if flat_fields.is_empty() {
            quote!(
                const MATCHES_USIZE: bool = true;
            )
        } else {
            let exprs = flat_fields.iter().map(|f| {
                let ty = f.ty;
                let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
                quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::MATCHES_USIZE)
            });
            quote!(const MATCHES_USIZE: bool = #(#exprs)&&*;)
        }
    });

    let has_match_str =
        (matches!(key_kind, OwnKeyKind::Str) && !reg_fields.is_empty()) || !flat_fields.is_empty();
    let has_match_usize = (matches!(key_kind, OwnKeyKind::Usize) && !reg_fields.is_empty())
        || !flat_fields.is_empty();

    let wrap_matched = wrap_field_token(b, quote!(__matched));

    let match_str_fn = has_match_str.then(|| {
        if flat_fields.is_empty() {
            quote! {
                #[inline]
                fn match_str<__C>(&mut self, _: __C, #key_ident: &str) -> #result<#option<Self::Field>, <__C as #context_t>::Error>
                where
                    __C: #context_t<Allocator = #allocator>,
                {
                    #result::Ok(match #key_ident {
                        #(#own_match_arms,)*
                        _ => #option::None,
                    })
                }
            }
        } else {
            let own_check =
                (matches!(key_kind, OwnKeyKind::Str) && !reg_fields.is_empty()).then(|| {
                    quote! {
                        if let #option::Some(__matched) = match #key_ident {
                            #(#own_match_arms,)*
                            _ => #option::None,
                        } {
                            return #result::Ok(#option::Some(#wrap_matched));
                        }
                    }
                });

            quote! {
                #[inline]
                fn match_str<__C>(&mut self, #ctx_var: __C, #key_ident: &str) -> #result<#option<Self::Field>, <__C as #context_t>::Error>
                where
                    __C: #context_t<Allocator = #allocator>,
                {
                    #own_check
                    #(#flat_match_str)*
                    #result::Ok(#option::None)
                }
            }
        }
    });

    let match_usize_fn = has_match_usize.then(|| {
        if flat_fields.is_empty() {
            quote! {
                #[inline]
                fn match_usize<__C>(&mut self, _: __C, #key_ident: usize) -> #result<#option<Self::Field>, <__C as #context_t>::Error>
                where
                    __C: #context_t<Allocator = #allocator>,
                {
                    #result::Ok(match #key_ident {
                        #(#own_match_arms,)*
                        _ => #option::None,
                    })
                }
            }
        } else {
            let own_check =
                (matches!(key_kind, OwnKeyKind::Usize) && !reg_fields.is_empty()).then(|| {
                    quote! {
                        if let #option::Some(__matched) = match #key_ident {
                            #(#own_match_arms,)*
                            _ => #option::None,
                        } {
                            return #result::Ok(#option::Some(#wrap_matched));
                        }
                    }
                });

            quote! {
                #[inline]
                fn match_usize<__C>(&mut self, #ctx_var: __C, #key_ident: usize) -> #result<#option<Self::Field>, <__C as #context_t>::Error>
                where
                    __C: #context_t<Allocator = #allocator>,
                {
                    #own_check
                    #(#flat_match_usize)*
                    #result::Ok(#option::None)
                }
            }
        }
    });

    let match_key_body = build_match_key_body(
        b,
        st,
        key_kind,
        &reg_fields,
        &flat_fields,
        &own_match_arms,
        &entry_ident,
    );

    let decode_field_body = if decode_field_arms.is_empty() {
        quote!(match #field_ident {})
    } else if reg_fields.is_empty() {
        quote! {
            match #field_expr {
                #(#decode_field_arms)*
            }
        }
    } else {
        let bind_ctx = cx
            .trace
            .then(|| quote!(let #ctx_var = #entry_decoder_t::cx(&#entry_ident);));
        let leave = cx.trace.then(|| quote!(#context_t::leave_field(#ctx_var);));
        quote! {
            #bind_ctx
            match #field_expr {
                #(#decode_field_arms)*
            }
            #leave
            #result::Ok(())
        }
    };

    let match_key_entry = if reg_fields.is_empty() && flat_fields.is_empty() {
        quote!(_)
    } else {
        quote!(#entry_ident)
    };
    let decode_field_entry = if decode_field_arms.is_empty() {
        quote!(_)
    } else {
        quote!(#entry_ident)
    };
    let finish_cx = if reg_fields.is_empty() && flat_fields.is_empty() {
        quote!(_)
    } else {
        quote!(#ctx_var)
    };
    let build_cx = if flat_fields.is_empty() {
        quote!(_)
    } else {
        quote!(#ctx_var)
    };
    let build_hint = if flat_fields.is_empty() {
        quote!(_)
    } else {
        quote!(#hint_ident)
    };

    Ok(quote! {
        #field_enum_def

        #field_token_def

        #[automatically_derived]
        #[allow(dead_code, unreachable_pub, clippy::type_complexity, clippy::just_underscores_and_digits)]
        #vis struct __FieldsBuilder #impl_generics
        #where_clause
        {
            #(#builder_struct_fields,)*
            _marker: #phantom_data<(fn() -> #type_ident #type_generics, &#lt (), fn() -> #allocator)>,
        }

        #[automatically_derived]
        #[allow(clippy::just_underscores_and_digits, clippy::type_complexity, unused_variables)]
        impl #impl_generics #fields_builder_t<#lt, #mode_ident, #allocator> for __FieldsBuilder #builder_ty_generics
        #where_clause
        {
            type Output = #type_ident #type_generics;
            type Field = #field_type_expr;

            #match_str_fn

            #match_usize_fn

            #[inline]
            fn match_key<__E>(&mut self, #match_key_entry: &mut __E) -> #result<#option<Self::Field>, <__E as #entry_decoder_t<#lt>>::Error>
            where
                __E: #entry_decoder_t<#lt, Allocator = #allocator>,
            {
                #match_key_body
            }

            #[inline]
            fn decode_field<__E>(&mut self, #field_ident: Self::Field, #decode_field_entry: __E) -> #result<(), <__E as #entry_decoder_t<#lt>>::Error>
            where
                __E: #entry_decoder_t<#lt, Allocator = #allocator>,
            {
                #decode_field_body
            }

            #[inline]
            fn finish<__C>(self, #finish_cx: __C) -> #result<Self::Output, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(#type_ident { #(#assigns,)* })
            }
        }

        #[automatically_derived]
        #[allow(clippy::type_complexity)]
        impl #impl_generics #decode_fields_t<#lt, #mode_ident, #allocator> for #type_ident #type_generics
        #where_clause
        {
            #is_incremental_const
            #is_catch_all_const
            #matches_str_const
            #matches_usize_const
            type Builder = __FieldsBuilder #builder_ty_generics;

            #[inline]
            fn build_fields<__C>(#build_cx: __C, #build_hint: #size_hint_t) -> #result<Self::Builder, <__C as #context_t>::Error>
            where
                __C: #context_t<Allocator = #allocator>,
            {
                #result::Ok(__FieldsBuilder {
                    #(#builder_inits,)*
                    _marker: #phantom_data,
                })
            }
        }
    })
}

fn build_match_key_body(
    b: &Build<'_>,
    st: &Body<'_>,
    key_kind: OwnKeyKind,
    reg_fields: &[&Field<'_>],
    flat_fields: &[&Field<'_>],
    own_match_arms: &[TokenStream],
    entry_ident: &Ident,
) -> TokenStream {
    let Tokens {
        context_t,
        decode_fields_t,
        decoder_t,
        entry_decoder_t,
        fields_builder_t,
        match_key_str,
        match_key_usize,
        messages,
        option,
        result,
        ..
    } = b.tokens;

    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let decode_t_decode = &b.decode_t_decode;
    let type_name = st.name.value;
    let name_ty = &st.name.ty;

    if flat_fields.is_empty() {
        if reg_fields.is_empty() {
            return quote!(#result::Ok(#option::None));
        }

        return match key_kind {
            OwnKeyKind::Str => quote! {
                #match_key_str::<#mode_ident, #allocator, _, _>(self, #entry_ident)
            },
            OwnKeyKind::Usize => quote! {
                #match_key_usize::<#mode_ident, #allocator, _, _>(self, #entry_ident)
            },
            OwnKeyKind::Other => match st.name.method {
                NameMethod::Sized => quote! {
                    let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(#entry_ident)?);
                    let __k: #name_ty = #decode_t_decode(__key)?;
                    #result::Ok(match __k {
                        #(#own_match_arms,)*
                        _ => #option::None,
                    })
                },
                NameMethod::Unsized(method) => {
                    let method = method.as_method_name();
                    quote! {
                        let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(#entry_ident)?);
                        #decoder_t::#method(__key, |__k: &#name_ty| {
                            #result::Ok(match __k {
                                #(#own_match_arms,)*
                                _ => #option::None,
                            })
                        })
                    }
                }
            },
        };
    }

    let has_reg = !reg_fields.is_empty();
    let wrap_matched = wrap_field_token(b, quote!(__matched));

    match key_kind {
        OwnKeyKind::Str | OwnKeyKind::Usize => {
            let is_str = matches!(key_kind, OwnKeyKind::Str);
            let mut prefix_lets = Vec::with_capacity(flat_fields.len());
            let mut prefix_idents = Vec::with_capacity(flat_fields.len());
            let mut phase_a_flats = Vec::with_capacity(flat_fields.len());
            let mut phase_b_flats = Vec::with_capacity(flat_fields.len());

            for (idx, f) in flat_fields.iter().enumerate() {
                let prefix_ident = Ident::new(&format!("__prefix_{idx}"), f.span);
                let variant = Ident::new(&format!("Flat{idx}"), f.span);
                let var = &f.var;
                let ty = f.ty;
                let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);

                let match_const = if is_str {
                    quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::MATCHES_STR)
                } else {
                    quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::MATCHES_USIZE)
                };

                let prefix_expr = if let Some(prev) = prefix_idents.last() {
                    quote!(#prev && #match_const)
                } else {
                    match_const
                };

                prefix_lets.push(quote!(let #prefix_ident: bool = #prefix_expr;));

                if is_str {
                    phase_a_flats.push(quote! {
                        if #prefix_ident {
                            if let #option::Some(__inner) = <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_str(&mut self.#var, __cx, __k)? {
                                return #result::Ok(#option::Some(__Field::#variant(__inner)));
                            }
                        }
                    });
                } else {
                    phase_a_flats.push(quote! {
                        if #prefix_ident {
                            if let #option::Some(__inner) = <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_usize(&mut self.#var, __cx, __k)? {
                                break '__phase_a #result::Ok(#option::Some(__Field::#variant(__inner)));
                            }
                        }
                    });
                }

                let wrap_inner = wrap_field_token(b, quote!(__Field::#variant(__inner)));

                phase_b_flats.push(quote! {
                    if !#prefix_ident {
                        let __mark = #context_t::mark(__cx);
                        let __cp = #entry_decoder_t::checkpoint(#entry_ident);

                        match <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_key(&mut self.#var, #entry_ident) {
                            #result::Ok(#option::Some(__inner)) => {
                                return #result::Ok(#option::Some(#wrap_inner));
                            }
                            #result::Ok(#option::None) => {
                                if let #option::Some(__cp) = __cp {
                                    #context_t::restore(__cx, &__mark);
                                    #entry_decoder_t::restore(#entry_ident, __cp);
                                }
                            }
                            #result::Err(__err) => {
                                if <#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::IS_CATCH_ALL {
                                    return #result::Err(__err);
                                }

                                if let #option::Some(__cp) = __cp {
                                    #context_t::restore(__cx, &__mark);
                                    #entry_decoder_t::restore(#entry_ident, __cp);
                                } else {
                                    return #result::Err(__err);
                                }
                            }
                        }
                    }
                });

                prefix_idents.push(prefix_ident);
            }

            let first_prefix = &prefix_idents[0];
            let last_prefix = &prefix_idents[prefix_idents.len() - 1];

            let own_check = has_reg.then(|| {
                if is_str {
                    quote! {
                        if let #option::Some(__matched) = match __k {
                            #(#own_match_arms,)*
                            _ => #option::None,
                        } {
                            return #result::Ok(#option::Some(__matched));
                        }
                    }
                } else {
                    quote! {
                        if let #option::Some(__matched) = match __k {
                            #(#own_match_arms,)*
                            _ => #option::None,
                        } {
                            break '__phase_a #result::Ok(#option::Some(__matched));
                        }
                    }
                }
            });

            let phase_a_decode = if is_str {
                quote! {
                    let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(#entry_ident)?);
                    #decoder_t::decode_unsized(__key, |__k: &str| {
                        #own_check
                        #(#phase_a_flats)*
                        #result::Ok(#option::None)
                    })
                }
            } else {
                quote! {{
                    let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(#entry_ident)?);
                    match #decode_t_decode(__key) {
                        #result::Ok(__k) => '__phase_a: {
                            let __k: usize = __k;
                            #own_check
                            #(#phase_a_flats)*
                            #result::Ok(#option::None)
                        },
                        #result::Err(__err) => #result::Err(__err),
                    }
                }}
            };

            let phase_a_cond = if has_reg {
                quote!(true)
            } else {
                quote!(#first_prefix)
            };

            quote! {
                #(#prefix_lets)*
                let __cx = #entry_decoder_t::cx(#entry_ident);

                if #phase_a_cond {
                    let __mark = #context_t::mark(__cx);
                    let __cp = #entry_decoder_t::checkpoint(#entry_ident);
                    let __res: #result<#option<_>, <__E as #entry_decoder_t<#lt>>::Error> = {
                        #phase_a_decode
                    };

                    match __res {
                        #result::Ok(#option::Some(__matched)) => return #result::Ok(#option::Some(#wrap_matched)),
                        #result::Ok(#option::None) | #result::Err(_) => {
                            if let #option::Some(__cp) = __cp {
                                #context_t::restore(__cx, &__mark);
                                #entry_decoder_t::restore(#entry_ident, __cp);
                            } else if !#last_prefix {
                                return #result::Err(#messages::flatten_unsupported(__cx, #type_name));
                            } else {
                                return #result::Ok(#option::None);
                            }
                        }
                    }
                }

                #(#phase_b_flats)*

                #result::Ok(#option::None)
            }
        }
        OwnKeyKind::Other => {
            let phase_a = has_reg.then(|| {
                let own_decode = match st.name.method {
                    NameMethod::Sized => quote! {{
                        let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(#entry_ident)?);
                        match #decode_t_decode(__key) {
                            #result::Ok(__k) => {
                                let __k: #name_ty = __k;
                                #result::Ok(match __k {
                                    #(#own_match_arms,)*
                                    _ => #option::None,
                                })
                            }
                            #result::Err(__err) => #result::Err(__err),
                        }
                    }},
                    NameMethod::Unsized(method) => {
                        let method = method.as_method_name();
                        quote! {{
                            let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(#entry_ident)?);
                            #decoder_t::#method(__key, |__k: &#name_ty| {
                                #result::Ok(match __k {
                                    #(#own_match_arms,)*
                                    _ => #option::None,
                                })
                            })
                        }}
                    }
                };

                quote! {
                    let __mark = #context_t::mark(__cx);
                    let __cp = #entry_decoder_t::checkpoint(#entry_ident);
                    let __res: #result<#option<_>, <__E as #entry_decoder_t<#lt>>::Error> = #own_decode;

                    match __res {
                        #result::Ok(#option::Some(__matched)) => return #result::Ok(#option::Some(#wrap_matched)),
                        #result::Ok(#option::None) | #result::Err(_) => {
                            if let #option::Some(__cp) = __cp {
                                #context_t::restore(__cx, &__mark);
                                #entry_decoder_t::restore(#entry_ident, __cp);
                            } else {
                                return #result::Err(#messages::flatten_unsupported(__cx, #type_name));
                            }
                        }
                    }
                }
            });

            let phase_b = flat_fields.iter().enumerate().map(|(idx, f)| {
                let variant = Ident::new(&format!("Flat{idx}"), f.span);
                let var = &f.var;
                let ty = f.ty;
                let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
                let wrap_inner = wrap_field_token(b, quote!(__Field::#variant(__inner)));

                quote! {
                    let __mark = #context_t::mark(__cx);
                    let __cp = #entry_decoder_t::checkpoint(#entry_ident);

                    match <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_key(&mut self.#var, #entry_ident) {
                        #result::Ok(#option::Some(__inner)) => {
                            return #result::Ok(#option::Some(#wrap_inner));
                        }
                        #result::Ok(#option::None) => {
                            if let #option::Some(__cp) = __cp {
                                #context_t::restore(__cx, &__mark);
                                #entry_decoder_t::restore(#entry_ident, __cp);
                            }
                        }
                        #result::Err(__err) => {
                            if <#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::IS_CATCH_ALL {
                                return #result::Err(__err);
                            }

                            if let #option::Some(__cp) = __cp {
                                #context_t::restore(__cx, &__mark);
                                #entry_decoder_t::restore(#entry_ident, __cp);
                            } else {
                                return #result::Err(__err);
                            }
                        }
                    }
                }
            });

            quote! {
                let __cx = #entry_decoder_t::cx(#entry_ident);
                #phase_a
                #(#phase_b)*
                #result::Ok(#option::None)
            }
        }
    }
}

/// Decode a non-flattened top-level tagged struct by delegating to its generated
/// `DecodeFields` builder, keeping each field's `Decode` call at a single site.
fn decode_tagged_via_builder(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    st: &Body<'_>,
) -> Result<(TokenStream, bool)> {
    let Ctxt {
        ctx_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        context_t,
        decode_fields_t,
        decode_map_fields_empty,
        decode_map_fields_key,
        decode_map_fields_str,
        decode_map_fields_usize,
        decoder_t,
        entry_decoder_t,
        fields_builder_t,
        map_decoder_t,
        messages,
        option,
        result,
        skip_field: skip_field_fn,
        ..
    } = b.tokens;

    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let type_name = st.name.value;
    let key_kind = own_key_kind(st);
    let fields_len = st.unskipped_fields().count();

    if cx.trace && cx.trace_body {
        if fields_len == 0 {
            return Ok((
                quote!(#decode_map_fields_empty::<Self, _>(#decoder_var, #type_name)),
                false,
            ));
        }

        match key_kind {
            OwnKeyKind::Str => {
                return Ok((
                    quote!(#decode_map_fields_str::<Self, _>(#decoder_var, #type_name, #fields_len)),
                    false,
                ));
            }
            OwnKeyKind::Usize => {
                return Ok((
                    quote!(#decode_map_fields_usize::<Self, _>(#decoder_var, #type_name, #fields_len)),
                    false,
                ));
            }
            OwnKeyKind::Other if matches!(st.name.method, NameMethod::Unsized(_)) => {
                return Ok((
                    quote!(#decode_map_fields_key::<Self, _>(#decoder_var, #type_name, #fields_len)),
                    false,
                ));
            }
            OwnKeyKind::Other => {}
        }
    }

    let struct_hint_static = b.cx.ident("STRUCT_HINT");
    let type_decoder_var = b.cx.ident("type_decoder");
    let struct_decoder_var = b.cx.ident("struct_decoder");
    let builder_var = b.cx.ident("builder");
    let key_var = b.cx.ident("key");
    let field_var = b.cx.ident("field");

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

    let decode_t_decode = &b.decode_t_decode;
    let name_ty = &st.name.ty;
    let arms: Vec<_> = st
        .regular_fields()
        .enumerate()
        .map(|(idx, f)| {
            let variant = Ident::new(&format!("Reg{idx}"), f.span);
            let arm = sized_arm(b, f.pattern, &f.name);
            quote!(#arm => #option::Some(__Field::#variant))
        })
        .collect();

    Ok((
        quote! {{
            #enter

            static #struct_hint_static: usize = #fields_len;

            #decoder_t::decode_map_hint(#decoder_var, #struct_hint_static, move |#type_decoder_var| {
                let mut #builder_var = <Self as #decode_fields_t<#lt, #mode_ident, #allocator>>::build_fields(
                    #ctx_var,
                    #map_decoder_t::size_hint(#type_decoder_var),
                )?;

                while let #option::Some(mut #struct_decoder_var) = #map_decoder_t::decode_entry(#type_decoder_var)? {
                    let #key_var: #name_ty = {
                        let #key_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                        #decode_t_decode(#key_var)?
                    };

                    match match #key_var { #(#arms,)* _ => #option::None } {
                        #option::Some(#field_var) => {
                            #fields_builder_t::decode_field(&mut #builder_var, #field_var, #struct_decoder_var)?;
                        }
                        #option::None => {
                            if #skip_field_fn(#struct_decoder_var)? {
                                return #result::Err(#messages::invalid_field_tag(#ctx_var, #type_name, &#key_var));
                            }
                        }
                    }
                }

                #leave
                #fields_builder_t::finish(#builder_var, #ctx_var)
            })
        }},
        true,
    ))
}

/// Decode a top-level tagged struct containing `#[musli(flatten)]` fields with
/// default decoding: compiles to single-pass `DecodeFields` when
/// `Self::IS_INCREMENTAL` is true, or falls back to `FlatDecoder` replay.
fn decode_tagged_flattened_struct(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    st: &Body<'_>,
) -> Result<TokenStream> {
    let Ctxt { decoder_var, .. } = *cx;

    let Tokens {
        decode_fields_t,
        decode_flattened_single_pass,
        result,
        ..
    } = b.tokens;

    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let type_name = st.name.value;

    let replay = decode_tagged_flattened_replay(cx, b, st, None, None)?;

    Ok(quote! {
        if <Self as #decode_fields_t<#lt, #mode_ident, #allocator>>::IS_INCREMENTAL {
            #decode_flattened_single_pass::<Self, _>(#decoder_var, #type_name)
        } else {
            #result::Ok({ #replay })
        }
    })
}

/// Single-pass decoding for an enum variant containing `#[musli(flatten)]`
/// fields (including internally tagged enum variants with `tag_entry`).
fn decode_tagged_flattened_variant_single_pass(
    cx: &Ctxt<'_>,
    b: &Build<'_>,
    st: &Body<'_>,
    variant_tag: Option<&Ident>,
    tag_entry: Option<&TagEntry<'_>>,
) -> Result<TokenStream> {
    let Ctxt {
        ctx_var,
        decoder_var,
        ..
    } = *cx;

    let Tokens {
        context_t,
        decode_fields_t,
        decoder_t,
        default_function,
        entry_decoder_t,
        fields_builder_t,
        map_decoder_t,
        messages,
        option,
        result,
        skip,
        skip_field: skip_field_fn,
        ..
    } = b.tokens;

    let lt = &b.p.lt;
    let allocator = &b.p.allocator;
    let mode_ident = b.expansion.mode_path(b.tokens);
    let decode_t_decode = &b.decode_t_decode;
    let type_name = st.name.value;
    let path = &st.path;
    let key_kind = own_key_kind(st);
    let static_name_var = b.cx.ident("FIELD_NAME");
    let static_name_type = st.name.ty();

    let type_decoder_var = b.cx.ident("type_decoder");
    let struct_decoder_var = b.cx.ident("struct_decoder");
    let key_var = b.cx.ident("key");
    let key_mark_var = b.cx.ident("key_mark");
    let cp_var = b.cx.ident("cp");
    let entry_index_var = b.cx.ident("entry_index");
    let is_tag_var = b.cx.ident("is_tag");
    let key_decoder_var = b.cx.ident("key_decoder");
    let field_enum = b.cx.type_with_span("VariantField", Span::call_site());
    let field_var = b.cx.ident("field");

    let reg_fields: Vec<&Field<'_>> = st.regular_fields().collect();
    let flat_fields: Vec<&Field<'_>> = st
        .unskipped_fields()
        .filter(|f| f.flatten.is_some())
        .collect();

    let mut reg_decls = Vec::new();
    let mut flat_decls = Vec::new();
    let mut enum_params = Vec::new();
    let mut enum_variants = Vec::new();
    let mut own_arms = Vec::new();
    let mut decode_arms = Vec::new();
    let mut flat_str_checks = Vec::new();
    let mut flat_usize_checks = Vec::new();
    let mut flat_key_checks = Vec::new();
    let mut assigns = Vec::new();

    for (idx, f) in reg_fields.iter().enumerate() {
        let variant = Ident::new(&format!("Reg{idx}"), f.span);
        let var = &f.var;
        let ty = f.ty;
        let name = &f.name;
        let decode_path = &f.decode_path.1;

        reg_decls.push(quote!(let mut #var: #option<#ty> = #option::None;));
        enum_variants.push(quote!(#variant));

        let arm = sized_arm(b, f.pattern, name);
        own_arms.push(quote!(#arm => #option::Some(#field_enum::#variant)));

        let (enter, leave) = field_trace_hooks(cx, b, st, f, &static_name_var);
        let field_decoder = f.decoder(b.tokens, &struct_decoder_var);

        decode_arms.push(quote! {
            #field_enum::#variant => {
                static #static_name_var: #static_name_type = #name;
                #enter
                let #struct_decoder_var = #entry_decoder_t::decode_value(#struct_decoder_var)?;
                #var = #option::Some(#decode_path(#field_decoder)?);
                #leave
            }
        });
    }

    for (idx, f) in flat_fields.iter().enumerate() {
        let variant = Ident::new(&format!("Flat{idx}"), f.span);
        let param = Ident::new(&format!("__VF{idx}"), f.span);
        let var = &f.var;
        let ty = f.ty;
        let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);

        enum_params.push(param.clone());
        enum_variants.push(quote!(#variant(#param)));

        flat_decls.push(quote! {
            let mut #var = <#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::build_fields(
                #ctx_var,
                #map_decoder_t::size_hint(#type_decoder_var),
            )?;
        });

        decode_arms.push(quote! {
            #field_enum::#variant(__inner) => {
                <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::decode_field(&mut #var, __inner, #struct_decoder_var)?;
            }
        });

        flat_str_checks.push(quote! {
            if let #option::Some(__inner) = <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_str(&mut #var, #ctx_var, __k)? {
                return #result::Ok(#option::Some(#field_enum::#variant(__inner)));
            }
        });

        flat_usize_checks.push(quote! {
            if let #option::Some(__inner) = <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_usize(&mut #var, #ctx_var, __k)? {
                break '__usize_match #option::Some(#field_enum::#variant(__inner));
            }
        });

        flat_key_checks.push(quote! {
            if #option::is_none(&#field_var) {
                let __mark = #context_t::mark(#ctx_var);
                let __cp = #entry_decoder_t::checkpoint(&#struct_decoder_var);

                match <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::match_key(&mut #var, &mut #struct_decoder_var) {
                    #result::Ok(#option::Some(__inner)) => {
                        #field_var = #option::Some(#field_enum::#variant(__inner));
                    }
                    #result::Ok(#option::None) => {
                        if let #option::Some(__cp) = __cp {
                            #context_t::restore(#ctx_var, &__mark);
                            #entry_decoder_t::restore(&mut #struct_decoder_var, __cp);
                        }
                    }
                    #result::Err(__err) => {
                        if <#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::IS_CATCH_ALL {
                            return #result::Err(__err);
                        }

                        if let #option::Some(__cp) = __cp {
                            #context_t::restore(#ctx_var, &__mark);
                            #entry_decoder_t::restore(&mut #struct_decoder_var, __cp);
                        } else {
                            return #result::Err(__err);
                        }
                    }
                }
            }
        });
    }

    for f in &st.all_fields {
        let member = &f.member;
        let var = &f.var;

        if let Some(init) = f.init_default(b) {
            assigns.push(quote!(#member: #init));
            continue;
        }

        if f.flatten.is_some() {
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            assigns.push(quote!(#member: <_ as #fields_builder_t<#lt, #field_mode, #allocator>>::finish(#var, #ctx_var)?));
            continue;
        }

        let name = &f.name;
        let formatted_tag = st.name.name_format(&static_name_var);

        let fallback = match f.default_attr {
            Some((span, None)) => quote_spanned!(span => #default_function()),
            Some((_, Some(path))) => quote!(#path()),
            None => quote! {{
                static #static_name_var: #static_name_type = #name;
                return #result::Err(#messages::expected_tag(#ctx_var, #type_name, #formatted_tag))
            }},
        };

        assigns.push(quote! {
            #member: match #var {
                #option::Some(#var) => #var,
                #option::None => #fallback,
            }
        });
    }

    let enum_def = quote! {
        #[allow(dead_code)]
        enum #field_enum<#(#enum_params),*> {
            #(#enum_variants,)*
        }
    };

    let field_enum_args = flat_fields.iter().map(|f| {
        let ty = f.ty;
        let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
        quote!(<<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::Builder as #fields_builder_t<#lt, #field_mode, #allocator>>::Field)
    });
    let field_enum_ty = quote!(#field_enum<#(#field_enum_args),*>);

    let (entry_index, step_over_tag) = match tag_entry {
        Some(&TagEntry { tag, index_var }) => {
            let tag_type = &tag.ty;
            let tag_value = tag.value;

            let decode_key = match tag.method {
                NameMethod::Sized => {
                    quote!(let _: #tag_type = #decode_t_decode(#key_decoder_var)?;)
                }
                NameMethod::Unsized(method) => {
                    let method = method.as_method_name();
                    quote!(#decoder_t::#method(#key_decoder_var, |_: &#tag_type| #result::Ok(()))?;)
                }
            };

            (
                Some(quote!(let mut #entry_index_var = 0usize;)),
                Some(quote! {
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
                }),
            )
        }
        None => (None, None),
    };

    let own_matches_str = reg_fields.is_empty() || matches!(key_kind, OwnKeyKind::Str);
    let own_matches_usize = reg_fields.is_empty() || matches!(key_kind, OwnKeyKind::Usize);

    let all_matches_str = if !own_matches_str {
        quote!(false)
    } else {
        let exprs = flat_fields.iter().map(|f| {
            let ty = f.ty;
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::MATCHES_STR)
        });
        quote!(#(#exprs)&&*)
    };

    let all_matches_usize = if !own_matches_usize {
        quote!(false)
    } else {
        let exprs = flat_fields.iter().map(|f| {
            let ty = f.ty;
            let field_mode = f.as_mode.unwrap_or(b.mode.mode_path);
            quote!(<#ty as #decode_fields_t<#lt, #field_mode, #allocator>>::MATCHES_USIZE)
        });
        quote!(#(#exprs)&&*)
    };

    let unsupported = match variant_tag {
        Some(variant_tag) => quote! {
            #messages::invalid_variant_field_tag(#ctx_var, #type_name, &#variant_tag, &#option::<()>::None)
        },
        None => quote! {
            #messages::invalid_field_tag(#ctx_var, #type_name, &#option::<()>::None)
        },
    };

    let unsupported_usize = match variant_tag {
        Some(variant_tag) => quote! {
            #messages::invalid_variant_field_tag(#ctx_var, #type_name, &#variant_tag, &#key_var)
        },
        None => quote! {
            #messages::invalid_field_tag(#ctx_var, #type_name, &#key_var)
        },
    };

    let own_str_arm = (matches!(key_kind, OwnKeyKind::Str) && !reg_fields.is_empty()).then(|| {
        quote! {
            if let #option::Some(__matched) = match __k {
                #(#own_arms,)*
                _ => #option::None,
            } {
                return #result::Ok(#option::Some(__matched));
            }
        }
    });

    let own_usize_arm =
        (matches!(key_kind, OwnKeyKind::Usize) && !reg_fields.is_empty()).then(|| {
            quote! {
                if let #option::Some(__matched) = match __k {
                    #(#own_arms,)*
                    _ => #option::None,
                } {
                    break '__usize_match #option::Some(__matched);
                }
            }
        });

    let d_param = cx.d_param;

    let own_general_check = (!reg_fields.is_empty()).then(|| {
        let name_ty = &st.name.ty;
        let try_own = match st.name.method {
            NameMethod::Sized => quote! {{
                let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(&mut #struct_decoder_var)?);
                match #decode_t_decode(__key) {
                    #result::Ok(__k) => {
                        let __k: #name_ty = __k;
                        #result::Ok(match __k {
                            #(#own_arms,)*
                            _ => #option::None,
                        })
                    }
                    #result::Err(__err) => #result::Err(__err),
                }
            }},
            NameMethod::Unsized(method) => {
                let method = method.as_method_name();
                quote! {{
                    let __key = #decoder_t::with_mode::<#mode_ident>(#entry_decoder_t::decode_key(&mut #struct_decoder_var)?);
                    #decoder_t::#method(__key, |__k: &#name_ty| {
                        #result::Ok(match __k {
                            #(#own_arms,)*
                            _ => #option::None,
                        })
                    })
                }}
            }
        };

        quote! {
            let __mark = #context_t::mark(#ctx_var);
            let __cp = #entry_decoder_t::checkpoint(&#struct_decoder_var);
            let __res: #result<#option<#field_enum_ty>, <#d_param as #decoder_t<#lt>>::Error> = #try_own;

            match __res {
                #result::Ok(#option::Some(__matched)) => {
                    #field_var = #option::Some(__matched);
                }
                #result::Ok(#option::None) | #result::Err(_) => {
                    if let #option::Some(__cp) = __cp {
                        #context_t::restore(#ctx_var, &__mark);
                        #entry_decoder_t::restore(&mut #struct_decoder_var, __cp);
                    } else {
                        return #result::Err(#messages::flatten_unsupported(#ctx_var, #type_name));
                    }
                }
            }
        }
    });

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
        #enum_def
        #enter

        #decoder_t::decode_map(#decoder_var, move |#type_decoder_var| {
            #(#reg_decls)*
            #(#flat_decls)*
            #entry_index

            while let #option::Some(mut #struct_decoder_var) = #map_decoder_t::decode_entry(#type_decoder_var)? {
                #step_over_tag

                if #all_matches_str {
                    let #field_var: #option<#field_enum_ty> = {
                        let #key_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                        #decoder_t::decode_unsized(#key_var, |__k: &str| {
                            #own_str_arm
                            #(#flat_str_checks)*
                            #result::Ok(#option::None)
                        })?
                    };

                    match #field_var {
                        #option::Some(#field_var) => {
                            match #field_var {
                                #(#decode_arms)*
                            }
                        }
                        #option::None => {
                            if #skip_field_fn(#struct_decoder_var)? {
                                return #result::Err(#unsupported);
                            }
                        }
                    }
                } else if #all_matches_usize {
                    let #key_var: usize = {
                        let #key_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;
                        #decode_t_decode(#key_var)?
                    };

                    let #field_var: #option<#field_enum_ty> = '__usize_match: {
                        let __k = #key_var;
                        #own_usize_arm
                        #(#flat_usize_checks)*
                        #option::None
                    };

                    match #field_var {
                        #option::Some(#field_var) => {
                            match #field_var {
                                #(#decode_arms)*
                            }
                        }
                        #option::None => {
                            if #skip_field_fn(#struct_decoder_var)? {
                                return #result::Err(#unsupported_usize);
                            }
                        }
                    }
                } else {
                    let #key_mark_var = #context_t::mark(#ctx_var);
                    let #cp_var = #entry_decoder_t::checkpoint(&#struct_decoder_var);
                    let mut #field_var: #option<#field_enum_ty> = #option::None;

                    #own_general_check
                    #(#flat_key_checks)*

                    match #field_var {
                        #option::Some(#field_var) => {
                            match #field_var {
                                #(#decode_arms)*
                            }
                        }
                        #option::None => {
                            if let #option::Some(#cp_var) = #cp_var {
                                #context_t::restore(#ctx_var, &#key_mark_var);
                                #entry_decoder_t::restore(&mut #struct_decoder_var, #cp_var);
                                let #key_var = #entry_decoder_t::decode_key(&mut #struct_decoder_var)?;

                                if #skip(#key_var)? || #skip_field_fn(#struct_decoder_var)? {
                                    return #result::Err(#unsupported);
                                }
                            } else if #skip_field_fn(#struct_decoder_var)? {
                                return #result::Err(#unsupported);
                            }
                        }
                    }
                }
            }

            #leave
            #result::Ok(#path { #(#assigns,)* })
        })?
    }})
}
