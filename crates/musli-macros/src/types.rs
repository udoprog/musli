use std::collections::BTreeMap;

use proc_macro2::{Group, Span, TokenStream, TokenTree};
use quote::{ToTokens, quote};
use syn::Token;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;

#[derive(Debug, Clone, Copy)]
pub(super) enum Ty {
    /// `str`.
    Str,
    /// `[u8]`.
    Bytes,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Extra {
    /// `type Type = Never;`
    None,
    /// `type Error = <Self::Cx as Context>::Error;`
    Error,
    /// `type Allocator = <Self::Cx as Context>::Allocator;`
    Allocator,
    /// An associated visitor type.
    Visitor(Ty),
}

pub(super) const ENCODER_TYPES: &[(&str, Extra)] = &[
    ("Error", Extra::Error),
    ("EncodeSome", Extra::None),
    ("EncodePack", Extra::None),
    ("EncodeSequence", Extra::None),
    ("EncodeMap", Extra::None),
    ("EncodeMapEntries", Extra::None),
    ("EncodeVariant", Extra::None),
    ("EncodeSequenceVariant", Extra::None),
    ("EncodeMapVariant", Extra::None),
];

pub(super) const DECODER_TYPES: &[(&str, Extra)] = &[
    ("Error", Extra::Error),
    ("TryClone", Extra::None),
    ("Allocator", Extra::Allocator),
    ("DecodeBuffer", Extra::None),
    ("DecodeSome", Extra::None),
    ("DecodePack", Extra::None),
    ("DecodeSequence", Extra::None),
    ("DecodeMap", Extra::None),
    ("DecodeMapEntries", Extra::None),
    ("DecodeVariant", Extra::None),
];

pub(super) const VISITOR_TYPES: &[(&str, Extra)] = &[
    ("Error", Extra::Error),
    ("Allocator", Extra::Allocator),
    ("String", Extra::Visitor(Ty::Str)),
    ("Bytes", Extra::Visitor(Ty::Bytes)),
];

pub(super) const UNSIZED_VISITOR_TYPES: &[(&str, Extra)] =
    &[("Error", Extra::Error), ("Allocator", Extra::Allocator)];

/// Types for the traits a decoder is made up of, like `SequenceDecoder`.
pub(super) const DECODER_PART_TYPES: &[(&str, Extra)] =
    &[("Error", Extra::Error), ("Allocator", Extra::Allocator)];

/// Types for the traits an encoder is made up of, like `SequenceEncoder`.
pub(super) const ENCODER_PART_TYPES: &[(&str, Extra)] = &[("Error", Extra::Error)];

/// Where the context of an implementation is found.
#[derive(Debug, Clone, Copy)]
enum ContextFrom {
    /// The `Cx` associated type.
    AssociatedType,
    /// The first type argument of the trait.
    Argument,
}

/// A trait supported by `#[trait_defaults]`.
struct Trait {
    name: &'static str,
    types: &'static [(&'static str, Extra)],
    context: ContextFrom,
}

