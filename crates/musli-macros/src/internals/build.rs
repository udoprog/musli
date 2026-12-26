use std::collections::{HashMap, HashSet};

use proc_macro2::{Span, TokenStream, TokenTree};
use quote::{ToTokens, quote, quote_spanned};
use syn::Token;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;

use crate::expander::{
    self, Data, EnumData, Expander, FieldData, Name, NameMethod, StructData, StructKind,
    UnsizedMethod, VariantData, is_byte_slice,
};

use super::attr::{
    DefaultOrCustom, EnumTagging, FieldEncoding, ModeIdent, ModeKind, MusliBound, Packing,
};
use super::mode::{ImportedMethod, ModePath};
use super::name::NameAll;
use super::{ATTR, Ctxt, Expansion, Mode, Only, Result, Tokens};

pub(crate) struct Parameters {
    pub(crate) lt: syn::Lifetime,
    pub(crate) lt_exists: bool,
    pub(crate) allocator_ident: syn::Ident,
    pub(crate) allocator_exists: bool,
    /// The type used for the allocator parameter of the `Decode`
    /// implementation. This is either `allocator_ident` or the concrete type
    /// specified through `#[musli(allocator = <type>)]` / `#[musli(global)]`.
    pub(crate) allocator: syn::Type,
    /// Whether the allocator is a concrete type rather than a generic
    /// parameter, in which case no allocator parameter is introduced.
    pub(crate) allocator_fixed: bool,
}

impl Parameters {
    /// Construct parameters over a generic allocator parameter.
    pub(crate) fn generic(
        lt: syn::Lifetime,
        lt_exists: bool,
        allocator_ident: syn::Ident,
        allocator_exists: bool,
    ) -> Self {
        let allocator = syn::parse_quote!(#allocator_ident);

        Self {
            lt,
            lt_exists,
            allocator_ident,
            allocator_exists,
            allocator,
            allocator_fixed: false,
        }
    }

    /// Get extra idents from known parameters.
    pub(crate) fn extra_idents(&self) -> Option<&syn::Ident> {
        self.allocator_exists.then_some(&self.allocator_ident)
    }
}

pub(crate) struct Build<'a> {
    pub(crate) mode: Mode<'a>,
    /// The default mode of fields, if it is not the mode being implemented.
    pub(crate) as_mode: Option<ModePath<'a>>,
    pub(crate) input: &'a syn::DeriveInput,
    pub(crate) cx: &'a Ctxt,
    pub(crate) bounds: &'a [(Span, MusliBound)],
    pub(crate) decode_bounds: &'a [(Span, MusliBound)],
    pub(crate) expansion: Expansion<'a>,
    pub(crate) data: BuildData<'a>,
    pub(crate) decode_t_decode: ImportedMethod<'a>,
    pub(crate) encode_t_encode: ImportedMethod<'a>,
    pub(crate) encode_bytes_t_encode: ImportedMethod<'a>,
    pub(crate) enum_tag: Option<Span>,
    pub(crate) enum_content: Option<Span>,
    pub(crate) tokens: &'a Tokens<'a>,
    pub(crate) p: Parameters,
}

impl<'a> Build<'a> {
    /// Get the modes which the type parameter `param` has to support.
    ///
    /// These are the modes of the fields which mention it, or the default mode
    /// of fields if there are none.
    pub(crate) fn param_modes(&self, param: &syn::Ident) -> Vec<ModePath<'a>> {
        let mut modes = Vec::new();
        let mut seen = HashSet::new();

        let bodies = match &self.data {
            BuildData::Struct(st) => vec![&**st],
            BuildData::Enum(en) => en.variants.iter().map(|v| &v.st).collect(),
        };

        for f in bodies.into_iter().flat_map(|st| st.unskipped_fields()) {
            if !mentions(f.ty.to_token_stream(), param) {
                continue;
            }

            let mode = f.as_mode.unwrap_or(self.mode.mode_path);

            if seen.insert(mode.to_token_stream().to_string()) {
                modes.push(mode);
            }
        }

        if modes.is_empty() {
            modes.push(self.as_mode.unwrap_or(self.mode.mode_path));
        }

        modes
    }

    /// Collect `(field_ty, mode)` pairs for flattened fields using default
    /// decoding whose type mentions at least one unbounded generic type
    /// parameter of the container.
    pub(crate) fn flattened_field_bounds(
        &self,
        existing_bounds: &HashSet<&syn::Ident>,
    ) -> Vec<(&'a syn::Type, ModePath<'a>)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();

        let bodies = match &self.data {
            BuildData::Struct(st) => vec![&**st],
            BuildData::Enum(en) => en.variants.iter().map(|v| &v.st).collect(),
        };

        let type_params: Vec<_> = self
            .input
            .generics
            .type_params()
            .map(|t| &t.ident)
            .filter(|ident| !existing_bounds.contains(ident))
            .collect();

        if type_params.is_empty() {
            return out;
        }

        for f in bodies.into_iter().flat_map(|st| st.unskipped_fields()) {
            if f.flatten.is_none() || f.decode_kind != FieldKind::Default {
                continue;
            }

            let tokens = f.ty.to_token_stream();

            if !type_params.iter().any(|p| mentions(tokens.clone(), p)) {
                continue;
            }

            let mode = f.as_mode.unwrap_or(self.mode.mode_path);
            let key = (tokens.to_string(), mode.to_token_stream().to_string());

            if seen.insert(key) {
                out.push((f.ty, mode));
            }
        }

        out
    }

    /// Validate attributes.
    pub(crate) fn validate(&self) {
        self.data.validate(
            self.mode.only,
            self.cx,
            &self.mode,
            self.enum_tag,
            self.enum_content,
        );
    }
}

