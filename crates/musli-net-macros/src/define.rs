use std::cell::RefCell;
use std::collections::HashSet;

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use syn::parse::{ParseStream, Parser};
use syn::spanned::Spanned;
use syn::{
    Attribute, GenericParam, Generics, Ident, LitStr, Path, Token, Type, Visibility, WhereClause,
};

/// Maximum byte length of a `MessageId`, matching `musli_net_core::MessageId::MAX_LEN`.
const MAX_ID_LEN: usize = 31;

/// List-level options parsed from leading `#![musli(...)]` inner attributes.
pub(super) struct Options {
    path: Path,
    namespace: Option<String>,
    vis: Option<Visibility>,
}

/// Split leading `#![musli(...)]` inner attributes off the input.
pub(super) fn split_options(input: TokenStream) -> Result<(Options, TokenStream), syn::Error> {
    let parser = |input: ParseStream| {
        let mut default_crate = None::<Path>;
        let mut explicit_crate = None::<Path>;
        let mut namespace = None::<String>;
        let mut vis = None::<Visibility>;

        for attr in input.call(Attribute::parse_inner)? {
            if !attr.path().is_ident("musli") {
                return Err(syn::Error::new(
                    attr.span(),
                    "Unsupported inner attribute, expected `#![musli(...)]`",
                ));
            }

            attr.parse_args_with(|input: ParseStream| {
                while !input.is_empty() {
                    if input.peek(Token![crate]) {
                        let kw = input.parse::<Token![crate]>()?;
                        input.parse::<Token![=]>()?;
                        let found = input.parse::<Path>()?;

                        if explicit_crate.replace(found).is_some() {
                            return Err(syn::Error::new(
                                kw.span(),
                                "`crate` is specified more than once",
                            ));
                        }
                    } else {
                        let key = input.parse::<Ident>()?;

                        if key == "__crate" {
                            input.parse::<Token![=]>()?;
                            default_crate = Some(input.parse::<Path>()?);
                        } else if key == "namespace" {
                            input.parse::<Token![=]>()?;
                            let lit = input.parse::<LitStr>()?;
                            let value = lit.value();
                            validate_namespace(&value, lit.span())?;

                            if namespace.replace(value).is_some() {
                                return Err(syn::Error::new(
                                    key.span(),
                                    "`namespace` is specified more than once",
                                ));
                            }
                        } else if key == "vis" {
                            input.parse::<Token![=]>()?;
                            let found = input.parse::<Visibility>()?;

                            if !input.is_empty() && !input.peek(Token![,]) {
                                return Err(syn::Error::new(
                                    input.span(),
                                    "Expected a Rust visibility such as `pub`, `pub(crate)`, or empty for private",
                                ));
                            }

                            if vis.replace(found).is_some() {
                                return Err(syn::Error::new(
                                    key.span(),
                                    "`vis` is specified more than once",
                                ));
                            }
                        } else {
                            return Err(syn::Error::new(
                                key.span(),
                                "Unsupported attribute, expected `crate`, `namespace` or `vis`",
                            ));
                        }
                    }

                    if !input.is_empty() {
                        input.parse::<Token![,]>()?;
                    }
                }

                Ok(())
            })?;
        }

        let rest = input.parse::<TokenStream>()?;
        let path = explicit_crate
            .or(default_crate)
            .unwrap_or_else(|| syn::parse_quote!(::musli_net_core));

        Ok((
            Options {
                path,
                namespace,
                vis,
            },
            rest,
        ))
    };

    parser.parse2(input)
}

pub(super) fn cx(opts: &Options) -> Context<'_> {
    let base = &opts.path;
    let errors = Vec::new();

    macro_rules! path {
        ($first:ident $(:: $remaining:ident)*) => {
            TraitPath {
                base,
                segments: vec![
                    Ident::new(stringify!($first), Span::call_site()),
                    $(Ident::new(stringify!($remaining), Span::call_site()),)*
                ],
            }
        }
    }

    Context {
        opts,
        t: Tokens {
            api: TraitPath {
                base,
                segments: Vec::new(),
            },
            message_id: path!(MessageId),
            id: path!(Id),
            id_set: path!(IdSet),
            fmt: path!(__macros::fmt),
            macro_new_id: path!(__macros::macro_new_id),
            brace: syn::token::Brace::default(),
            colon_colon: <Token![::]>::default(),
            enum_: <Token![enum]>::default(),
            eq: <Token![=]>::default(),
            impl_: <Token![impl]>::default(),
            semi: <Token![;]>::default(),
            type_: <Token![type]>::default(),
            anon_de_lt: syn::Lifetime::new("'__de", Span::call_site()),
        },
        errors: RefCell::new(errors),
    }
}

struct AssocType {
    attrs: Vec<Attribute>,
    type_: Token![type],
    what: Ident,
    generics: Generics,
    eq: Token![=],
    ty: Type,
    where_clause: Option<WhereClause>,
    semi: Token![;],
}

impl AssocType {
    #[inline]
    fn parse(
        attrs: Vec<Attribute>,
        type_: Token![type],
        what: Ident,
        input: ParseStream,
    ) -> syn::Result<Self> {
        Ok(Self {
            attrs,
            type_,
            what,
            generics: input.parse::<Generics>()?,
            eq: input.parse()?,
            ty: input.parse::<Type>()?,
            where_clause: input.parse()?,
            semi: input.parse()?,
        })
    }

    #[inline]
    fn span(&self) -> Span {
        let end = self.ty.span();
        self.what.span().join(end).unwrap_or(end)
    }
}