impl Trait {
    const fn new(name: &'static str, types: &'static [(&'static str, Extra)]) -> Self {
        Self {
            name,
            types,
            context: ContextFrom::AssociatedType,
        }
    }

    const fn visitor(name: &'static str, types: &'static [(&'static str, Extra)]) -> Self {
        Self {
            name,
            types,
            context: ContextFrom::Argument,
        }
    }

    /// The hidden associated type which makes the attribute mandatory.
    fn hint(&self) -> syn::Ident {
        let name = format!("__UseMusli{}AttributeMacro", self.name);
        syn::Ident::new(&name, Span::call_site())
    }
}

const TRAITS: &[Trait] = &[
    Trait::new("Decoder", DECODER_TYPES),
    Trait::new("Encoder", ENCODER_TYPES),
    Trait::visitor("Visitor", VISITOR_TYPES),
    Trait::visitor("UnsizedVisitor", UNSIZED_VISITOR_TYPES),
    Trait::new("AsDecoder", DECODER_PART_TYPES),
    Trait::new("SequenceDecoder", DECODER_PART_TYPES),
    Trait::new("MapDecoder", DECODER_PART_TYPES),
    Trait::new("EntryDecoder", DECODER_PART_TYPES),
    Trait::new("EntriesDecoder", DECODER_PART_TYPES),
    Trait::new("VariantDecoder", DECODER_PART_TYPES),
    Trait::new("SequenceEncoder", ENCODER_PART_TYPES),
    Trait::new("MapEncoder", ENCODER_PART_TYPES),
    Trait::new("EntryEncoder", ENCODER_PART_TYPES),
    Trait::new("EntriesEncoder", ENCODER_PART_TYPES),
    Trait::new("VariantEncoder", ENCODER_PART_TYPES),
];

pub(super) struct Attr {
    crate_path: Option<syn::Path>,
}

impl Parse for Attr {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut crate_path = None;

        while !input.is_empty() {
            let path = input.parse::<syn::Path>()?;

            if !path.is_ident("crate") {
                return Err(syn::Error::new_spanned(path, "Unexpected attribute"));
            }

            if let Some(existing) = &crate_path {
                return Err(syn::Error::new_spanned(
                    existing,
                    "Duplicate crate paths specified",
                ));
            }

            if input.parse::<Option<Token![=]>>()?.is_some() {
                crate_path = Some(input.parse()?);
            } else {
                crate_path = Some(path);
            }

            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }

        Ok(Self { crate_path })
    }
}

enum ItemKind {
    Type(syn::ImplItemType),
    Fn(syn::Signature, Group),
    Verbatim(TokenStream),
}

struct Item {
    attrs: Vec<syn::Attribute>,
    kind: ItemKind,
}

impl ToTokens for Item {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        for attr in &self.attrs {
            attr.to_tokens(tokens);
        }

        match &self.kind {
            ItemKind::Type(impl_item) => impl_item.to_tokens(tokens),
            ItemKind::Fn(sig, body) => {
                sig.to_tokens(tokens);
                body.to_tokens(tokens);
            }
            ItemKind::Verbatim(stream) => stream.to_tokens(tokens),
        }
    }
}

/// An associated item which is not implemented in every configuration.
struct MissingItem {
    extra: Extra,
    /// The predicates of the implementations which were found.
    predicates: Vec<TokenStream>,
}

impl MissingItem {
    /// Build the `cfg` attribute for when none of the implementations which
    /// were found are active.
    fn fallback_cfg(&self) -> Option<syn::Attribute> {
        match &self.predicates[..] {
            [] => None,
            [predicate] => Some(syn::parse_quote!(#[cfg(not(#predicate))])),
            predicates => Some(syn::parse_quote!(#[cfg(not(any(#(#predicates),*)))])),
        }
    }
}

/// The associated items which need a default implementation.
struct Missing {
    items: BTreeMap<syn::Ident, MissingItem>,
}

impl Missing {
    fn new(types: &[(&str, Extra)]) -> Self {
        let items = types.iter().map(|&(ident, extra)| {
            let item = MissingItem {
                extra,
                predicates: Vec::new(),
            };

            (syn::Ident::new(ident, Span::call_site()), item)
        });

        Self {
            items: items.collect(),
        }
    }

    /// Indicate that an implementation of `ident` with the given attributes
    /// was found.
    fn found(&mut self, ident: &syn::Ident, attrs: &[syn::Attribute]) {
        match cfg_predicate(attrs) {
            Some(predicate) => {
                if let Some(item) = self.items.get_mut(ident) {
                    item.predicates.push(predicate);
                }
            }
            None => {
                self.items.remove(ident);
            }
        }
    }
}

/// Get the predicate under which something with the given attributes is
/// active, or `None` if it always is.
fn cfg_predicate(attrs: &[syn::Attribute]) -> Option<TokenStream> {
    let mut predicates = attrs.iter().filter_map(|attr| match &attr.meta {
        syn::Meta::List(meta) if meta.path.is_ident("cfg") => {
            let mut tokens = meta.tokens.clone().into_iter().collect::<Vec<_>>();

            // The predicate might be followed by a comma.
            if matches!(tokens.last(), Some(TokenTree::Punct(p)) if p.as_char() == ',') {
                tokens.pop();
            }

            Some(tokens.into_iter().collect::<TokenStream>())
        }
        _ => None,
    });

    let first = predicates.next()?;
    let rest = predicates.collect::<Vec<_>>();

    if rest.is_empty() {
        return Some(first);
    }

    Some(quote!(all(#first, #(#rest),*)))
}

pub(super) struct Types {
    attrs: Vec<syn::Attribute>,
    impl_token: Token![impl],
    generics: syn::Generics,
    trait_: syn::Path,
    for_token: Token![for],
    self_ty: syn::Type,
    where_clause: Option<syn::WhereClause>,
    brace_token: syn::token::Brace,
    inner_attrs: Vec<syn::Attribute>,
    items: Vec<Item>,
}

#[inline]
pub(super) fn parse(input: ParseStream<'_>, attr: Attr, default_crate: &str) -> syn::Result<Types> {
    let crate_path = match attr.crate_path {
        Some(path) => path,
        None => ident_path(syn::Ident::new(default_crate, Span::call_site())),
    };

    let attrs = input.call(syn::Attribute::parse_outer)?;
    let impl_token = input.parse::<Token![impl]>()?;
    let generics = input.parse::<syn::Generics>()?;
    let trait_ = input.parse::<syn::Path>()?;
    let for_token = input.parse::<Token![for]>()?;
    let self_ty = input.parse::<syn::Type>()?;
    let where_clause = input.parse::<Option<syn::WhereClause>>()?;

    let found = trait_
        .segments
        .last()
        .and_then(|s| TRAITS.iter().find(|t| s.ident == t.name));

    let Some(found) = found else {
        return Err(syn::Error::new_spanned(
            trait_,
            "Could not determine the type being implemented",
        ));
    };

    let hint = found.hint();

    let context = match found.context {
        ContextFrom::AssociatedType => syn::parse_quote!(Self::Cx),
        ContextFrom::Argument => visitor_context(&trait_)?,
    };

    let mut missing = Missing::new(found.types);

    let mut items = Vec::new();

    let content;
    let brace_token = syn::braced!(content in input);
    let inner_attrs = content.call(syn::Attribute::parse_inner)?;

    while !content.is_empty() {
        let attrs = content.call(syn::Attribute::parse_outer)?;

        if content.peek(Token![type]) {
            let impl_type = content.parse::<syn::ImplItemType>()?;

            missing.found(&impl_type.ident, &attrs);
            items.push(Item {
                attrs,
                kind: ItemKind::Type(impl_type),
            });
            continue;
        }

        if content.peek(Token![fn]) {
            let sig = content.parse::<syn::Signature>()?;
            let body = content.parse::<Group>()?;
            missing.found(&sig.ident, &attrs);
            items.push(Item {
                attrs,
                kind: ItemKind::Fn(sig, body),
            });
            continue;
        }

        return Err(syn::Error::new_spanned(
            content.parse::<TokenStream>()?,
            format_args!(
                "#[{default_crate}::trait_defaults]: only associated types and functions are supported"
            ),
        ));
    }

    for (ident, item) in missing.items {
        let ty = match item.extra {
            Extra::Allocator => quote!(<#context as #crate_path::Context>::Allocator),
            Extra::Error => quote!(<#context as #crate_path::Context>::Error),
            Extra::None => quote!(#crate_path::__priv::Never<(Self::Cx, Self::Mode)>),
            Extra::Visitor(Ty::Str) => quote!(#crate_path::__priv::Never<(Self::Ok, str)>),
            Extra::Visitor(Ty::Bytes) => quote!(#crate_path::__priv::Never<(Self::Ok, [u8])>),
        };

        items.push(Item {
            attrs: item.fallback_cfg().into_iter().collect(),
            kind: ItemKind::Verbatim(quote!(type #ident = #ty;)),
        });
    }

    items.push(Item {
        attrs: Vec::new(),
        kind: ItemKind::Verbatim(quote!(type #hint = ();)),
    });

    Ok(Types {
        attrs,
        impl_token,
        generics,
        trait_,
        for_token,
        self_ty,
        where_clause,
        brace_token,
        inner_attrs,
        items,
    })
}

impl ToTokens for Types {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        for attr in &self.attrs {
            attr.to_tokens(tokens);
        }

        self.impl_token.to_tokens(tokens);
        self.generics.to_tokens(tokens);
        self.trait_.to_tokens(tokens);
        self.for_token.to_tokens(tokens);
        self.self_ty.to_tokens(tokens);
        self.where_clause.to_tokens(tokens);

        self.brace_token.surround(tokens, |tokens| {
            for attr in &self.inner_attrs {
                attr.to_tokens(tokens);
            }

            for item in &self.items {
                item.to_tokens(tokens);
            }
        });
    }
}

fn ident_path(ident: syn::Ident) -> syn::Path {
    let mut path = syn::Path {
        leading_colon: Some(<Token![::]>::default()),
        segments: Punctuated::default(),
    };

    path.segments.push(syn::PathSegment::from(ident));
    path
}

/// Get the context of a visitor, which is the first type argument of the trait.
fn visitor_context(trait_: &syn::Path) -> syn::Result<syn::Type> {
    if let Some(syn::PathArguments::AngleBracketed(args)) =
        trait_.segments.last().map(|s| &s.arguments)
    {
        for arg in &args.args {
            if let syn::GenericArgument::Type(ty) = arg {
                return Ok(ty.clone());
            }
        }
    }

    Err(syn::Error::new_spanned(
        trait_,
        "Expected the context as a type argument, like `Visitor<'de, C>`",
    ))
}