/// Build model for enums and structs.
pub(crate) enum BuildData<'a> {
    Struct(Box<Body<'a>>),
    Enum(Box<Enum<'a>>),
}

impl BuildData<'_> {
    fn validate(
        &self,
        only: Only,
        cx: &Ctxt,
        mode: &Mode<'_>,
        enum_tag: Option<Span>,
        enum_content: Option<Span>,
    ) {
        match self {
            BuildData::Struct(body) => {
                if let Some(span) = enum_tag {
                    cx.mode_error(
                        mode,
                        span,
                        format_args!("the #[{ATTR}(tag)] attribute is only supported on enums"),
                    );
                }

                if let Some(span) = enum_content {
                    cx.mode_error(
                        mode,
                        span,
                        format_args!("the #[{ATTR}(content)] attribute is only supported on enums"),
                    );
                }

                body.validate(only, cx, mode, "struct", "structs");
            }
            BuildData::Enum(en) => {
                match en.packing {
                    (span, Packing::Transparent) => {
                        cx.mode_error(
                            mode,
                            span,
                            format_args!("an enum cannot be #[{ATTR}(transparent)]"),
                        );
                    }
                    (span, Packing::Packed) => {
                        cx.mode_error(
                            mode,
                            span,
                            format_args!("an enum cannot be #[{ATTR}(packed)]"),
                        );
                    }
                    (_, Packing::Untagged) => {
                        if let Some(span) = enum_tag {
                            cx.mode_error(
                                mode,
                                span,
                                format_args!(
                                    "a #[{ATTR}(untagged)] enum cannot use #[{ATTR}(tag)]"
                                ),
                            );
                        }

                        if let Some(span) = enum_content {
                            cx.mode_error(
                                mode,
                                span,
                                format_args!(
                                    "a #[{ATTR}(untagged)] enum cannot use #[{ATTR}(content)]"
                                ),
                            );
                        }
                    }
                    (_, Packing::Tagged) => {
                        if let (None, Some(span)) = (enum_tag, enum_content) {
                            cx.mode_error(
                                mode,
                                span,
                                format_args!(
                                    "the #[{ATTR}(content)] attribute requires #[{ATTR}(tag)] to be specified"
                                ),
                            );
                        }
                    }
                }

                en.validate_names(only, cx, mode);

                for v in &en.variants {
                    v.st.validate(only, cx, mode, "variant", "variants");

                    if let ((_, Packing::Packed), Some(span)) = (v.st.packing, enum_tag) {
                        cx.mode_error(
                            mode,
                            span,
                            format_args!(
                                "a #[{ATTR}(packed)] variant cannot be used in an enum using #[{ATTR}(tag)]"
                            ),
                        );
                    }
                }
            }
        }
    }
}

pub(crate) struct Body<'a> {
    pub(crate) name: Name<'a, syn::LitStr>,
    pub(crate) all_fields: Vec<Field<'a>>,
    pub(crate) packing: (Span, Packing),
    pub(crate) kind: StructKind,
    pub(crate) path: syn::Path,
}