struct ImplType {
    attrs: Vec<Attribute>,
    impl_: Token![impl],
    generics: Generics,
    what: Ident,
    for_: Token![for],
    ty: Type,
    semi: Token![;],
}

impl ImplType {
    #[inline]
    fn parse(
        attrs: Vec<Attribute>,
        impl_: Token![impl],
        mut generics: Generics,
        what: Ident,
        input: ParseStream,
    ) -> syn::Result<Self> {
        let for_ = input.parse()?;
        let ty = input.parse::<Type>()?;
        generics.where_clause = input.parse()?;
        let semi = input.parse()?;

        Ok(Self {
            attrs,
            impl_,
            generics,
            what,
            for_,
            ty,
            semi,
        })
    }
}

mod kw {
    syn::custom_keyword!(include);
}

/// An `include <path> as <Name>;` declaration.
struct Include {
    attrs: Vec<Attribute>,
    path: Path,
    name: Ident,
}

impl Include {
    fn parse(
        cx: &Context,
        parsed_attrs: ParsedAttrs,
        attrs: Vec<Attribute>,
        input: ParseStream,
    ) -> syn::Result<Self> {
        parsed_attrs.deny(cx);

        input.parse::<kw::include>()?;
        let path = Path::parse_mod_style(input)?;
        input.parse::<Token![as]>()?;
        let name = input.parse::<Ident>()?;
        input.parse::<Token![;]>()?;

        if is_illegal(&name) {
            cx.errors.borrow_mut().push(syn::Error::new(
                name.span(),
                "Unsupported include name, this is used by generated enums",
            ));
        }

        Ok(Self { attrs, path, name })
    }

    /// The path of the included list as it is written, for diagnostics.
    fn path_string(&self) -> String {
        let mut out = String::new();

        if self.path.leading_colon.is_some() {
            out.push_str("::");
        }

        for (n, segment) in self.path.segments.iter().enumerate() {
            if n > 0 {
                out.push_str("::");
            }

            out.push_str(&segment.ident.to_string());
        }

        out
    }
}

#[derive(Default)]
struct ParsedAttrs {
    id: Option<(String, Span)>,
}

impl ParsedAttrs {
    fn deny(self, cx: &Context<'_>) {
        if let Some((_, span)) = &self.id {
            cx.errors.borrow_mut().push(syn::Error::new(
                *span,
                "The `#[musli(id = ..)]` attribute cannot be specified here",
            ));
        }
    }
}

struct TypeDeclBuilder {
    id: Option<(String, Span)>,
    attrs: Vec<Attribute>,
    vis: Visibility,
    #[allow(dead_code)]
    type_: Token![type],
    name: Ident,
    #[allow(dead_code)]
    semi: Token![;],
}

impl TypeDeclBuilder {
    fn parse(
        parsed_attrs: ParsedAttrs,
        attrs: Vec<Attribute>,
        vis: Visibility,
        type_: Token![type],
        input: ParseStream,
    ) -> syn::Result<Self> {
        let name = input.parse::<Ident>()?;
        let semi = input.parse::<Token![;]>()?;

        if is_illegal(&name) {
            return Err(syn::Error::new(
                name.span(),
                "Unsupported type name, this is used by generated enums",
            ));
        }

        Ok(Self {
            id: parsed_attrs.id,
            attrs,
            vis,
            type_,
            name,
            semi,
        })
    }
}

struct TypeDecl {
    id: String,
    valid_id: bool,
    attrs: Vec<Attribute>,
    vis: Visibility,
    #[allow(dead_code)]
    type_: Token![type],
    name: Ident,
    #[allow(dead_code)]
    semi: Token![;],
    endpoint: bool,
    broadcast: bool,
}

