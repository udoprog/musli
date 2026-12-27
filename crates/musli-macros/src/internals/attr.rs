use std::fmt;
use std::mem;

use proc_macro2::Span;
use quote::ToTokens;
use syn::Token;
use syn::ext::IdentExt;
use syn::meta::ParseNestedMeta;
use syn::parse::Parse;
use syn::parse::ParseBuffer;
use syn::parse::ParseStream;
use syn::spanned::Spanned;

use crate::expander::{Name, NameMethod};

use super::ATTR;
use super::build;
use super::mode::ModePath;
use super::{Ctxt, ImportedMethod, Mode, NameAll};

#[derive(Clone)]
pub(crate) enum ModeKind {
    Binary,
    Text,
    /// A custom mode, which is identified by its path as it is written.
    Custom(syn::Path),
}

impl PartialEq for ModeKind {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Binary, Self::Binary) | (Self::Text, Self::Text) => true,
            (Self::Custom(a), Self::Custom(b)) => {
                a.to_token_stream().to_string() == b.to_token_stream().to_string()
            }
            _ => false,
        }
    }
}

impl Eq for ModeKind {}

impl fmt::Debug for ModeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary => f.write_str("Binary"),
            Self::Text => f.write_str("Text"),
            Self::Custom(path) => f
                .debug_tuple("Custom")
                .field(&path.to_token_stream().to_string())
                .finish(),
        }
    }
}

impl ModeKind {
    pub(crate) fn default_name_all(&self) -> Option<NameAll> {
        match self {
            ModeKind::Binary => Some(NameAll::Index),
            ModeKind::Text => Some(NameAll::Name),
            ModeKind::Custom(..) => None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct ModeIdent {
    pub(crate) path: syn::Path,
    pub(crate) kind: ModeKind,
}

impl fmt::Debug for ModeIdent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModeIdent")
            .field("path", &self.path.to_token_stream().to_string())
            .field("kind", &self.kind)
            .finish()
    }
}

impl ModeIdent {
    /// Expand a mode specified by `#[musli(as = <path>)]`, unless it is the
    /// mode which is already in use.
    pub(crate) fn as_mode<'a>(&'a self, mode: &Mode<'a>) -> Option<ModePath<'a>> {
        if mode.kind == Some(&self.kind) {
            return None;
        }

        Some(self.mode_path(mode.prefix))
    }