impl<'a> Body<'a> {
    /// Iterate over unskipped fields.
    #[inline]
    pub(crate) fn unskipped_fields(&self) -> impl Iterator<Item = &Field<'a>> {
        self.all_fields.iter().filter(|f| f.skip.is_none())
    }

    /// Iterate over unskipped non-flattened fields.
    #[inline]
    pub(crate) fn regular_fields(&self) -> impl Iterator<Item = &Field<'a>> {
        self.unskipped_fields().filter(|f| f.flatten.is_none())
    }

    /// Iterate over unskipped flattened fields.
    #[inline]
    pub(crate) fn flattened_fields(&self) -> impl Iterator<Item = &Field<'a>> {
        self.unskipped_fields().filter(|f| f.flatten.is_some())
    }

    /// Test if this body has any unskipped flattened fields.
    #[inline]
    pub(crate) fn has_flattened_fields(&self) -> bool {
        self.flattened_fields().next().is_some()
    }

    /// Construct field tests.
    #[inline]
    pub(crate) fn field_tests<'b>(
        &'b self,
        tokens: &'b Tokens<'_>,
    ) -> impl Iterator<Item = impl ToTokens> + 'b {
        self.unskipped_fields().flat_map(|f| {
            let Field {
                skip_encoding_if,
                access,
                var,
                ..
            } = f;

            let (span, skip_encoding_if) = skip_encoding_if.as_ref()?;

            Some(match skip_encoding_if {
                SkipEncodingIf::Path(path) => quote! {
                    let #var = !#path(#access);
                },
                SkipEncodingIf::Default(None) => {
                    let is_default = respan(&tokens.is_default, *span);
                    quote_spanned! { *span => let #var = !#is_default(#access); }
                }
                SkipEncodingIf::Default(Some(path)) => {
                    let is_default_with = respan(&tokens.is_default_with, *span);
                    quote_spanned! { *span => let #var = !#is_default_with(#access, #path); }
                }
            })
        })
    }

    /// Access the single transparent field in the body.
    pub(crate) fn transparent_field(&self) -> Result<&Field<'a>, ()> {
        let mut it = self.unskipped_fields();
        let f = it.next().ok_or(())?;

        if it.next().is_some() {
            return Err(());
        }

        Ok(f)
    }

    /// Validate that no two fields have the same name.
    fn validate_names(&self, only: Only, cx: &Ctxt, mode: &Mode<'_>, singular: &'static str) {
        let (_, Packing::Tagged) = self.packing else {
            return;
        };

        let mut names = HashMap::new();

        for f in self.unskipped_fields() {
            // Flattened fields have no name of their own.
            if f.flatten.is_some() {
                continue;
            }

            // A pattern replaces the name when decoding.
            if matches!(only, Only::Decode) && f.pattern.is_some() {
                continue;
            }

            let Some(name) = LiteralName::new(&f.name) else {
                continue;
            };

            // Fields which are all conditionally encoded can share a name, since
            // only one of them might be encoded at a time.
            let shared = matches!(only, Only::Encode) && f.skip_encoding_if.is_some();
            let others = names.entry(name).or_insert(None);

            if matches!(*others, Some(others) if !(shared && others)) {
                cx.mode_error(
                    mode,
                    f.name_span.unwrap_or(f.span),
                    format_args!(
                        "the {singular} has more than one field with the name {}",
                        display_name(&f.name)
                    ),
                );
            }

            *others = Some(shared && others.unwrap_or(true));
        }
    }

    pub(crate) fn validate(
        &self,
        only: Only,
        cx: &Ctxt,
        mode: &Mode<'_>,
        singular: &'static str,
        plural: &'static str,
    ) {
        self.validate_names(only, cx, mode, singular);

        match self.packing {
            (_, Packing::Packed) => {
                let mut last_default = None;

                for f in self.unskipped_fields() {
                    if let Some((span, skip_encoding_if)) = &f.skip_encoding_if {
                        let name = match skip_encoding_if {
                            SkipEncodingIf::Path(..) => "skip_encoding_if",
                            SkipEncodingIf::Default(..) => "skip_default",
                        };

                        cx.mode_error(
                            mode,
                            *span,
                            format_args!(
                                "#[{ATTR}({name})] cannot be used in a #[{ATTR}(packed)] {singular}, since packed fields are identified by their position"
                            ),
                        );
                    }

                    if let Some((span, _)) = f.default_attr {
                        last_default = Some(span);
                    } else if let Some(span) = last_default {
                        cx.error_span(
                            span,
                            format_args!(
                                "Only #[{ATTR}(default)] fields can be used at the end of packed containers"
                            ),
                        );
                    }
                }

                if let Some(span) = self.name.span {
                    cx.mode_error(
                        mode,
                        span,
                        format_args!("a #[{ATTR}(packed)] {singular} cannot have named fields"),
                    );
                }
            }
            (_, Packing::Transparent) if self.transparent_field().is_err() => {
                'done: {
                    if self.all_fields.is_empty() {
                        cx.error_span(
                            self.packing.0,
                            format_args!(
                                "A #[{ATTR}(transparent)] {singular} must have a single field"
                            ),
                        );

                        break 'done;
                    }

                    if self.unskipped_fields().next().is_none() {
                        cx.error_span(
                            self.packing.0,
                            format_args!(
                                "A #[{ATTR}(transparent)] {singular} must have a single unskipped field"
                            ),
                        );

                        break 'done;
                    }

                    cx.error_span(
                        self.packing.0,
                        format_args!(
                            "A #[{ATTR}(transparent)] attribute can only be used on {plural} which have a single field",
                        ),
                    );
                };
            }
            (span, Packing::Untagged) => {
                cx.mode_error(
                    mode,
                    span,
                    format_args!("a {singular} cannot be #[{ATTR}(untagged)]"),
                );
            }
            _ => {}
        }

        if let (_, packing @ (Packing::Transparent | Packing::Packed)) = self.packing {
            for f in &self.all_fields {
                if let Some(span) = f.name_span {
                    cx.error_span(
                        span,
                        format_args!("A #[{ATTR}({packing})] {singular} cannot have named fields"),
                    );
                }

                if let Some(span) = f.pattern {
                    cx.error_span(
                        span.span(),
                        format_args!(
                            "A #[{ATTR}({packing})] {singular} cannot have field patterns"
                        ),
                    );
                }
            }
        }

        if matches!(self.packing, (_, Packing::Transparent)) {
            for f in &self.all_fields {
                if let Some((span, _)) = f.skip_encoding_if {
                    cx.error_span(
                        span,
                        format_args!(
                            "A #[{ATTR}(transparent)] {singular} cannot have an optional field"
                        ),
                    );
                }
            }
        }

        for f in &self.all_fields {
            let Some(span) = f.flatten else {
                continue;
            };

            if let (_, packing @ (Packing::Packed | Packing::Transparent)) = self.packing {
                cx.mode_error(
                    mode,
                    span,
                    format_args!(
                        "#[{ATTR}(flatten)] cannot be used in a #[{ATTR}({packing})] {singular}"
                    ),
                );
            }

            if f.skip.is_some() {
                cx.mode_error(
                    mode,
                    span,
                    format_args!("#[{ATTR}(flatten)] cannot be combined with #[{ATTR}(skip)]"),
                );
            }

            if f.name_span.is_some() {
                cx.mode_error(
                    mode,
                    span,
                    format_args!("#[{ATTR}(flatten)] cannot be combined with #[{ATTR}(name = ..)]"),
                );
            }

            if f.pattern.is_some() {
                cx.mode_error(
                    mode,
                    span,
                    format_args!(
                        "#[{ATTR}(flatten)] cannot be combined with #[{ATTR}(pattern = ..)]"
                    ),
                );
            }

            if f.skip_default.is_some() {
                cx.mode_error(
                    mode,
                    span,
                    format_args!(
                        "#[{ATTR}(flatten)] cannot be combined with #[{ATTR}(skip_default)]"
                    ),
                );
            } else if f.default_attr.is_some() {
                cx.mode_error(
                    mode,
                    span,
                    format_args!("#[{ATTR}(flatten)] cannot be combined with #[{ATTR}(default)]"),
                );
            }

            if let Some((_, encoding @ (FieldEncoding::Bytes | FieldEncoding::Packed))) =
                f.field_encoding
            {
                cx.mode_error(
                    mode,
                    span,
                    format_args!(
                        "#[{ATTR}(flatten)] cannot be combined with #[{ATTR}({encoding})]"
                    ),
                );
            }
        }
    }
}