impl TypeDecl {
    fn implement(&self, cx: &Context, t: &mut TokenStream) {
        for attr in &self.attrs {
            attr.to_tokens(t);
        }

        self.vis.to_tokens(t);
        cx.t.enum_.to_tokens(t);
        self.name.to_tokens(t);
        cx.t.brace.surround(t, |_| {});

        t.extend(quote!(#[allow(deprecated)]));
        cx.t.impl_.to_tokens(t);
        self.name.to_tokens(t);
        cx.t.brace.surround(t, |t| {
            let doc = format!("The message id for [`{}`].", self.name);
            t.extend(quote!(#[doc = #doc]));
            self.vis.to_tokens(t);
            cx.define_id("ID", &self.id, self.valid_id, t);
        });
    }
}

struct Endpoint {
    attrs: Vec<Attribute>,
    impl_: Token![impl],
    generics: Generics,
    what: Ident,
    for_: Token![for],
    name: Ident,
    brace: syn::token::Brace,
    requests: Vec<ImplType>,
    res: AssocType,
}

impl Endpoint {
    fn parse(
        cx: &Context,
        parsed_attrs: ParsedAttrs,
        attrs: Vec<Attribute>,
        impl_: Token![impl],
        mut generics: Generics,
        what: Ident,
        input: ParseStream,
    ) -> syn::Result<Self> {
        parsed_attrs.deny(cx);

        if !generics.params.is_empty() {
            return Err(syn::Error::new_spanned(
                &generics,
                "`impl Endpoint` cannot declare generic parameters",
            ));
        }

        let for_ = input.parse()?;
        let name = input.parse::<Ident>()?;

        generics.where_clause = input.parse()?;

        let content;
        let brace = syn::braced!(content in input);

        let mut requests = Vec::new();
        let mut response = None::<AssocType>;

        while !content.is_empty() {
            let attrs = content.call(Attribute::parse_outer)?;

            if let Some(impl_) = content.parse::<Option<Token![impl]>>()? {
                let generics = content.parse::<Generics>()?;
                let what = content.parse::<Ident>()?;

                if what == "Request" {
                    requests.push(ImplType::parse(attrs, impl_, generics, what, &content)?);
                    continue;
                }

                return Err(syn::Error::new(
                    what.span(),
                    "Unsupported impl type, expected `Request`",
                ));
            }

            if let Some(type_) = content.parse::<Option<Token![type]>>()? {
                let what = content.parse::<Ident>()?;

                if what == "Response" {
                    if let Some(response) = response.take() {
                        cx.errors.borrow_mut().push(syn::Error::new(
                            response.span(),
                            "Expected at most one `Response`",
                        ));
                    }

                    response = Some(AssocType::parse(attrs, type_, what, &content)?);
                    continue;
                }

                return Err(syn::Error::new(
                    what.span(),
                    "Unsupported associated type, expected `Response`",
                ));
            }

            return Err(syn::Error::new(content.span(), "Expected `impl` or `type`"));
        }

        let Some(res) = response.take() else {
            return Err(syn::Error::new(name.span(), "Expected a `Response` type"));
        };

        Ok(Endpoint {
            attrs,
            impl_,
            generics,
            what,
            for_,
            name,
            brace,
            requests,
            res,
        })
    }

    fn implement(&self, cx: &Context, types: &mut [TypeDecl], t: &mut TokenStream) {
        let Some(ty) = types.iter_mut().find(|ty| ty.name == self.name) else {
            cx.errors.borrow_mut().push(syn::Error::new(
                self.name.span(),
                format_args!(
                    "Expected corresponding `type` declaration for `{}`",
                    self.name
                ),
            ));
            return;
        };

        if ty.endpoint {
            cx.errors.borrow_mut().push(syn::Error::new(
                self.name.span(),
                format_args!("Duplicate `impl Endpoint` for `{}`", self.name),
            ));
            return;
        }

        if ty.broadcast {
            cx.errors.borrow_mut().push(syn::Error::new(
                self.name.span(),
                format_args!(
                    "`{}` cannot implement both `Endpoint` and `Broadcast`",
                    self.name
                ),
            ));
            return;
        }

        ty.endpoint = true;

        let (impl_generics, type_generics, where_clause) = self.generics.split_for_impl();

        let res_generics = if self.res.generics.params.is_empty() {
            let lt = &cx.t.anon_de_lt;
            quote!(<#lt>)
        } else {
            let g = &self.res.generics;
            quote!(#g)
        };

        // Implement the Endpoint trait.
        {
            for attr in &self.attrs {
                attr.to_tokens(t);
            }

            self.impl_.to_tokens(t);
            impl_generics.to_tokens(t);
            cx.t.api.to_tokens(t);
            cx.t.colon_colon.to_tokens(t);
            self.what.to_tokens(t);
            self.for_.to_tokens(t);
            self.name.to_tokens(t);
            type_generics.to_tokens(t);
            where_clause.to_tokens(t);

            self.brace.surround(t, |t| {
                cx.define_id("ID", &ty.id, ty.valid_id, t);

                for attr in &self.res.attrs {
                    attr.to_tokens(t);
                }

                self.res.type_.to_tokens(t);
                self.res.what.to_tokens(t);
                res_generics.to_tokens(t);
                self.res.eq.to_tokens(t);
                self.res.ty.to_tokens(t);
                self.res.where_clause.to_tokens(t);
                self.res.semi.to_tokens(t);

                cx.do_not_implement("__do_not_implement_endpoint", t);
            });
        }

        // Implement the Decodable trait.
        {
            for attr in &self.attrs {
                attr.to_tokens(t);
            }

            self.impl_.to_tokens(t);
            impl_generics.to_tokens(t);
            cx.t.api.to_tokens(t);
            cx.t.colon_colon.to_tokens(t);
            Ident::new("Decodable", Span::call_site()).to_tokens(t);
            self.for_.to_tokens(t);
            self.name.to_tokens(t);
            type_generics.to_tokens(t);
            where_clause.to_tokens(t);

            self.brace.surround(t, |t| {
                for attr in &self.res.attrs {
                    attr.to_tokens(t);
                }

                self.res.type_.to_tokens(t);
                Ident::new("Type", Span::call_site()).to_tokens(t);
                res_generics.to_tokens(t);
                self.res.eq.to_tokens(t);
                self.res.ty.to_tokens(t);
                self.res.where_clause.to_tokens(t);
                self.res.semi.to_tokens(t);

                cx.do_not_implement("__do_not_implement_decodable", t);
            });
        }

        for req in &self.requests {
            for attr in &self.attrs {
                attr.to_tokens(t);
            }
            for attr in &req.attrs {
                attr.to_tokens(t);
            }

            let (impl_generics, _, where_clause) = req.generics.split_for_impl();

            req.impl_.to_tokens(t);
            impl_generics.to_tokens(t);
            cx.t.api.to_tokens(t);
            cx.t.colon_colon.to_tokens(t);
            req.what.to_tokens(t);
            req.for_.to_tokens(t);
            req.ty.to_tokens(t);
            where_clause.to_tokens(t);

            cx.t.brace.surround(t, |t| {
                cx.t.type_.to_tokens(t);
                Ident::new("Endpoint", Span::call_site()).to_tokens(t);
                cx.t.eq.to_tokens(t);
                self.name.to_tokens(t);
                req.semi.to_tokens(t);

                cx.do_not_implement("__do_not_implement_request", t);
            });
        }
    }
}

struct Broadcast {
    attrs: Vec<Attribute>,
    impl_: Token![impl],
    generics: Generics,
    what: Ident,
    for_: Token![for],
    name: Ident,
    brace: syn::token::Brace,
    events: Vec<ImplType>,
    event: Option<AssocType>,
}

impl Broadcast {
    fn parse(
        cx: &Context,
        parsed_attrs: ParsedAttrs,
        attrs: Vec<Attribute>,
        impl_: Token![impl],
        mut generics: Generics,
        what: Ident,
        input: ParseStream,
    ) -> syn::Result<Self> {
        parsed_attrs.deny(cx);

        if !generics.params.is_empty() {
            return Err(syn::Error::new_spanned(
                &generics,
                "`impl Broadcast` cannot declare generic parameters",
            ));
        }

        let for_ = input.parse()?;
        let name = input.parse::<Ident>()?;

        generics.where_clause = input.parse()?;

        let content;
        let brace = syn::braced!(content in input);

        let mut events = Vec::new();
        let mut event = None::<AssocType>;

        while !content.is_empty() {
            let attrs = content.call(Attribute::parse_outer)?;

            if let Some(impl_) = content.parse::<Option<Token![impl]>>()? {
                let generics = content.parse::<Generics>()?;
                let what = content.parse::<Ident>()?;

                if what == "Event" {
                    events.push(ImplType::parse(attrs, impl_, generics, what, &content)?);
                    continue;
                }

                return Err(syn::Error::new(
                    what.span(),
                    "Unsupported impl type, expected `Event`",
                ));
            }

            if let Some(type_) = content.parse::<Option<Token![type]>>()? {
                let what = content.parse::<Ident>()?;

                if what == "Event" {
                    if let Some(prev) = event.take() {
                        cx.errors.borrow_mut().push(syn::Error::new(
                            prev.span(),
                            "Expected at most one `Event` type",
                        ));
                    }

                    event = Some(AssocType::parse(attrs, type_, what, &content)?);
                    continue;
                }

                return Err(syn::Error::new(
                    what.span(),
                    "Unsupported associated type, expected `Event`",
                ));
            }

            return Err(syn::Error::new(content.span(), "Expected `impl` or `type`"));
        }

        if events.is_empty() {
            return Err(syn::Error::new(
                name.span(),
                "Expected at least one `Event`",
            ));
        }

        Ok(Self {
            attrs,
            impl_,
            generics,
            what,
            for_,
            name,
            brace,
            events,
            event,
        })
    }

    fn implement(&self, cx: &Context, types: &mut [TypeDecl], t: &mut TokenStream) {
        let Some(ty) = types.iter_mut().find(|ty| ty.name == self.name) else {
            cx.errors.borrow_mut().push(syn::Error::new(
                self.name.span(),
                format_args!(
                    "Expected corresponding `type` declaration for `{}`",
                    self.name
                ),
            ));
            return;
        };

        if ty.broadcast {
            cx.errors.borrow_mut().push(syn::Error::new(
                self.name.span(),
                format_args!("Duplicate `impl Broadcast` for `{}`", self.name),
            ));
            return;
        }

        if ty.endpoint {
            cx.errors.borrow_mut().push(syn::Error::new(
                self.name.span(),
                format_args!(
                    "`{}` cannot implement both `Endpoint` and `Broadcast`",
                    self.name
                ),
            ));
            return;
        }

        ty.broadcast = true;

        let (impl_generics, type_generics, where_clause) = self.generics.split_for_impl();

        {
            for attr in &self.attrs {
                attr.to_tokens(t);
            }

            self.impl_.to_tokens(t);
            impl_generics.to_tokens(t);
            cx.t.api.to_tokens(t);
            cx.t.colon_colon.to_tokens(t);
            self.what.to_tokens(t);
            self.for_.to_tokens(t);
            self.name.to_tokens(t);
            type_generics.to_tokens(t);
            where_clause.to_tokens(t);

            self.brace.surround(t, |t| {
                cx.define_id("ID", &ty.id, ty.valid_id, t);

                t.extend(quote! {
                    fn __do_not_implement_broadcast() {}
                });
            });
        }

        let api = &cx.t.api;
        let name = &self.name;
        let broadcast_attrs = &self.attrs;

        if let Some(ev) = &self.event {
            let ev_attrs = &ev.attrs;
            let ev_ty = &ev.ty;

            let lt = ev
                .generics
                .lifetimes()
                .next()
                .map(|lt| &lt.lifetime)
                .unwrap_or(&cx.t.anon_de_lt);

            let event_where = &ev.where_clause;

            let ev_generics = if ev.generics.params.is_empty() {
                quote!(<#lt>)
            } else {
                let g = &ev.generics;
                quote!(#g)
            };

            t.extend(quote! {
                #(#broadcast_attrs)*
                impl #impl_generics #api::BroadcastWithEvent for #name #type_generics #where_clause {
                    #(#ev_attrs)*
                    type Event #ev_generics = #ev_ty #event_where;

                    fn __do_not_implement_broadcast_with_event() {}
                }

                #(#broadcast_attrs)*
                impl #impl_generics #api::Decodable for #name #type_generics #where_clause {
                    #(#ev_attrs)*
                    type Type #ev_generics = #ev_ty #event_where;

                    fn __do_not_implement_decodable() {}
                }
            });
        } else if let Some((decode_lt, primary_ty, ev_attrs)) = self.infer_primary_event(cx) {
            t.extend(quote! {
                #(#broadcast_attrs)*
                impl #impl_generics #api::BroadcastWithEvent for #name #type_generics #where_clause {
                    #(#ev_attrs)*
                    type Event<#decode_lt> = #primary_ty;

                    fn __do_not_implement_broadcast_with_event() {}
                }

                #(#broadcast_attrs)*
                impl #impl_generics #api::Decodable for #name #type_generics #where_clause {
                    #(#ev_attrs)*
                    type Type<#decode_lt> = #primary_ty;

                    fn __do_not_implement_decodable() {}
                }
            });
        }

        for ev in &self.events {
            for attr in &self.attrs {
                attr.to_tokens(t);
            }
            for attr in &ev.attrs {
                attr.to_tokens(t);
            }

            let (impl_generics, _, where_clause) = ev.generics.split_for_impl();

            ev.impl_.to_tokens(t);
            impl_generics.to_tokens(t);
            cx.t.api.to_tokens(t);
            cx.t.colon_colon.to_tokens(t);
            ev.what.to_tokens(t);
            ev.for_.to_tokens(t);
            ev.ty.to_tokens(t);
            where_clause.to_tokens(t);

            cx.t.brace.surround(t, |t| {
                cx.t.type_.to_tokens(t);
                Ident::new("Broadcast", Span::call_site()).to_tokens(t);
                cx.t.eq.to_tokens(t);
                self.name.to_tokens(t);
                cx.t.semi.to_tokens(t);

                cx.do_not_implement("__do_not_implement_event", t);
            });
        }
    }

    /// Infer the primary event when no explicit `type Event` was given.
    ///
    /// Picks the first `impl Event` with no type or const generic parameters,
    /// no where clause, and at most one unbounded lifetime parameter (with any
    /// lifetime name).
    fn infer_primary_event<'a>(
        &'a self,
        cx: &'a Context<'_>,
    ) -> Option<(&'a syn::Lifetime, &'a Type, &'a [Attribute])> {
        for ev in &self.events {
            if ev.generics.where_clause.is_some() {
                continue;
            }

            let mut lifetime = None;
            let mut usable = true;

            for param in &ev.generics.params {
                match param {
                    GenericParam::Lifetime(lt) if lifetime.is_none() && lt.bounds.is_empty() => {
                        lifetime = Some(&lt.lifetime);
                    }
                    _ => {
                        usable = false;
                        break;
                    }
                }
            }

            if usable {
                return Some((
                    lifetime.unwrap_or(&cx.t.anon_de_lt),
                    &ev.ty,
                    ev.attrs.as_slice(),
                ));
            }
        }

        None
    }
}

pub(super) fn expand(cx: &Context, input: TokenStream) -> TokenStream {
    let mut builders = Vec::new();
    let mut endpoints = Vec::new();
    let mut broadcasts = Vec::new();
    let mut includes = Vec::<Include>::new();

    let parser = |input: ParseStream| {
        while !input.is_empty() {
            let mut attrs = Vec::new();
            let mut parsed_attrs = ParsedAttrs::default();

            for attr in input.call(Attribute::parse_outer)? {
                if !attr.path().is_ident("musli") {
                    attrs.push(attr);
                    continue;
                }

                let result = attr.parse_args_with(|input: ParseStream| {
                    while !input.is_empty() {
                        let key = input.parse::<Ident>()?;

                        if key == "id" {
                            input.parse::<Token![=]>()?;
                            let lit = input.parse::<LitStr>()?;
                            let id = lit.value();
                            if parsed_attrs.id.replace((id, lit.span())).is_some() {
                                return Err(syn::Error::new(
                                    key.span(),
                                    "`id` is specified more than once",
                                ));
                            }
                        } else {
                            return Err(syn::Error::new(
                                key.span(),
                                "Unsupported attribute, expected `id`",
                            ));
                        }

                        if !input.is_empty() {
                            input.parse::<Token![,]>()?;
                        }
                    }

                    Ok(())
                });

                if let Err(error) = result {
                    cx.errors.borrow_mut().push(error);
                }
            }

            let vis = input.parse::<Visibility>()?;

            if input.peek(kw::include) {
                if !matches!(vis, Visibility::Inherited) {
                    return Err(syn::Error::new(
                        vis.span(),
                        "`include` cannot be preceded by visibility",
                    ));
                }

                includes.push(Include::parse(cx, parsed_attrs, attrs, input)?);
                continue;
            }

            if let Some(type_) = input.parse::<Option<Token![type]>>()? {
                let result = TypeDeclBuilder::parse(parsed_attrs, attrs, vis, type_, input);

                match result {
                    Ok(ty) => builders.push(ty),
                    Err(error) => cx.errors.borrow_mut().push(error),
                }

                continue;
            };

            if let Some(impl_) = input.parse::<Option<Token![impl]>>()? {
                if !matches!(vis, Visibility::Inherited) {
                    return Err(syn::Error::new(
                        vis.span(),
                        "`impl` cannot be preceded by visibility",
                    ));
                }

                let generics = input.parse::<Generics>()?;
                let what = input.parse::<Ident>()?;

                if what == "Endpoint" {
                    endpoints.push(Endpoint::parse(
                        cx,
                        parsed_attrs,
                        attrs,
                        impl_,
                        generics,
                        what,
                        input,
                    )?);

                    continue;
                }

                if what == "Broadcast" {
                    broadcasts.push(Broadcast::parse(
                        cx,
                        parsed_attrs,
                        attrs,
                        impl_,
                        generics,
                        what,
                        input,
                    )?);

                    continue;
                }

                return Err(syn::Error::new(
                    what.span(),
                    "Expected `Endpoint` or `Broadcast`",
                ));
            }

            return Err(syn::Error::new(
                input.span(),
                "Expected `type`, `impl` or `include`",
            ));
        }

        Ok(())
    };

    let result = parser.parse2(input);

    if let Err(error) = result {
        cx.errors.borrow_mut().push(error);
    }

    let mut used = HashSet::new();
    let mut types = Vec::with_capacity(builders.len());

    for ty in builders {
        let (id, span, is_default) = match ty.id {
            Some((id, span)) => (id, span, false),
            None => {
                let id = match &cx.opts.namespace {
                    Some(ns) => format!("{ns}.{}", ty.name),
                    None => ty.name.to_string(),
                };
                (id, ty.name.span(), true)
            }
        };

        let mut valid_id = true;

        if let Err(error) = validate_user_id(&id, span, is_default) {
            cx.errors.borrow_mut().push(error);
            valid_id = false;
        } else if !used.insert(id.clone()) {
            cx.errors.borrow_mut().push(syn::Error::new(
                span,
                format_args!("Message id `{id}` is already used"),
            ));
            valid_id = false;
        }

        types.push(TypeDecl {
            id,
            valid_id,
            attrs: ty.attrs,
            vis: ty.vis,
            type_: ty.type_,
            name: ty.name,
            semi: ty.semi,
            endpoint: false,
            broadcast: false,
        });
    }

    let gen_vis = resolve_visibility(cx, &types);

    let mut tokens = TokenStream::new();

    for ty in &types {
        ty.implement(cx, &mut tokens);
    }

    for endpoint in endpoints {
        endpoint.implement(cx, &mut types, &mut tokens);
    }

    for broadcast in broadcasts {
        broadcast.implement(cx, &mut types, &mut tokens);
    }

    for (n, include) in includes.iter().enumerate() {
        let clashes_type = types.iter().any(|ty| ty.name == include.name);
        let clashes_include = includes[..n].iter().any(|i| i.name == include.name);

        if clashes_type || clashes_include {
            cx.errors.borrow_mut().push(syn::Error::new(
                include.name.span(),
                format_args!(
                    "The name `{}` is already used by another `type` or `include`",
                    include.name
                ),
            ));
        }
    }

    let message_id = &cx.t.message_id;
    let fmt = &cx.t.fmt;
    let id = &cx.t.id;

    let requests = types.iter().filter(|ty| ty.endpoint).collect::<Vec<_>>();

    tokens.extend(id_enum(
        cx,
        &gen_vis,
        quote!(Request),
        "Enum of request types used in this protocol.",
        &requests,
        &includes,
    ));

    let events = types.iter().filter(|ty| ty.broadcast).collect::<Vec<_>>();

    tokens.extend(id_enum(
        cx,
        &gen_vis,
        quote!(Event),
        "Enum of event types used in this protocol.",
        &events,
        &includes,
    ));

    // Every id this list declares must be unused by the lists it includes,
    // and the lists it includes must not share an id with each other. Both
    // are checked when the constant is evaluated, since the ids of an
    // included list are only known to the compiler.
    //
    // Each check is its own constant spanned to the offending `include`, so
    // that is where the error is reported.
    for ty in types.iter().filter(|ty| ty.valid_id) {
        let name = &ty.name;

        for include in &includes {
            let path = &include.path;
            let message = format!(
                "The message id of `{name}` is also used by the included `{}`",
                include.path_string()
            );

            tokens.extend(quote_spanned! { path.span() =>
                const _: () = {
                    if <#path::Request as #id>::IDS.contains(#name::ID)
                        || <#path::Event as #id>::IDS.contains(#name::ID)
                    {
                        ::core::panic!(#message);
                    }
                };
            });
        }
    }

    for (n, a) in includes.iter().enumerate() {
        for b in &includes[n + 1..] {
            let message = format!(
                "The included `{}` and `{}` use the same message id",
                a.path_string(),
                b.path_string()
            );

            let (a, b) = (&a.path, &b.path);

            tokens.extend(quote_spanned! { b.span() =>
                const _: () = {
                    if !(<#a::Request as #id>::IDS.is_disjoint(&<#b::Request as #id>::IDS)
                        && <#a::Request as #id>::IDS.is_disjoint(&<#b::Event as #id>::IDS)
                        && <#a::Event as #id>::IDS.is_disjoint(&<#b::Request as #id>::IDS)
                        && <#a::Event as #id>::IDS.is_disjoint(&<#b::Event as #id>::IDS))
                    {
                        ::core::panic!(#message);
                    }
                };
            });
        }
    }

    let valid_types = types.iter().filter(|ty| ty.valid_id).collect::<Vec<_>>();
    let idents = valid_types.iter().map(|ty| &ty.name).collect::<Vec<_>>();
    let id_strs = valid_types
        .iter()
        .map(|ty| ty.id.as_str())
        .collect::<Vec<_>>();

    // Ids of included lists are debugged through the composed enums, which
    // name the list and the endpoint or broadcast, like `Auth(Login)`.
    let (included_variants, included_fmt, included_lookup) = if includes.is_empty() {
        (quote!(), quote!(), quote!())
    } else {
        (
            quote! {
                Request(Request),
                Event(Event),
            },
            quote! {
                __DebugId::Request(ref id) => #fmt::Debug::fmt(id, f),
                __DebugId::Event(ref id) => #fmt::Debug::fmt(id, f),
            },
            quote! {
                if let ::core::option::Option::Some(id) = <Request as #id>::try_from_id(id) {
                    return __DebugId::Request(id);
                }

                if let ::core::option::Option::Some(id) = <Event as #id>::try_from_id(id) {
                    return __DebugId::Event(id);
                }
            },
        )
    };

    let debug_body = if idents.is_empty() {
        quote! {
            #included_lookup
            __DebugId::Unknown(id)
        }
    } else {
        quote! {
            match id.as_str() {
                #(#id_strs => __DebugId::Known(::core::stringify!(#idents)),)*
                _ => {
                    #included_lookup
                    __DebugId::Unknown(id)
                }
            }
        }
    };

    let known_variant = if idents.is_empty() {
        quote!()
    } else {
        quote!(Known(&'static str),)
    };

    let known_fmt = if idents.is_empty() {
        quote!()
    } else {
        quote!(__DebugId::Known(name) => f.write_str(name),)
    };

    tokens.extend(quote! {
        /// Debug a message id.
        ///
        /// This returns a type which implements `fmt::Debug` by writing the
        /// name of the message the identifier belongs to.
        #gen_vis fn debug_id(id: #message_id) -> impl #fmt::Debug {
            enum __DebugId {
                #known_variant
                #included_variants
                Unknown(#message_id),
            }

            impl #fmt::Debug for __DebugId {
                fn fmt(&self, f: &mut #fmt::Formatter<'_>) -> #fmt::Result {
                    match *self {
                        #known_fmt
                        #included_fmt
                        __DebugId::Unknown(id) => f.debug_tuple("Unknown").field(&id.as_str()).finish(),
                    }
                }
            }

            #debug_body
        }
    });

    tokens
}

/// Generate one of the `Request` or `Event` enums, with a variant for each of
/// `types` and for each included list.
fn id_enum(
    cx: &Context,
    vis: &Visibility,
    ty: TokenStream,
    doc: &str,
    types: &[&TypeDecl],
    includes: &[Include],
) -> TokenStream {
    let message_id = &cx.t.message_id;
    let id = &cx.t.id;
    let id_set = &cx.t.id_set;

    let names = types.iter().map(|t| &t.name).collect::<Vec<_>>();
    let valid_types = types.iter().filter(|t| t.valid_id).collect::<Vec<_>>();
    let valid_names = valid_types.iter().map(|t| &t.name).collect::<Vec<_>>();
    let valid_id_strs = valid_types
        .iter()
        .map(|t| t.id.as_str())
        .collect::<Vec<_>>();

    let include_names = includes.iter().map(|i| &i.name).collect::<Vec<_>>();
    let include_paths = includes.iter().map(|i| &i.path).collect::<Vec<_>>();

    let try_from_body = if valid_names.is_empty() {
        if includes.is_empty() {
            quote! {
                let _ = id;
                ::core::option::Option::None
            }
        } else {
            quote! {
                #(
                    if let ::core::option::Option::Some(id) = <#include_paths::#ty as #id>::try_from_id(id) {
                        return ::core::option::Option::Some(Self::#include_names(id));
                    }
                )*

                ::core::option::Option::None
            }
        }
    } else {
        quote! {
            match id.as_str() {
                #(#valid_id_strs => ::core::option::Option::Some(Self::#valid_names),)*
                _ => {
                    #(
                        if let ::core::option::Option::Some(id) = <#include_paths::#ty as #id>::try_from_id(id) {
                            return ::core::option::Option::Some(Self::#include_names(id));
                        }
                    )*

                    ::core::option::Option::None
                }
            }
        }
    };

    let variant_docs = types
        .iter()
        .map(|t| {
            let docs: Vec<_> = t
                .attrs
                .iter()
                .filter(|a| a.path().is_ident("doc"))
                .collect();
            if docs.is_empty() {
                let fallback = format!("Identifier for [`{}`].", t.name);
                quote!(#[doc = #fallback])
            } else {
                quote!(#(#docs)*)
            }
        })
        .collect::<Vec<_>>();

    let include_variant_attrs = includes
        .iter()
        .map(|i| {
            let attrs = i.attrs.as_slice();
            let has_doc = attrs.iter().any(|a| a.path().is_ident("doc"));
            if has_doc {
                quote!(#(#attrs)*)
            } else {
                let fallback = format!("Identifier from included `{}`.", i.name);
                quote!(#[doc = #fallback] #(#attrs)*)
            }
        })
        .collect::<Vec<_>>();

    quote! {
        #[doc = #doc]
        #[derive(
            ::core::fmt::Debug,
            ::core::clone::Clone,
            ::core::marker::Copy,
            ::core::cmp::PartialEq,
            ::core::cmp::Eq,
            ::core::cmp::PartialOrd,
            ::core::cmp::Ord,
            ::core::hash::Hash,
        )]
        #vis enum #ty {
            #(#variant_docs #names,)*
            #(#include_variant_attrs #include_names(#include_paths::#ty),)*
            /// A message id which is not part of this protocol.
            Unknown(#message_id),
        }

        #[allow(deprecated)]
        impl #id for #ty {
            const IDS: #id_set = #id_set::new(
                &[#(#valid_names::ID,)*],
                &[#(&<#include_paths::#ty as #id>::IDS,)*],
            );

            #[inline]
            fn id(&self) -> #message_id {
                match *self {
                    #(Self::#names => #names::ID,)*
                    #(Self::#include_names(ref id) => <#include_paths::#ty as #id>::id(id),)*
                    Self::Unknown(id) => id,
                }
            }

            #[inline]
            fn from_id(id: #message_id) -> Self {
                match <Self as #id>::try_from_id(id) {
                    ::core::option::Option::Some(id) => id,
                    ::core::option::Option::None => Self::Unknown(id),
                }
            }

            #[inline]
            fn try_from_id(id: #message_id) -> ::core::option::Option<Self> {
                #try_from_body
            }
        }
    }
}

fn resolve_visibility(cx: &Context<'_>, types: &[TypeDecl]) -> Visibility {
    if let Some(vis) = &cx.opts.vis {
        return vis.clone();
    }

    if types.is_empty()
        || types
            .iter()
            .any(|ty| matches!(ty.vis, Visibility::Public(_)))
    {
        return syn::parse_quote!(pub);
    }

    let mut restricted: Option<(String, &Visibility)> = None;

    for ty in types {
        if let Visibility::Restricted(_) = &ty.vis {
            let key = ty.vis.to_token_stream().to_string();

            if let Some((prev_key, _)) = &restricted {
                if prev_key != &key {
                    cx.errors.borrow_mut().push(syn::Error::new(
                        ty.vis.span(),
                        "Cannot infer visibility from mixed restricted visibilities; specify `#![musli(vis = ...)]`",
                    ));
                    return Visibility::Inherited;
                }
            } else {
                restricted = Some((key, &ty.vis));
            }
        }
    }

    match restricted {
        Some((_, vis)) => vis.clone(),
        None => Visibility::Inherited,
    }
}

struct Tokens<'a> {
    api: TraitPath<'a>,
    message_id: TraitPath<'a>,
    id: TraitPath<'a>,
    id_set: TraitPath<'a>,
    fmt: TraitPath<'a>,
    macro_new_id: TraitPath<'a>,
    brace: syn::token::Brace,
    colon_colon: Token![::],
    enum_: Token![enum],
    eq: Token![=],
    impl_: Token![impl],
    semi: Token![;],
    type_: Token![type],
    anon_de_lt: syn::Lifetime,
}

pub(super) struct Context<'a> {
    opts: &'a Options,
    t: Tokens<'a>,
    errors: RefCell<Vec<syn::Error>>,
}

impl Context<'_> {
    /// Coerce context into compile errors.
    pub(super) fn into_compile_errors(self) -> Option<TokenStream> {
        let errors = self.errors.into_inner();

        if errors.is_empty() {
            return None;
        }

        let mut tokens = TokenStream::new();

        for error in errors {
            let compile_error = error.to_compile_error();
            tokens.extend(compile_error);
        }

        Some(tokens)
    }