    /// Get the path of the mode, given the path to the crate as `prefix`.
    pub(crate) fn mode_path<'a>(&'a self, prefix: &'a syn::Path) -> ModePath<'a> {
        match &self.kind {
            ModeKind::Custom(..) => ModePath::Ident(&self.path),
            _ => ModePath::Musli(prefix, &self.path),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Only {
    Encode,
    Decode,
}

impl Only {
    /// Both directions.
    pub(crate) const BOTH: [Self; 2] = [Self::Encode, Self::Decode];
}

#[derive(Default)]
struct OneOf<T> {
    encode: T,
    decode: T,
    any: T,
}

pub(crate) enum EnumTagging<'a> {
    /// Use the default tagging method, as provided by the encoder-specific
    /// method.
    Default,
    /// Only the tag is encoded.
    Empty,
    /// The type is internally tagged by the field given by the expression.
    Internal { tag: Box<Name<'a, syn::Expr>> },
    /// An enumerator is adjacently tagged.
    Adjacent {
        tag: Box<Name<'a, syn::Expr>>,
        content: Box<Name<'a, syn::Expr>>,
    },
}

/// If the type is tagged or not.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Packing {
    #[default]
    Tagged,
    Packed,
    Transparent,
    Untagged,
}

impl Packing {
    #[inline]
    fn try_parse(path: &syn::Path) -> Option<Self> {
        if path.is_ident("packed") {
            return Some(Packing::Packed);
        }

        if path.is_ident("transparent") {
            return Some(Packing::Transparent);
        }

        if path.is_ident("untagged") {
            return Some(Packing::Untagged);
        }

        None
    }
}

impl fmt::Display for Packing {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Packing::Tagged => write!(f, "tagged"),
            Packing::Packed => write!(f, "packed"),
            Packing::Transparent => write!(f, "transparent"),
            Packing::Untagged => write!(f, "untagged"),
        }
    }
}

macro_rules! first {
    (, $b:expr) => {
        $b
    };
    ($a:expr, $_:expr) => {
        $a
    };
}

macro_rules! layer {
    ($attr:ident, $new:ident, $layer:ident {
        $(
            $(#[doc = $single_doc:literal])*
            $(#[example = $single_example:literal])?
            $single:ident: $single_ty:ty
        ),*
        $(
            , @multiple
            $($(#[$($multiple_meta:meta)*])*
            $multiple:ident: $multiple_ty:ty,)* $(,)?
        )?
        $(,)?
    }) => {
        #[derive(Default)]
        pub(crate) struct $attr {
            root: $layer,
            /// Layers specific to a mode, in the order they were specified.
            modes: Vec<(ModeKind, $layer)>,
        }

        impl $attr {
            fn layer(&self, kind: &ModeKind) -> Option<&$layer> {
                self.modes.iter().find(|(k, _)| k == kind).map(|(_, layer)| layer)
            }

            /// Merge the attributes in `new` into the layer of the given mode.
            fn merge(&mut self, cx: &Ctxt, mode: Option<ModeIdent>, new: $new, only: Option<Only>) {
                let Some(mode) = mode else {
                    self.root.merge_with(cx, new, only);
                    return;
                };

                if let Some((_, layer)) = self.modes.iter_mut().find(|(k, _)| *k == mode.kind) {
                    layer.merge_with(cx, new, only);
                } else {
                    let mut layer = $layer::default();
                    layer.merge_with(cx, new, only);
                    self.modes.push((mode.kind.clone(), layer));
                }

                cx.register_mode(mode);
            }

            fn by_mode<A, O>(&self, mode: &Mode<'_>, access: A) -> Option<&O>
            where
                A: Copy + Fn(&$layer) -> Option<&O>,
                O: ?Sized,
            {
                if let Some(value) = mode.kind.and_then(|m| self.layer(m)).and_then(access) {
                    Some(value)
                } else {
                    access(&self.root)
                }
            }

            $(
                #[allow(unused)]
                pub(crate) fn $single(&self, mode: &Mode<'_>) -> Option<&(Span, $single_ty)> {
                    self.by_mode(mode, |m| {
                        match mode.only {
                            Only::Encode if m.$single.encode.is_some() => m.$single.encode.as_ref(),
                            Only::Decode if m.$single.decode.is_some() => m.$single.decode.as_ref(),
                            _ => m.$single.any.as_ref(),
                        }
                    })
                }
            )*

            $($(
                #[allow(unused)]
                pub(crate) fn $multiple(&self, mode: &Mode<'_>) -> &[(Span, $multiple_ty)] {
                    self.by_mode(mode, |m| {
                        match mode.only {
                            Only::Encode if !m.$multiple.encode.is_empty() => Some(&m.$multiple.encode[..]),
                            Only::Decode if !m.$multiple.decode.is_empty() => Some(&m.$multiple.decode[..]),
                            _ if !m.$multiple.any.is_empty() => Some(&m.$multiple.any[..]),
                            _ => None,
                        }
                    }).unwrap_or_default()
                }
            )*)*
        }

        impl $attr {
            /// Call `f` with the name and span of every attribute set, in any
            /// mode.
            #[allow(unused)]
            pub(crate) fn each_attribute(&self, mut f: impl FnMut(&'static str, Span, bool)) {
                let layers = core::iter::once((&self.root, false))
                    .chain(self.modes.iter().map(|(_, layer)| (layer, true)));

                for (layer, in_mode) in layers {
                    $(
                        for (only, value) in [
                            (false, &layer.$single.any),
                            (true, &layer.$single.encode),
                            (true, &layer.$single.decode),
                        ] {
                            if let Some((span, _)) = value {
                                f(first!($($single_example)?, stringify!($single)), *span, in_mode || only);
                            }
                        }
                    )*

                    $($(
                        for (only, values) in [
                            (false, &layer.$multiple.any),
                            (true, &layer.$multiple.encode),
                            (true, &layer.$multiple.decode),
                        ] {
                            for (span, _) in values {
                                f(stringify!($multiple), *span, in_mode || only);
                            }
                        }
                    )*)*
                }
            }
        }

        #[derive(Default)]
        struct $new {
            $(
                $(#[doc = $single_doc])*
                $single: Vec<(Span, $single_ty)>,
            )*
            $($($(#[$($multiple_meta)*])*
            $multiple: Vec<(Span, $multiple_ty)>,)*)*
        }

        #[derive(Default)]
        struct $layer {
            $(
                $(#[doc = $single_doc])*
                $single: OneOf<Option<(Span, $single_ty)>>,
            )*
            $($($(#[$($multiple_meta)*])* $multiple: OneOf<Vec<(Span, $multiple_ty)>>,)*)*
        }

        impl $layer {
            /// Merge attributes.
            fn merge_with(&mut self, cx: &Ctxt, new: $new, only: Option<Only>) {
                $(
                    for $single in new.$single {
                        let out = match only {
                            None => &mut self.$single.any,
                            Some(Only::Decode) => &mut self.$single.decode,
                            Some(Only::Encode) => &mut self.$single.encode,
                        };

                        if out.is_some() {
                            cx.error_span(
                                $single.0,
                                format_args!(
                                    "#[{}] multiple {} attributes specified",
                                    ATTR,
                                    first!($($single_example)?, stringify!($single))
                                ),
                            );
                        } else {
                            *out = Some($single);
                        }
                    }
                )*

                $($(
                    let list = match only {
                        None => {
                            &mut self.$multiple.any
                        }
                        Some(Only::Encode) => {
                            &mut self.$multiple.encode
                        }
                        Some(Only::Decode) => {
                            &mut self.$multiple.decode
                        }
                    };

                    list.extend(new.$multiple);
                )*)*
            }
        }
    }
}

layer! {
    TypeAttr, TypeLayerNew, TypeLayer {
        /// `#[musli(crate = <path>)]`.
        krate: syn::Path,
        /// `#[musli(name_all = "..")]`.
        name_all: NameAll,
        /// `#[musli(name(type = <type>))]`.
        #[example = "name(type = <type>)"]
        name_type: syn::Type,
        /// `#[musli(name(method = "sized" | "unsized" | "unsized_bytes"))]`.
        #[example = "name(method = \"sized\" | \"unsized\" | \"unsized_bytes\")"]
        name_method: NameMethod,
        /// `#[musli(name(format_with = ..))]`.
        #[example = "name(format_with = ..)"]
        name_format_with: syn::Path,
        /// If `#[musli(tag = <expr>)]` is specified.
        #[example = "tag = <expr>"]
        tag_value: syn::Expr,
        /// If `#[musli(tag(type = <type>))]` is specified.
        #[example = "tag(type = <type>)"]
        tag_type: syn::Type,
        /// If `#[musli(tag(method = <type>))]` is specified.
        #[example = "tag(method = \"method\")"]
        tag_method: NameMethod,
        /// If `#[musli(tag(format_with = ..))]` is specified.
        #[example = "tag(format_with = .)"]
        tag_format_with: syn::Path,
        /// If `#[musli(content = <expr>)]` is specified.
        #[example = "content = <expr>"]
        content_value: syn::Expr,
        /// If `#[musli(content(type = <expr>))]` is specified.
        #[example = "content(type = <expr>)"]
        content_type: syn::Type,
        /// If `#[musli(content(method = "sized" | "unsized" | "unsized_bytes"))]` is specified.
        #[example = "content(method = \"sized\" | \"unsized\" | \"unsized_bytes\")"]
        content_method: NameMethod,
        /// If `#[musli(content(format_with = ..))]` is specified.
        #[example = "content(format_with = ..)"]
        content_format_with: syn::Path,
        /// `#[musli(packed)]` or `#[musli(transparent)]`.
        packing: Packing,
        /// `#[musli(allocator = <type>)]`.
        #[example = "allocator = <type>"]
        allocator: syn::Type,
        /// `#[musli(global)]`.
        #[example = "global"]
        global: (),
        /// `#[musli(display)]`.
        #[example = "display"]
        display: (),
        /// `#[musli(as = <path>)]`, the default of every field.
        #[example = "as = <path>"]
        as_mode: ModeIdent,
        @multiple
        /// Bounds in a where predicate.
        bounds: MusliBound,
        /// Bounds to require for a `Decode` implementation.
        decode_bounds: MusliBound,
        /// Lifetimes specified.
        decode_bounds_lifetimes: syn::Lifetime,
        /// Types specified.
        decode_bounds_types: syn::Ident,
    }
}

impl TypeAttr {
    pub(crate) fn is_name_type_ambiguous(&self, mode: &Mode<'_>) -> bool {
        self.name_type(mode).is_none()
            && self.name_all(mode).is_none()
            && self.name_method(mode).is_none()
    }

    /// Report uses of `#[musli(as = <path>)]` which have no effect.
    pub(crate) fn validate_as_mode(&self, cx: &Ctxt, has_fields: bool) {
        fn specified(layer: &TypeLayer) -> impl Iterator<Item = &(Span, ModeIdent)> {
            let OneOf {
                encode,
                decode,
                any,
            } = &layer.as_mode;

            [any, encode, decode].into_iter().flatten()
        }

        if !has_fields {
            let layers = core::iter::once(&self.root).chain(self.modes.iter().map(|(_, l)| l));

            for (span, _) in layers.flat_map(specified) {
                cx.error_span(
                    *span,
                    format_args!(
                        "#[{ATTR}(as = <path>)] has no effect on a type without fields, since it only changes the mode of fields"
                    ),
                );
            }

            return;
        }

        // The mode of the type can be specified to undo another attribute,
        // which is either in the root or in the same layer.
        if specified(&self.root).next().is_some() {
            return;
        }

        for (kind, layer) in &self.modes {
            if specified(layer).any(|(_, ident)| ident.kind != *kind) {
                continue;
            }

            for (span, _) in specified(layer) {
                cx.error_span(
                    *span,
                    format_args!(
                        "#[{ATTR}(as = <path>)] has no effect, since fields already use the mode of the type"
                    ),
                );
            }
        }
    }

    /// Indicates the state of enum tagging.
    pub(crate) fn enum_tagging(&self, mode: &Mode<'_>) -> Option<EnumTagging<'_>> {
        let (_, tag_value) = self.tag_value(mode)?;

        let default_tag_type = build::determine_type(tag_value);
        let (_, ty, method, name_span) = build::split_name(
            mode.kind,
            self.tag_type(mode).or(default_tag_type.as_ref()),
            None,
            self.tag_method(mode),
        );

        let tag = Name {
            span: name_span,
            value: tag_value,
            ty,
            method,
            format_with: self.tag_format_with(mode),
        };

        let enum_tagging = match self.content_value(mode) {
            Some((_, content_value)) => {
                let default_content_type = build::determine_type(content_value);
                let (_, ty, method, name_span) = build::split_name(
                    mode.kind,
                    self.content_type(mode).or(default_content_type.as_ref()),
                    None,
                    self.content_method(mode),
                );

                EnumTagging::Adjacent {
                    tag: Box::new(tag),
                    content: Box::new(Name {
                        span: name_span,
                        value: content_value,
                        ty,
                        method,
                        format_with: self.content_format_with(mode),
                    }),
                }
            }
            _ => EnumTagging::Internal { tag: Box::new(tag) },
        };

        Some(enum_tagging)
    }

    /// Get the configured crate, or fallback to default.
    pub(crate) fn crate_or_default(&self, default: &str) -> syn::Path {
        if let Some((_, krate)) = self.root.krate.any.as_ref() {
            return krate.clone();
        }

        let mut path = syn::Path::from(syn::Ident::new(default, Span::call_site()));
        path.leading_colon = Some(<Token![::]>::default());
        path
    }
}

pub(crate) fn type_attrs(cx: &Ctxt, attrs: &[syn::Attribute]) -> TypeAttr {
    let mut attr = TypeAttr::default();

    for a in attrs {
        if !a.path().is_ident(ATTR) {
            continue;
        }

        let mut new = TypeLayerNew::default();
        let mut mode = None;
        let mut only = None;

        let result = a.parse_nested_meta(|meta| {
            if meta.path.is_ident("mode") {
                meta.input.parse::<Token![=]>()?;
                mode = Some(parse_mode(&meta, "mode")?);
                return Ok(());
            }

            if meta.path.is_ident("encode_only") {
                only = Some(Only::Encode);
                return Ok(());
            }

            if meta.path.is_ident("decode_only") {
                only = Some(Only::Decode);
                return Ok(());
            }

            if meta.path.is_ident("tag") {
                let ty = TypeConfig::parse("tag", meta, true, true)?;
                new.tag_value.extend(ty.value);
                new.tag_type.extend(ty.ty);
                new.tag_method.extend(ty.method);
                new.tag_format_with.extend(ty.format_with);
                return Ok(());
            }

            if meta.path.is_ident("content") {
                let ty = TypeConfig::parse("content", meta, true, true)?;
                new.content_value.extend(ty.value);
                new.content_type.extend(ty.ty);
                new.content_method.extend(ty.method);
                new.content_format_with.extend(ty.format_with);
                return Ok(());
            }

            if meta.path.is_ident("crate") {
                let path = if meta.input.parse::<Option<Token![=]>>()?.is_some() {
                    meta.input.parse()?
                } else {
                    syn::parse_quote!(crate)
                };

                new.krate.push((meta.path.span(), path));
                return Ok(());
            }

            if meta.path.is_ident("name") {
                let ty = TypeConfig::parse("name", meta, false, true)?;
                new.name_type.extend(ty.ty);
                new.name_method.extend(ty.method);
                new.name_format_with.extend(ty.format_with);
                return Ok(());
            }

            if meta.path.is_ident("as") {
                meta.input.parse::<Token![=]>()?;
                new.as_mode
                    .push((meta.path.span(), parse_mode(&meta, "as")?));
                return Ok(());
            }

            if meta.path.is_ident("allocator") {
                meta.input.parse::<Token![=]>()?;
                new.allocator.push((meta.path.span(), meta.input.parse()?));
                return Ok(());
            }

            if meta.path.is_ident("global") {
                new.global.push((meta.path.span(), ()));
                return Ok(());
            }

            if meta.path.is_ident("display") {
                new.display.push((meta.path.span(), ()));
                return Ok(());
            }

            if meta.path.is_ident("bound") {
                meta.input.parse::<Token![=]>()?;
                parse_bounds(&meta, &mut new.bounds)?;
                return Ok(());
            }

            if meta.path.is_ident("decode_bound") {
                if meta.input.parse::<Option<Token![<]>>()?.is_some() {
                    parse_bound_types(
                        &meta,
                        &mut new.decode_bounds_lifetimes,
                        &mut new.decode_bounds_types,
                    )?;
                }

                meta.input.parse::<Token![=]>()?;
                parse_bounds(&meta, &mut new.decode_bounds)?;
                return Ok(());
            }

            if let Some(packing) = Packing::try_parse(&meta.path) {
                new.packing.push((meta.path.span(), packing));
                return Ok(());
            }

            if meta.path.is_ident("name_all") {
                new.name_all
                    .push((meta.path.span(), parse_name_all(&meta)?));
                return Ok(());
            }

            if let Some(m) = parse_path_mode(&meta) {
                mode = Some(m);
                return Ok(());
            }

            Err(syn::Error::new_spanned(
                meta.path,
                format_args!("#[{ATTR}] Unsupported type attribute"),
            ))
        });

        if let Err(error) = result {
            cx.syn_error(error);
        }

        attr.merge(cx, mode, new, only);
    }

    attr
}

fn parse_name_all(meta: &syn::meta::ParseNestedMeta<'_>) -> Result<NameAll, syn::Error> {
    meta.input.parse::<Token![=]>()?;

    let string: syn::LitStr = meta.input.parse()?;
    let s = string.value();

    let Some(name_all) = NameAll::parse(s.as_str()) else {
        let mut options = Vec::new();

        for option in NameAll::ALL {
            options.push(format!(r#""{option}""#));
        }

        let options = options.join(", ");

        return Err(syn::Error::new_spanned(
            string,
            format_args!(
                "The #[{ATTR}(name_all = {s:?})] has a bad value, expected one of {options}"
            ),
        ));
    };

    Ok(name_all)
}

fn parse_bound_types(
    meta: &syn::meta::ParseNestedMeta,
    lifetimes: &mut Vec<(Span, syn::Lifetime)>,
    types: &mut Vec<(Span, syn::Ident)>,
) -> syn::Result<()> {
    let mut first = true;
    let mut last = false;

    while !meta.input.is_empty() && !meta.input.peek(Token![>]) {
        if !first {
            last |= meta.input.parse::<Option<Token![,]>>()?.is_none();
        }

        'out: {
            if let Some(lt) = meta.input.parse::<Option<syn::Lifetime>>()? {
                lifetimes.push((lt.span(), lt));
                break 'out;
            }

            let ident = meta.input.parse::<syn::Ident>()?;
            types.push((ident.span(), ident));
        }

        first = false;

        if last {
            break;
        }
    }

    meta.input.parse::<Token![>]>()?;
    Ok(())
}

pub(crate) enum MusliBound {
    Excluded(Box<syn::Path>),
    Predicate(Box<syn::WherePredicate>),
}

impl MusliBound {
    pub(crate) fn as_ident(&self) -> Option<&syn::Ident> {
        let path = match self {
            MusliBound::Excluded(path) => path,
            MusliBound::Predicate(predicate) => {
                let syn::WherePredicate::Type(predicate) = &**predicate else {
                    return None;
                };

                let syn::Type::Path(ty) = &predicate.bounded_ty else {
                    return None;
                };

                &ty.path
            }
        };

        path.get_ident()
    }

    #[inline]
    pub(crate) fn as_predicate(&self) -> Option<&syn::WherePredicate> {
        match self {
            MusliBound::Excluded(..) => None,
            MusliBound::Predicate(predicate) => Some(predicate),
        }
    }
}

impl Parse for MusliBound {
    #[inline]
    fn parse(outer: ParseStream) -> syn::Result<Self> {
        let input = outer.fork();

        'fallback: {
            if !input.peek(syn::Ident::peek_any) && !input.peek(Token![::]) {
                break 'fallback;
            }

            _ = input.parse::<syn::Path>()?;

            if input.peek(Token![:]) {
                break 'fallback;
            }

            return Ok(MusliBound::Excluded(outer.parse()?));
        };

        Ok(MusliBound::Predicate(outer.parse()?))
    }
}

fn parse_bounds(
    meta: &syn::meta::ParseNestedMeta,
    out: &mut Vec<(Span, MusliBound)>,
) -> syn::Result<()> {
    let content;
    syn::braced!(content in meta.input);

    let where_clauses = content.parse_terminated(MusliBound::parse, Token![,])?;

    for where_clause in where_clauses {
        out.push((meta.path.span(), where_clause));
    }

    Ok(())
}

layer! {
    VariantAttr, VariantLayerNew, VariantLayer {
        /// `#[musli(name = ..)]`.
        #[example = "name = .."]
        name_expr: syn::Expr,
        /// `#[musli(name(type = <type>))]`.
        #[example = "name(type = <type>)"]
        name_type: syn::Type,
        /// `#[musli(name(method = "sized" | "unsized" | "unsized_bytes"))]`.
        #[example = "name(method = \"sized\" | \"unsized\" | \"unsized_bytes\")"]
        name_method: NameMethod,
        /// `#[musli(name(format_with = <path>))]`.
        #[example = "name(format_with = <path>)"]
        name_format_with: syn::Path,
        /// Pattern used to match the given field when decoding.
        pattern: syn::Pat,
        /// `#[musli(name_all = "..")]`.
        name_all: NameAll,
        /// `#[musli(packed)]` or `#[musli(transparent)]`.
        packing: Packing,
        /// `#[musli(default)]`.
        default_variant: (),
    }
}

impl VariantAttr {
    pub(crate) fn is_name_type_ambiguous(&self, mode: &Mode<'_>) -> bool {
        self.name_type(mode).is_none()
            && self.name_all(mode).is_none()
            && self.name_method(mode).is_none()
    }
}

/// Parse variant attributes.
pub(crate) fn variant_attrs(cx: &Ctxt, attrs: &[syn::Attribute]) -> VariantAttr {
    let mut attr = VariantAttr::default();

    for a in attrs {
        if !a.path().is_ident(ATTR) {
            continue;
        }

        let mut new = VariantLayerNew::default();
        let mut mode = None;
        let mut only = None;

        let result = a.parse_nested_meta(|meta| {
            if meta.path.is_ident("mode") {
                meta.input.parse::<Token![=]>()?;
                mode = Some(parse_mode(&meta, "mode")?);
                return Ok(());
            }

            if meta.path.is_ident("encode_only") {
                only = Some(Only::Encode);
                return Ok(());
            }

            if meta.path.is_ident("decode_only") {
                only = Some(Only::Decode);
                return Ok(());
            }

            if meta.path.is_ident("rename") {
                return Err(syn::Error::new_spanned(
                    meta.path,
                    format_args!("#[{ATTR}(rename = ..)] has been changed to #[{ATTR}(name = ..)]"),
                ));
            }

            if meta.path.is_ident("pattern") {
                meta.input.parse::<Token![=]>()?;

                if meta.input.peek(syn::token::Paren) {
                    let content;
                    syn::parenthesized!(content in meta.input);
                    new.pattern
                        .push((meta.path.span(), content.call(syn::Pat::parse_multi)?));
                } else {
                    new.pattern
                        .push((meta.path.span(), meta.input.call(syn::Pat::parse_single)?));
                }

                return Ok(());
            }

            if meta.path.is_ident("default") {
                new.default_variant.push((meta.path.span(), ()));
                return Ok(());
            }

            if let Some(packing) = Packing::try_parse(&meta.path) {
                new.packing.push((meta.path.span(), packing));
                return Ok(());
            }

            if meta.path.is_ident("name_all") {
                new.name_all
                    .push((meta.path.span(), parse_name_all(&meta)?));
                return Ok(());
            }

            if meta.path.is_ident("name") {
                let ty = TypeConfig::parse("name", meta, true, true)?;
                new.name_expr.extend(ty.value);
                new.name_type.extend(ty.ty);
                new.name_method.extend(ty.method);
                new.name_format_with.extend(ty.format_with);
                return Ok(());
            }

            if let Some(m) = parse_path_mode(&meta) {
                mode = Some(m);
                return Ok(());
            }

            if meta.path.is_ident("as") {
                return Err(syn::Error::new_spanned(
                    meta.path,
                    format_args!("#[{ATTR}(as = <path>)] is not supported on variants, use it on the enum or on the fields of the variant"),
                ));
            }

            Err(syn::Error::new_spanned(
                meta.path,
                format_args!("#[{ATTR}] Unsupported variant attribute"),
            ))
        });

        if let Err(error) = result {
            cx.syn_error(error);
        }

        attr.merge(cx, mode, new, only);
    }

    attr
}

#[derive(Default, Clone, Copy)]
pub(crate) enum FieldEncoding {
    Packed,
    Bytes,
    Trace,
    #[default]
    Default,
}

impl fmt::Display for FieldEncoding {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldEncoding::Packed => write!(f, "packed"),
            FieldEncoding::Bytes => write!(f, "bytes"),
            FieldEncoding::Trace => write!(f, "trace"),
            FieldEncoding::Default => write!(f, "default"),
        }
    }
}

layer! {
    Field, FieldNew, FieldLayer {
        /// Mode to encode and decode the field in.
        #[example = "as = <path>"]
        as_mode: ModeIdent,
        /// Module to use when decoding.
        encode_path: syn::Path,
        /// Path to use when decoding.
        decode_path: syn::Path,
        /// Method to check if we want to skip encoding.
        skip_encoding_if: syn::Path,
        /// Use a default value for the field if it's not available, and skip
        /// encoding it if it is equal to that default.
        skip_default: (),
        /// Rename a field to the given literal.
        name: syn::Expr,
        /// Pattern used to match the given field when decoding.
        pattern: syn::Pat,
        /// Use a default value for the field if it's not available.
        is_default: Option<syn::Path>,
        /// Use a default value for the field if it's not available.
        skip: (),
        /// Flatten the fields of this field into the containing struct or variant.
        flatten: (),
        /// Field encoding to use.
        encoding: FieldEncoding,
    }
}

impl Field {
    /// Report field encodings which are never used, since a custom path is
    /// always used instead.
    fn validate_encoding(&self, cx: &Ctxt) {
        let layers = core::iter::once((&self.root, None))
            .chain(self.modes.iter().map(|(_, m)| (m, Some(&self.root))));

        for (layer, base) in layers {
            let encode =
                |l: &FieldLayer| l.encode_path.encode.is_some() || l.encode_path.any.is_some();
            let decode =
                |l: &FieldLayer| l.decode_path.decode.is_some() || l.decode_path.any.is_some();

            let encode = encode(layer) || base.is_some_and(encode);
            let decode = decode(layer) || base.is_some_and(decode);

            let unused = [
                (&layer.encoding.any, encode && decode),
                (&layer.encoding.encode, encode),
                (&layer.encoding.decode, decode),
            ];

            for (encoding, unused) in unused {
                let Some((span, encoding)) = encoding else {
                    continue;
                };

                if unused {
                    cx.error_span(
                        *span,
                        format_args!(
                            "#[{ATTR}({encoding})] cannot be combined with #[{ATTR}(with = <path>)], which is used instead of it"
                        ),
                    );
                }
            }
        }
    }

    /// Expand encode of the given field.
    pub(crate) fn encode_path_expanded<'a>(
        &'a self,
        mode: &Mode<'a>,
        span: Span,
    ) -> (Span, DefaultOrCustom<'a>) {
        if let Some(&(span, ref encode_path)) = self.encode_path(mode) {
            (span, DefaultOrCustom::Custom(encode_path.clone()))
        } else {
            let field_encoding = self.encoding(mode).map(|&(_, e)| e).unwrap_or_default();
            let encode_path = mode.encode_t_encode(field_encoding);
            (span, DefaultOrCustom::Default(encode_path))
        }
    }

    /// Expand encode of the given field.
    pub(crate) fn size_hint_path_expanded<'a>(
        &'a self,
        mode: &Mode<'a>,
        span: Span,
    ) -> Option<(Span, DefaultOrCustom<'a>)> {
        if self.encode_path(mode).is_some() {
            return None;
        }

        let field_encoding = self.encoding(mode).map(|&(_, e)| e).unwrap_or_default();
        let encode_path = mode.encode_t_size_hint(field_encoding)?;
        Some((span, DefaultOrCustom::Default(encode_path)))
    }

    /// Expand decode of the given field.
    pub(crate) fn decode_path_expanded<'a>(
        &'a self,
        mode: &Mode<'a>,
        span: Span,
        allocator: &syn::Type,
    ) -> (Span, DefaultOrCustom<'a>) {
        if let Some(&(span, ref decode_path)) = self.decode_path(mode) {
            (span, DefaultOrCustom::Custom(decode_path.clone()))
        } else {
            let field_encoding = self.encoding(mode).map(|&(_, e)| e).unwrap_or_default();
            let decode_path = mode.decode_t_decode(field_encoding, allocator);
            (span, DefaultOrCustom::Default(decode_path))
        }
    }
}

/// Parse field attributes.
pub(crate) fn field_attrs(cx: &Ctxt, attrs: &[syn::Attribute]) -> Field {
    let mut attr = Field::default();

    for a in attrs {
        if !a.path().is_ident(ATTR) {
            continue;
        }

        let mut new = FieldNew::default();
        let mut mode = None;
        let mut only = None;

        let result = a.parse_nested_meta(|meta| {
            if meta.path.is_ident("mode") {
                meta.input.parse::<Token![=]>()?;
                mode = Some(parse_mode(&meta, "mode")?);
                return Ok(());
            }

            if meta.path.is_ident("encode_only") {
                only = Some(Only::Encode);
                return Ok(());
            }

            if meta.path.is_ident("decode_only") {
                only = Some(Only::Decode);
                return Ok(());
            }

            if meta.path.is_ident("as") {
                meta.input.parse::<Token![=]>()?;
                new.as_mode.push((meta.path.span(), parse_mode(&meta, "as")?));
                return Ok(());
            }

            if meta.path.is_ident("with") {
                meta.input.parse::<Token![=]>()?;
                reject_string_lit(meta.input, "with")?;
                let mut path = meta.input.parse::<syn::Path>()?;

                let (span, arguments) = match path.segments.last_mut() {
                    Some(s) => (
                        s.span(),
                        mem::replace(&mut s.arguments, syn::PathArguments::None),
                    ),
                    None => (path.span(), syn::PathArguments::None),
                };

                let mut encode_path = path.clone();

                encode_path.segments.push({
                    let mut segment = syn::PathSegment::from(syn::Ident::new("encode", span));
                    segment.arguments = arguments.clone();
                    segment
                });

                let mut decode_path = path.clone();

                decode_path.segments.push({
                    let mut segment = syn::PathSegment::from(syn::Ident::new("decode", span));
                    segment.arguments = arguments;
                    segment
                });

                new.encode_path.push((path.span(), encode_path));
                new.decode_path.push((path.span(), decode_path));
                return Ok(());
            }

            if meta.path.is_ident("decode_with") {
                meta.input.parse::<Token![=]>()?;
                reject_string_lit(meta.input, "decode_with")?;
                let path = meta.input.parse::<syn::Path>()?;
                new.decode_path.push((meta.path.span(), path));
                return Ok(());
            }

            if meta.path.is_ident("encode_with") {
                meta.input.parse::<Token![=]>()?;
                reject_string_lit(meta.input, "encode_with")?;
                let path = meta.input.parse::<syn::Path>()?;
                new.encode_path.push((meta.path.span(), path));
                return Ok(());
            }

            if meta.path.is_ident("skip_encoding_if") {
                meta.input.parse::<Token![=]>()?;
                reject_string_lit(meta.input, "skip_encoding_if")?;
                new.skip_encoding_if
                    .push((meta.path.span(), meta.input.parse()?));
                return Ok(());
            }

            if meta.path.is_ident("skip_default") {
                if meta.input.peek(Token![=]) {
                    return Err(syn::Error::new_spanned(
                        meta.path,
                        format_args!("#[{ATTR}(skip_default)] takes no value, use #[{ATTR}(skip_default, default = <path>)] to specify the default"),
                    ));
                }

                new.skip_default.push((meta.path.span(), ()));
                return Ok(());
            }

            if meta.path.is_ident("name") {
                meta.input.parse::<Token![=]>()?;
                new.name.push((meta.path.span(), meta.input.parse()?));
                return Ok(());
            }

            if meta.path.is_ident("pattern") {
                meta.input.parse::<Token![=]>()?;

                if meta.input.peek(syn::token::Paren) {
                    let content;
                    syn::parenthesized!(content in meta.input);
                    new.pattern
                        .push((meta.path.span(), content.call(syn::Pat::parse_multi)?));
                } else {
                    new.pattern
                        .push((meta.path.span(), meta.input.call(syn::Pat::parse_single)?));
                }

                return Ok(());
            }

            if meta.path.is_ident("default") {
                if meta.input.parse::<Option<Token![=]>>()?.is_some() {
                    new.is_default
                        .push((meta.path.span(), Some(meta.input.parse()?)));
                } else {
                    new.is_default.push((meta.path.span(), None));
                }

                return Ok(());
            }

            if meta.path.is_ident("skip") {
                new.skip.push((meta.path.span(), ()));
                return Ok(());
            }

            if meta.path.is_ident("flatten") {
                if meta.input.peek(Token![=]) {
                    return Err(syn::Error::new_spanned(
                        meta.path,
                        format_args!("#[{ATTR}(flatten)] takes no value"),
                    ));
                }

                new.flatten.push((meta.path.span(), ()));
                return Ok(());
            }

            if meta.path.is_ident("trace") {
                new.encoding.push((meta.path.span(), FieldEncoding::Trace));
                return Ok(());
            }

            if meta.path.is_ident("bytes") {
                new.encoding.push((meta.path.span(), FieldEncoding::Bytes));
                return Ok(());
            }

            if meta.path.is_ident("packed") {
                new.encoding.push((meta.path.span(), FieldEncoding::Packed));
                return Ok(());
            }

            if let Some(m) = parse_path_mode(&meta) {
                mode = Some(m);
                return Ok(());
            }

            if meta.path.is_ident("rename") {
                return Err(syn::Error::new_spanned(
                    meta.path,
                    format_args!("#[{ATTR}(rename = ..)] has been changed to #[{ATTR}(name = ..)]"),
                ));
            }

            if meta.path.is_ident("skip_serializing_if") {
                return Err(syn::Error::new_spanned(
                    meta.path,
                    format_args!("#[{ATTR}(skip_serializing_if = \"..\")] does not exist, you might be looking for #[{ATTR}(skip_encoding_if = <path>)]"),
                ));
            }

            if meta.path.is_ident("deserialize_with") {
                return Err(syn::Error::new_spanned(
                    meta.path,
                    format_args!("#[{ATTR}(deserialize_with = \"..\")] does not exist, you might be looking for #[{ATTR}(decode_with = <path>)]"),
                ));
            }

            if meta.path.is_ident("serialize_with") {
                return Err(syn::Error::new_spanned(
                    meta.path,
                    format_args!("#[{ATTR}(serialize_with = \"..\")] does not exist, you might be looking for #[{ATTR}(encode_with = <path>)]"),
                ));
            }

            Err(syn::Error::new_spanned(
                meta.path,
                format_args!("#[{ATTR}] Unsupported field attribute"),
            ))
        });

        if let Err(error) = result {
            cx.syn_error(error);
        }

        attr.merge(cx, mode, new, only);
    }

    attr.validate_encoding(cx);
    attr
}

fn reject_string_lit(input: &ParseBuffer<'_>, name: &str) -> syn::Result<()> {
    if let Some(lit) = input.parse::<Option<syn::LitStr>>()? {
        return Err(syn::Error::new_spanned(
            lit,
            format_args!("#[{ATTR}({name} = ..)] expected a path, found a string literal",),
        ));
    }

    Ok(())
}

fn parse_mode(meta: &ParseNestedMeta<'_>, name: &str) -> syn::Result<ModeIdent> {
    reject_string_lit(meta.input, name)?;
    let path: syn::Path = meta.input.parse()?;

    if let Some(mode) = default_mode(&path) {
        return Ok(mode);
    }

    Ok(ModeIdent {
        kind: ModeKind::Custom(path.clone()),
        path,
    })
}

/// Match one of the default modes, which are specified either by name or by a
/// path which ends with `mode::Binary` or `mode::Text`.
fn default_mode(path: &syn::Path) -> Option<ModeIdent> {
    let mut it = path.segments.iter().rev();
    let last = it.next()?;

    match it.next() {
        Some(parent) if parent.ident != "mode" => return None,
        None if path.leading_colon.is_some() => return None,
        _ => {}
    }

    if !last.arguments.is_none() {
        return None;
    }

    let kind = if last.ident == "Binary" {
        ModeKind::Binary
    } else if last.ident == "Text" {
        ModeKind::Text
    } else {
        return None;
    };

    Some(ModeIdent {
        path: syn::Path::from(last.ident.clone()),
        kind,
    })
}

fn parse_path_mode(meta: &ParseNestedMeta<'_>) -> Option<ModeIdent> {
    meta.path.get_ident()?;
    default_mode(&meta.path)
}

#[derive(Clone, Default)]
struct TypeConfig {
    /// Either the inherent expression parameter, or the associated `expr = ..` value.
    value: Option<(Span, syn::Expr)>,
    /// The `type = ..` parameter.
    ty: Option<(Span, syn::Type)>,
    /// The `method = ".."` parameter`.
    method: Option<(Span, NameMethod)>,
    /// The `format_with = ..` parameter`.
    format_with: Option<(Span, syn::Path)>,
}

impl TypeConfig {
    fn parse(
        name: &str,
        meta: ParseNestedMeta<'_>,
        as_expr: bool,
        format_with: bool,
    ) -> syn::Result<Self> {
        let mut this = Self::default();

        if as_expr && meta.input.parse::<Option<Token![=]>>()?.is_some() {
            if let Some((s, _)) = this.value.replace((meta.path.span(), meta.input.parse()?)) {
                return Err(syn::Error::new(
                    s,
                    format_args!("#[{ATTR}({name} = ..)]: Duplicate value for attribute"),
                ));
            }

            return Ok(this);
        }

        let content;
        _ = syn::parenthesized!(content in meta.input);

        while !content.is_empty() {
            'ok: {
                if let Some(ty) = content.parse::<Option<Token![type]>>()? {
                    content.parse::<Token![=]>()?;

                    if let Some((s, _)) = this.ty.replace((ty.span(), content.parse()?)) {
                        return Err(syn::Error::new(
                            s,
                            format_args!("#[{ATTR}({name}(type = ..))]: Duplicate attribute"),
                        ));
                    }

                    break 'ok;
                }

                let id = content.parse::<syn::Ident>()?;

                if as_expr && id == "value" {
                    content.parse::<Token![=]>()?;

                    if let Some((s, _)) = this.value.replace((id.span(), content.parse()?)) {
                        return Err(syn::Error::new(
                            s,
                            format_args!(
                                "#[{ATTR}({name}(value = ..))]: Duplicate value for attribute"
                            ),
                        ));
                    }

                    break 'ok;
                }

                if id == "method" {
                    content.parse::<Token![=]>()?;

                    if let Some((s, _)) = this.method.replace((id.span(), content.parse()?)) {
                        return Err(syn::Error::new(
                            s,
                            format_args!("#[{ATTR}({name}(method = ..))]: Duplicate attribute"),
                        ));
                    }

                    break 'ok;
                }

                if format_with && id == "format_with" {
                    content.parse::<Token![=]>()?;

                    if let Some((s, _)) = this.format_with.replace((id.span(), content.parse()?)) {
                        return Err(syn::Error::new(
                            s,
                            format_args!(
                                "#[{ATTR}({name}(format_with = ..))]: Duplicate attribute"
                            ),
                        ));
                    }

                    break 'ok;
                }

                return Err(syn::Error::new_spanned(
                    &id,
                    format_args!("#[{ATTR}({name}({id} = ..))]: Unsupported attribute"),
                ));
            };

            if content.parse::<Option<Token![,]>>()?.is_none() {
                break;
            }
        }

        Ok(this)
    }
}

/// A default or custom path to use.
pub(crate) enum DefaultOrCustom<'a> {
    /// A default method call from [`Tokens`][super::Tokens].
    Default(ImportedMethod<'a>),
    /// A custom specified path.
    Custom(syn::Path),
}

impl ToTokens for DefaultOrCustom<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        match self {
            DefaultOrCustom::Default(method) => method.to_tokens(tokens),
            DefaultOrCustom::Custom(path) => path.to_tokens(tokens),
        }
    }
}