pub(crate) struct Enum<'a> {
    pub(crate) name: Name<'a, syn::LitStr>,
    pub(crate) enum_tagging: EnumTagging<'a>,
    pub(crate) packing: (Span, Packing),
    pub(crate) variants: Vec<Variant<'a>>,
    pub(crate) fallback: Option<&'a syn::Ident>,
}

impl Enum<'_> {
    /// Validate that no two variants have the same name.
    ///
    /// This only applies to decoding, where the latter variant could never be
    /// decoded. Encoding several variants as the same name is not ambiguous.
    fn validate_names(&self, only: Only, cx: &Ctxt, mode: &Mode<'_>) {
        if !matches!(only, Only::Decode) {
            return;
        }

        // Untagged variants have no name, unless every variant is empty.
        if let (EnumTagging::Default, (_, Packing::Untagged)) = (&self.enum_tagging, self.packing) {
            return;
        }

        let mut names = HashSet::new();

        for v in &self.variants {
            // A pattern replaces the name when decoding.
            if v.pattern.is_some() {
                continue;
            }

            let Some(name) = LiteralName::new(&v.name) else {
                continue;
            };

            if !names.insert(name) {
                cx.mode_error(
                    mode,
                    v.name_span.unwrap_or(v.span),
                    format_args!(
                        "the enum has more than one variant with the name {}",
                        display_name(&v.name)
                    ),
                );
            }
        }
    }
}

/// The value of a name which is a literal, which can be compared to others.
#[derive(PartialEq, Eq, Hash)]
enum LiteralName {
    Str(String),
    Bytes(Vec<u8>),
    Byte(u8),
    Char(char),
    Int(String),
    Bool(bool),
}

impl LiteralName {
    fn new(expr: &syn::Expr) -> Option<Self> {
        let syn::Expr::Lit(syn::ExprLit { lit, .. }) = expr else {
            return None;
        };

        Some(match lit {
            syn::Lit::Str(lit) => Self::Str(lit.value()),
            syn::Lit::ByteStr(lit) => Self::Bytes(lit.value()),
            syn::Lit::Byte(lit) => Self::Byte(lit.value()),
            syn::Lit::Char(lit) => Self::Char(lit.value()),
            // This excludes the suffix, which does not affect the value.
            syn::Lit::Int(lit) => Self::Int(lit.base10_digits().to_owned()),
            syn::Lit::Bool(lit) => Self::Bool(lit.value),
            _ => return None,
        })
    }
}

/// Format a name without the suffix of integers, which is added to indexes.
fn display_name(expr: &syn::Expr) -> String {
    let string = expr.to_token_stream().to_string();

    if let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Int(lit),
        ..
    }) = expr
    {
        if let Some(string) = string.strip_suffix(lit.suffix()) {
            return string.to_owned();
        }
    }

    string
}

pub(crate) struct Variant<'a> {
    pub(crate) span: Span,
    pub(crate) index: usize,
    pub(crate) ident: &'a syn::Ident,
    pub(crate) name: syn::Expr,
    pub(crate) name_span: Option<Span>,
    pub(crate) pattern: Option<&'a syn::Pat>,
    pub(crate) st: Body<'a>,
    pub(crate) patterns: Punctuated<syn::FieldPat, Token![,]>,
}