    fn do_not_implement(&self, name: &str, t: &mut TokenStream) {
        let name = Ident::new(name, Span::call_site());
        t.extend(quote!(fn #name() {}));
    }

    fn define_id(&self, name: &str, value: &str, valid: bool, t: &mut TokenStream) {
        // Already reported during validation.
        if !valid {
            return;
        }

        let name = Ident::new(name, Span::call_site());
        let message_id = &self.t.message_id;
        let macro_new_id = &self.t.macro_new_id;

        t.extend(quote! {
            const #name: #message_id = #macro_new_id(#value);
        });
    }
}

struct TraitPath<'a> {
    base: &'a Path,
    segments: Vec<Ident>,
}

impl ToTokens for TraitPath<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let colon_colon = <Token![::]>::default();

        self.base.to_tokens(tokens);

        for segment in &self.segments {
            colon_colon.to_tokens(tokens);
            segment.to_tokens(tokens);
        }
    }
}

fn validate_namespace(ns: &str, span: Span) -> Result<(), syn::Error> {
    if ns.is_empty() {
        return Err(syn::Error::new(span, "Namespace cannot be empty"));
    }

    if ns.starts_with('.') || ns.ends_with('.') {
        return Err(syn::Error::new(
            span,
            "Namespace cannot start or end with `.`",
        ));
    }

    if ns.starts_with('$') {
        return Err(syn::Error::new(
            span,
            "Namespace cannot start with `$`, which is reserved for protocol control messages",
        ));
    }

    if !ns.bytes().all(is_user_id_byte) {
        return Err(syn::Error::new(
            span,
            "Namespace may only contain ASCII letters, digits, `.`, `_`, `-`, `/` and `:`",
        ));
    }

    Ok(())
}