pub(crate) struct Field<'a> {
    pub(crate) span: Span,
    pub(crate) index: usize,
    /// The mode to change to, if it is not the mode of the container.
    pub(crate) as_mode: Option<ModePath<'a>>,
    pub(crate) encode_path: (Span, DefaultOrCustom<'a>),
    pub(crate) decode_path: (Span, DefaultOrCustom<'a>),
    pub(crate) size_hint_path: Option<(Span, DefaultOrCustom<'a>)>,
    pub(crate) name: syn::Expr,
    pub(crate) name_span: Option<Span>,
    pub(crate) pattern: Option<&'a syn::Pat>,
    /// Skip field entirely and always initialize with the specified expresion,
    /// or default value through `default_attr`.
    pub(crate) skip: Option<Span>,
    /// Flatten the fields of this field into the containing struct or variant.
    pub(crate) flatten: Option<Span>,
    /// Whether `#[musli(skip_default)]` was specified on this field.
    pub(crate) skip_default: Option<Span>,
    /// Explicit field encoding attribute (`bytes`, `packed`, `trace`).
    pub(crate) field_encoding: Option<(Span, FieldEncoding)>,
    pub(crate) skip_encoding_if: Option<(Span, SkipEncodingIf<'a>)>,
    /// Fill with default value, if missing.
    pub(crate) default_attr: Option<(Span, Option<&'a syn::Path>)>,
    pub(crate) access: syn::Expr,
    pub(crate) member: syn::Member,
    /// How the field is encoded, regardless of what is being derived.
    pub(crate) encode_kind: FieldKind,
    /// How the field is decoded, regardless of what is being derived.
    pub(crate) decode_kind: FieldKind,
    /// Whether the field might be absent when it is decoded, regardless of what
    /// is being derived.
    pub(crate) decode_optional: bool,
    pub(crate) var: syn::Ident,
    pub(crate) ty: &'a syn::Type,
}

/// How a field is encoded or decoded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldKind {
    /// Through `Encode` or `Decode`.
    Default,
    /// Through a field encoding such as `#[musli(bytes)]`.
    Encoding,
    /// Through a custom path, or not at all.
    Custom,
}

/// The condition under which encoding of a field is skipped.
pub(crate) enum SkipEncodingIf<'a> {
    /// `#[musli(skip_encoding_if = <path>)]`.
    Path(&'a syn::Path),
    /// `#[musli(skip_default)]`, compared to the value constructed by the
    /// optional `#[musli(default = <path>)]` function or `Default::default`.
    Default(Option<&'a syn::Path>),
}

impl Field<'_> {
    /// Change the mode of `encoder` to the one used by the field.
    pub(crate) fn encoder(&self, tokens: &Tokens<'_>, encoder: &syn::Ident) -> TokenStream {
        let Tokens { encoder_t, .. } = tokens;

        match self.as_mode {
            Some(mode) => quote!(#encoder_t::with_mode::<#mode>(#encoder)),
            None => quote!(#encoder),
        }
    }

    /// Change the mode of `decoder` to the one used by the field.
    pub(crate) fn decoder(&self, tokens: &Tokens<'_>, decoder: &syn::Ident) -> TokenStream {
        let Tokens { decoder_t, .. } = tokens;

        match self.as_mode {
            Some(mode) => quote!(#decoder_t::with_mode::<#mode>(#decoder)),
            None => quote!(#decoder),
        }
    }

    /// If the field is skipped, set up the expression which initializes the
    /// field to its default value.
    pub(crate) fn init_default(&self, b: &Build<'_>) -> Option<TokenStream> {
        let span = *self.skip.as_ref()?;

        let Tokens {
            default_function, ..
        } = b.tokens;

        let ty = self.ty;

        Some(match &self.default_attr {
            Some((_, Some(path))) => quote_spanned!(span => #path()),
            _ => quote_spanned!(span => #default_function::<#ty>()),
        })
    }
}

/// Setup a build.
///
/// Handles mode decoding, and construction of parameters which might give rise to errors.
pub(crate) fn setup<'a>(
    e: &'a Expander,
    expansion: Expansion<'a>,
    mode: Mode<'a>,
    tokens: &'a Tokens<'a>,
    p: Parameters,
) -> Result<Build<'a>> {
    let data = match &e.data {
        Data::Struct(data) => {
            BuildData::Struct(Box::new(setup_struct(e, &mode, data, &p.allocator)))
        }
        Data::Enum(data) => BuildData::Enum(Box::new(setup_enum(e, &mode, data, &p.allocator))),
        Data::Union => {
            e.cx.error_span(e.input.ident.span(), "musli: not supported for unions");
            return Err(());
        }
    };

    let decode_t_decode = mode.decode_t_decode(FieldEncoding::Default, &p.allocator);
    let encode_t_encode = mode.encode_t_encode(FieldEncoding::Default);
    let encode_bytes_t_encode = mode.encode_t_encode(FieldEncoding::Bytes);

    let bounds = e.type_attr.bounds(&mode);
    let decode_bounds = e.type_attr.decode_bounds(&mode);
    let enum_tag = e.type_attr.tag_value(&mode).map(|(s, _)| *s);
    let enum_content = e.type_attr.content_value(&mode).map(|(s, _)| *s);

    let as_mode = container_as_mode(e, &mode);

    Ok(Build {
        mode,
        as_mode,
        input: e.input,
        cx: &e.cx,
        bounds,
        decode_bounds,
        expansion,
        data,
        decode_t_decode,
        encode_t_encode,
        encode_bytes_t_encode,
        enum_tag,
        enum_content,
        tokens,
        p,
    })
}

fn setup_struct<'a>(
    e: &'a Expander,
    mode: &Mode<'a>,
    data: &'a StructData<'a>,
    allocator: &syn::Type,
) -> Body<'a> {
    let mut all_fields = Vec::with_capacity(data.fields.len());

    let packing = e
        .type_attr
        .packing(mode)
        .map(|&(span, p)| (span, p))
        .unwrap_or_else(|| (Span::call_site(), Packing::default()));

    let (name_all, name_type, name_method, name_span) = match data.kind {
        StructKind::Indexed(..) if e.type_attr.is_name_type_ambiguous(mode) => {
            let name_all = NameAll::Index;
            (name_all, name_all.ty(), NameMethod::Sized, None)
        }
        _ => split_name(
            mode.kind,
            e.type_attr.name_type(mode),
            e.type_attr.name_all(mode),
            e.type_attr.name_method(mode),
        ),
    };

    let path = syn::Path::from(syn::Ident::new("Self", e.input.ident.span()));

    for f in &data.fields {
        all_fields.push(setup_field(e, mode, f, name_all, None, allocator));
    }

    Body {
        name: Name {
            span: name_span,
            value: &data.name,
            ty: name_type,
            method: name_method,
            format_with: e.type_attr.name_format_with(mode),
        },
        all_fields,
        packing,
        kind: data.kind,
        path,
    }
}

fn setup_enum<'a>(
    e: &'a Expander,
    mode: &Mode<'a>,
    data: &'a EnumData<'a>,
    allocator: &syn::Type,
) -> Enum<'a> {
    let mut variants = Vec::with_capacity(data.variants.len());
    let mut fallback = None;

    let enum_tagging = match e.type_attr.enum_tagging(mode) {
        Some(enum_tagging) => enum_tagging,
        None => {
            if data
                .variants
                .iter()
                .all(|v| matches!(v.kind, StructKind::Indexed(0) | StructKind::Empty))
            {
                EnumTagging::Empty
            } else {
                EnumTagging::Default
            }
        }
    };

    let packing = e
        .type_attr
        .packing(mode)
        .map(|&(span, p)| (span, p))
        .unwrap_or_else(|| (Span::call_site(), Packing::default()));

    let (_, name_type, name_method, name_span) = split_name(
        mode.kind,
        e.type_attr.name_type(mode),
        e.type_attr.name_all(mode),
        e.type_attr.name_method(mode),
    );

    for v in &data.variants {
        variants.push(setup_variant(e, mode, v, &mut fallback, allocator));
    }

    Enum {
        name: Name {
            span: name_span,
            value: &data.name,
            ty: name_type,
            method: name_method,
            format_with: e.type_attr.name_format_with(mode),
        },
        enum_tagging,
        packing,
        variants,
        fallback,
    }
}

fn setup_variant<'a>(
    e: &'a Expander<'_>,
    mode: &Mode<'a>,
    data: &'a VariantData<'a>,
    fallback: &mut Option<&'a syn::Ident>,
    allocator: &syn::Type,
) -> Variant<'a> {
    let mut all_fields = Vec::with_capacity(data.fields.len());

    let packing = data
        .attr
        .packing(mode)
        .map(|&(span, v)| (span, v))
        .unwrap_or_else(|| (Span::call_site(), Packing::default()));

    let (name_all, name_type, name_method, name_span) = match data.kind {
        StructKind::Indexed(..) if data.attr.is_name_type_ambiguous(mode) => {
            let name_all = NameAll::Index;
            (name_all, name_all.ty(), NameMethod::Sized, None)
        }
        _ => split_name(
            mode.kind,
            data.attr.name_type(mode),
            data.attr.name_all(mode),
            data.attr.name_method(mode),
        ),
    };

    let (type_name_all, _, _, _) = split_name(
        mode.kind,
        e.type_attr.name_type(mode),
        e.type_attr.name_all(mode),
        e.type_attr.name_method(mode),
    );

    let (name, variant_name_span) =
        expander::expand_name(data, mode, type_name_all, Some(data.ident));

    let pattern = data.attr.pattern(mode).map(|(_, p)| p);

    let mut path = syn::Path::from(syn::Ident::new("Self", data.span));
    path.segments.push(data.ident.clone().into());

    if let Some(&(span, _)) = data.attr.default_variant(mode) {
        if !data.fields.is_empty() {
            e.cx.mode_error(
                mode,
                span,
                format_args!("the #[{ATTR}(default)] variant must be empty"),
            );
        } else if fallback.is_some() {
            e.cx.mode_error(
                mode,
                span,
                format_args!("only one #[{ATTR}(default)] variant is supported"),
            );
        } else {
            *fallback = Some(data.ident);
        }
    }

    let mut patterns = Punctuated::default();

    for f in &data.fields {
        let field = setup_field(e, mode, f, name_all, Some(&mut patterns), allocator);

        all_fields.push(field);
    }

    let st = Body {
        name: Name {
            span: name_span,
            value: &data.name,
            ty: name_type,
            method: name_method,
            format_with: data.attr.name_format_with(mode),
        },
        all_fields,
        packing,
        kind: data.kind,
        path,
    };

    Variant {
        span: data.span,
        index: data.index,
        ident: data.ident,
        name,
        name_span: variant_name_span,
        pattern,
        patterns,
        st,
    }
}

/// The mode which the container specifies for its fields, if it is not its own.
fn container_as_mode<'a>(e: &'a Expander, mode: &Mode<'a>) -> Option<ModePath<'a>> {
    let (_, ident) = e.type_attr.as_mode(mode)?;
    ident.as_mode(mode)
}

/// Report a field which is encoded in one mode and decoded in another.
///
/// If the type of the field is only bitwise in one of them, arrays inside of it
/// have their length encoded in one direction but not in the other. This can't be
/// detected here, and might decode to the wrong value without an error.
fn validate_field_mode<'a>(e: &'a Expander, data: &'a FieldData<'a>, mode: &Mode<'a>) {
    let [encode, decode] = Only::BOTH.map(|only| Mode { only, ..*mode });

    // A field which is skipped does not use its mode.
    if data.attr.skip(&encode).is_some() || data.attr.skip(&decode).is_some() {
        return;
    }

    let [encode, decode] = [&encode, &decode].map(|mode| {
        data.attr
            .as_mode(mode)
            .or_else(|| e.type_attr.as_mode(mode))
    });

    let kind = |as_mode: Option<&'a (Span, ModeIdent)>| {
        as_mode.map(|(_, ident)| &ident.kind).or(mode.kind)
    };

    if kind(encode) == kind(decode) {
        return;
    }

    for (span, _) in [encode, decode].into_iter().flatten() {
        e.cx.error_span(
            *span,
            format_args!(
                "#[{ATTR}(as = <path>)] has to specify the same mode for encoding and decoding, use it without `encode_only` or `decode_only`"
            ),
        );
    }
}