fn validate_user_id(id: &str, span: Span, is_default: bool) -> Result<(), syn::Error> {
    if id.is_empty() {
        return Err(syn::Error::new(span, "Message id cannot be empty"));
    }

    if id.starts_with('$') {
        return Err(syn::Error::new(
            span,
            format_args!(
                "Message id `{id}` cannot start with `$`, which is reserved for protocol control messages"
            ),
        ));
    }

    if id.len() > MAX_ID_LEN {
        if is_default {
            return Err(syn::Error::new(
                span,
                format_args!(
                    "Default message id `{id}` is {} bytes, exceeding the {MAX_ID_LEN} byte limit; specify a shorter id with `#[musli(id = \"...\")]`",
                    id.len()
                ),
            ));
        } else {
            return Err(syn::Error::new(
                span,
                format_args!(
                    "Message id `{id}` is {} bytes, exceeding the {MAX_ID_LEN} byte limit",
                    id.len()
                ),
            ));
        }
    }

    if !id.bytes().all(is_user_id_byte) {
        return Err(syn::Error::new(
            span,
            format_args!(
                "Message id `{id}` may only contain ASCII letters, digits, `.`, `_`, `-`, `/` and `:`"
            ),
        ));
    }

    Ok(())
}

fn is_user_id_byte(b: u8) -> bool {
    matches!(
        b,
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'/' | b':'
    )
}

fn is_illegal(ident: &Ident) -> bool {
    ident == "Event" || ident == "Request" || ident == "Unknown"
}