fn setup_field<'a>(
    e: &'a Expander,
    mode: &Mode<'a>,
    data: &'a FieldData<'a>,
    name_all: NameAll,
    patterns: Option<&mut Punctuated<syn::FieldPat, Token![,]>>,
    allocator: &syn::Type,
) -> Field<'a> {
    validate_field_mode(e, data, mode);

    let as_mode = match data.attr.as_mode(mode) {
        Some((_, ident)) => ident.as_mode(mode),
        None => container_as_mode(e, mode),
    };

    let field_mode = match as_mode {
        Some(path) => mode.with_path(path),
        None => *mode,
    };

    let encode_path = data.attr.encode_path_expanded(&field_mode, data.span);
    let decode_path = data
        .attr
        .decode_path_expanded(&field_mode, data.span, allocator);
    let size_hint_path = data.attr.size_hint_path_expanded(&field_mode, data.span);

    let (name, name_span) = expander::expand_name(data, mode, name_all, data.ident);
    let pattern = data.attr.pattern(mode);

    let skip = data.attr.skip(mode).map(|&(s, ())| s);
    let flatten = data.attr.flatten(mode).map(|&(s, ())| s);
    let skip_default = data.attr.skip_default(mode).map(|&(s, ())| s);
    let field_encoding = data.attr.encoding(mode).copied();

    let mut default_attr = data
        .attr
        .is_default(mode)
        .map(|(s, path)| (*s, path.as_ref()));

    let mut skip_encoding_if = data
        .attr
        .skip_encoding_if(mode)
        .map(|(s, path)| (*s, SkipEncodingIf::Path(path)));

    if let Some(span) = skip_default {
        if let Some((_, SkipEncodingIf::Path(..))) = skip_encoding_if {
            e.cx.error_span(
                span,
                format_args!(
                    "#[{ATTR}(skip_default)] cannot be combined with #[{ATTR}(skip_encoding_if = <path>)], since it already skips encoding the field when it is equal to its default"
                ),
            );
        }

        if skip.is_some() {
            e.cx.error_span(
                span,
                format_args!(
                    "#[{ATTR}(skip_default)] cannot be combined with #[{ATTR}(skip)], since a skipped field is never encoded or decoded"
                ),
            );
        }

        let default_attr = *default_attr.get_or_insert((span, None));
        skip_encoding_if = Some((span, SkipEncodingIf::Default(default_attr.1)));
    }

    let member = match data.ident {
        Some(ident) => syn::Member::Named(ident.clone()),
        None => syn::Member::Unnamed(syn::Index {
            index: data.index as u32,
            span: data.span,
        }),
    };

    let access;

    if let Some(patterns) = patterns {
        match data.ident {
            Some(ident) => {
                let pat: syn::Pat;

                if skip.is_none() {
                    let var = quote::format_ident!("v{}", data.index);
                    pat = syn::parse_quote!(ref #var);
                    access = syn::parse_quote!(#var);
                } else {
                    pat = syn::parse_quote!(_);
                    access = syn::Expr::Path(syn::ExprPath {
                        attrs: Vec::new(),
                        qself: None,
                        path: syn::Path::from(quote::format_ident!("skipped_{ident}")),
                    });
                };

                patterns.push(syn::FieldPat {
                    attrs: Vec::new(),
                    member: syn::Member::Named(ident.clone()),
                    colon_token: Some(<Token![:]>::default()),
                    pat: Box::new(pat),
                });
            }
            None => {
                let pat;
                let path;

                if skip.is_none() {
                    let var = quote::format_ident!("v{}", data.index);
                    pat = syn::parse_quote!(ref #var);
                    path = var.into();
                } else {
                    pat = syn::parse_quote!(_);
                    path = syn::Path::from(quote::format_ident!("skipped_{}", data.index));
                };

                access = syn::Expr::Path(syn::ExprPath {
                    attrs: Vec::new(),
                    qself: None,
                    path,
                });

                patterns.push(syn::FieldPat {
                    attrs: Vec::new(),
                    member: syn::Member::Unnamed(syn::Index::from(data.index)),
                    colon_token: Some(<Token![:]>::default()),
                    pat: Box::new(pat),
                });
            }
        }
    } else {
        access = syn::parse_quote!(&self.#member);
    };

    let var = match &member {
        syn::Member::Named(ident) => e.cx.ident_with_span(&ident.to_string(), ident.span(), "_f"),
        syn::Member::Unnamed(index) => {
            e.cx.ident_with_span(&index.index.to_string(), index.span, "_f")
        }
    };

    let encode_kind = field_kind(data, mode, Only::Encode);
    let decode_kind = field_kind(data, mode, Only::Decode);

    let decode_optional = data
        .attr
        .is_default(&Mode {
            only: Only::Decode,
            ..*mode
        })
        .is_some();

    Field {
        span: data.span,
        index: data.index,
        as_mode,
        encode_path,
        decode_path,
        size_hint_path,
        name,
        name_span,
        pattern: pattern.map(|(_, p)| p),
        skip,
        flatten,
        skip_default,
        field_encoding,
        skip_encoding_if,
        default_attr,
        access,
        member,
        encode_kind,
        decode_kind,
        decode_optional,
        var,
        ty: data.ty,
    }
}

fn field_kind(data: &FieldData<'_>, mode: &Mode<'_>, only: Only) -> FieldKind {
    let mode = Mode { only, ..*mode };

    let custom = match only {
        Only::Encode => data.attr.encode_path(&mode).is_some(),
        Only::Decode => data.attr.decode_path(&mode).is_some(),
    };

    if custom || data.attr.skip(&mode).is_some() {
        return FieldKind::Custom;
    }

    match data.attr.encoding(&mode) {
        None | Some((_, FieldEncoding::Default)) => FieldKind::Default,
        Some(..) => FieldKind::Encoding,
    }
}

pub(crate) fn split_name(
    kind: Option<&ModeKind>,
    ty: Option<&(Span, syn::Type)>,
    all: Option<&(Span, NameAll)>,
    method: Option<&(Span, NameMethod)>,
) -> (NameAll, syn::Type, NameMethod, Option<Span>) {
    let kind_name_all = kind.and_then(ModeKind::default_name_all);

    let span = ty
        .map(|&(span, _)| span)
        .or(all.map(|&(span, _)| span))
        .or(method.map(|&(span, _)| span));

    let all = all.map(|&(_, v)| v);
    let method = method.map(|&(_, v)| v);

    let Some((_, ty)) = ty else {
        let all = all.or(kind_name_all).unwrap_or_default();
        let method = method.unwrap_or_else(|| all.name_method());
        return (all, all.ty(), method, span);
    };

    let (method, default_all) = match method {
        Some(method) => (method, method.name_all()),
        None => determine_name_method(ty),
    };

    let all = all.or(default_all).unwrap_or_default();
    (all, ty.clone(), method, span)
}

pub(crate) fn determine_type(expr: &syn::Expr) -> Option<(Span, syn::Type)> {
    Some((expr.span(), determine_type_inner(expr, false)?))
}

fn determine_type_inner(expr: &syn::Expr, neg: bool) -> Option<syn::Type> {
    match expr {
        syn::Expr::Lit(syn::ExprLit { lit, .. }) => match lit {
            syn::Lit::Str(..) => {
                return Some(syn::parse_quote!(str));
            }
            syn::Lit::ByteStr(..) => {
                return Some(syn::parse_quote!([u8]));
            }
            syn::Lit::Int(..) => {
                if neg {
                    return Some(syn::parse_quote!(isize));
                } else {
                    return Some(syn::parse_quote!(usize));
                }
            }
            _ => {}
        },
        syn::Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(..),
            expr,
            ..
        }) => {
            return determine_type_inner(expr, !neg);
        }
        _ => {}
    }

    None
}

fn determine_name_method(ty: &syn::Type) -> (NameMethod, Option<NameAll>) {
    match ty {
        syn::Type::Path(syn::TypePath {
            qself: None, path, ..
        }) if path.is_ident("str") => {
            return (
                NameMethod::Unsized(UnsizedMethod::Default),
                Some(NameAll::Name),
            );
        }
        ty if is_byte_slice(ty) => {
            return (
                NameMethod::Unsized(UnsizedMethod::Bytes),
                Some(NameAll::Name),
            );
        }
        _ => {}
    }

    (NameMethod::Sized, None)
}

/// Extract existing ident bounds which are present, so that the default type bounds can be excluded on this basis.
pub(crate) fn existing_bounds<'a>(
    bounds: &'a [(Span, MusliBound)],
    extra_idents: Option<&'a syn::Ident>,
) -> HashSet<&'a syn::Ident> {
    let mut idents = HashSet::new();

    for (_, bound) in bounds {
        let Some(ident) = bound.as_ident() else {
            continue;
        };

        idents.insert(ident);
    }

    if let Some(extra_ident) = extra_idents {
        idents.insert(extra_ident);
    }

    idents
}

/// Test if `ident` is used anywhere in `tokens`.
fn mentions(tokens: TokenStream, ident: &syn::Ident) -> bool {
    tokens.into_iter().any(|tt| match tt {
        TokenTree::Group(group) => mentions(group.stream(), ident),
        TokenTree::Ident(other) => other == *ident,
        _ => false,
    })
}

/// Set the span of every token in `tokens`, so that errors in a generated call
/// to a helper function point to the attribute which caused it.
fn respan(tokens: &impl ToTokens, span: Span) -> TokenStream {
    tokens
        .to_token_stream()
        .into_iter()
        .map(|mut tt| {
            tt.set_span(span);
            tt
        })
        .collect()
}
