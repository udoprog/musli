//! Helper for determining the mode we're currently in.

use core::fmt;

use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::ToTokens;
use syn::Token;

use super::ATTR;
use super::Only;
use super::attr::{FieldEncoding, ModeKind};
use super::tokens::Import;

#[derive(Clone, Copy)]
pub(crate) enum ModePath<'a> {
    Ident(&'a syn::Path),
    Musli(&'a syn::Path, &'a syn::Path),
}

impl ToTokens for ModePath<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match *self {
            ModePath::Ident(ident) => {
                ident.to_tokens(tokens);
            }
            ModePath::Musli(base, ident) => {
                base.to_tokens(tokens);
                <Token![::]>::default().to_tokens(tokens);
                tokens.extend([TokenTree::Ident(Ident::new("mode", Span::call_site()))]);
                <Token![::]>::default().to_tokens(tokens);
                ident.to_tokens(tokens);
            }
        }
    }
}

pub(crate) struct Trait<'a> {
    import: Import<'a>,
    mode: ModePath<'a>,
    allocator: Option<TokenStream>,
}

impl ToTokens for Trait<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        self.import.to_tokens(tokens);
        <Token![::]>::default().to_tokens(tokens);
        <Token![<]>::default().to_tokens(tokens);
        self.mode.to_tokens(tokens);

        if let Some(allocator) = &self.allocator {
            <Token![,]>::default().to_tokens(tokens);
            allocator.to_tokens(tokens);
        }

        <Token![>]>::default().to_tokens(tokens);
    }
}

pub(crate) struct ImportedMethod<'a> {
    trait_t: Trait<'a>,
    method: &'static str,
}

impl ToTokens for ImportedMethod<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        self.trait_t.to_tokens(tokens);
        <Token![::]>::default().to_tokens(tokens);
        tokens.extend([TokenTree::Ident(Ident::new(self.method, Span::call_site()))]);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Mode<'a> {
    /// Path to the crate, used to refer to the default modes.
    pub(crate) prefix: &'a syn::Path,
    pub(crate) kind: Option<&'a ModeKind>,
    pub(crate) mode_path: ModePath<'a>,
    pub(crate) encode_packed_t: Import<'a>,
    pub(crate) encode_bytes_t: Import<'a>,
    pub(crate) trace_encode_t: Import<'a>,
    pub(crate) encode_t: Import<'a>,
    pub(crate) decode_packed_t: Import<'a>,
    pub(crate) decode_bytes_t: Import<'a>,
    pub(crate) trace_decode_t: Import<'a>,
    pub(crate) decode_t: Import<'a>,
    pub(crate) only: Only,
}

impl<'a> Mode<'a> {
    /// The same mode, but where the implementations of `path` are used.
    pub(crate) fn with_path(&self, path: ModePath<'a>) -> Self {
        Self {
            mode_path: path,
            ..*self
        }
    }

    /// Construct a typed encode call.
    pub(crate) fn encode_t_encode(&self, encoding: FieldEncoding) -> ImportedMethod<'a> {
        let (encode_t, name) = match encoding {
            FieldEncoding::Packed => (self.encode_packed_t, "encode_packed"),
            FieldEncoding::Bytes => (self.encode_bytes_t, "encode_bytes"),
            FieldEncoding::Trace => (self.trace_encode_t, "trace_encode"),
            FieldEncoding::Default => (self.encode_t, "encode"),
        };

        ImportedMethod {
            trait_t: Trait {
                import: encode_t,
                mode: self.mode_path,
                allocator: None,
            },
            method: name,
        }
    }

    /// Construct a typed encode call.
    pub(crate) fn encode_t_size_hint(&self, encoding: FieldEncoding) -> Option<ImportedMethod<'a>> {
        let (encode_t, name) = match encoding {
            FieldEncoding::Default => (self.encode_t, "size_hint"),
            FieldEncoding::Trace => (self.trace_encode_t, "size_hint"),
            _ => return None,
        };

        Some(ImportedMethod {
            trait_t: Trait {
                import: encode_t,
                mode: self.mode_path,
                allocator: None,
            },
            method: name,
        })
    }

    /// Get the fully expanded trait.
    pub(crate) fn as_trait_t(&self, allocator: &syn::Type) -> Trait<'a> {
        match self.only {
            Only::Encode => Trait {
                import: self.encode_t,
                mode: self.mode_path,
                allocator: None,
            },
            Only::Decode => Trait {
                import: self.decode_t,
                mode: self.mode_path,
                allocator: Some(allocator.to_token_stream()),
            },
        }
    }

    /// Construct a typed decode call.
    pub(crate) fn decode_t_decode(
        &self,
        encoding: FieldEncoding,
        allocator: &syn::Type,
    ) -> ImportedMethod<'a> {
        let (decode_t, name) = match encoding {
            FieldEncoding::Packed => (self.decode_packed_t, "decode_packed"),
            FieldEncoding::Bytes => (self.decode_bytes_t, "decode_bytes"),
            FieldEncoding::Trace => (self.trace_decode_t, "trace_decode"),
            FieldEncoding::Default => (self.decode_t, "decode"),
        };

        ImportedMethod {
            trait_t: Trait {
                import: decode_t,
                mode: self.mode_path,
                allocator: Some(allocator.to_token_stream()),
            },
            method: name,
        }
    }
}

/// Format the attributes which select the given modes.
pub(crate) struct DisplayModes<'a>(pub(crate) &'a [ModeKind]);

impl fmt::Display for DisplayModes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let binary = self.0.contains(&ModeKind::Binary);
        let text = self.0.contains(&ModeKind::Text);

        let default = match (binary, text) {
            (true, true) => Some("Binary | Text"),
            (true, false) => Some("Binary"),
            (false, true) => Some("Text"),
            (false, false) => None,
        };

        let custom = self.0.iter().filter_map(|kind| match kind {
            ModeKind::Custom(path) => Some(display_tokens(path.to_token_stream())),
            _ => None,
        });

        let mut it = default
            .map(String::from)
            .into_iter()
            .chain(custom.map(|path| format!("mode = {path}")))
            .peekable();

        let mut separator = "";

        while let Some(mode) = it.next() {
            if it.peek().is_none() && !separator.is_empty() {
                separator = " and ";
            }

            write!(f, "{separator}#[{ATTR}({mode}, ..)]")?;
            separator = ", ";
        }

        Ok(())
    }
}

/// Format the tokens of a path the way it is usually written, rather than with
/// spaces between all of its tokens.
fn display_tokens(tokens: TokenStream) -> String {
    let mut out = String::new();
    let mut last_word = false;

    for tt in tokens {
        let word = matches!(tt, TokenTree::Ident(..) | TokenTree::Literal(..));

        if word && last_word {
            out.push(' ');
        }

        last_word = word;

        match tt {
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("", ""),
                };

                out.push_str(open);
                out.push_str(&display_tokens(group.stream()));
                out.push_str(close);
            }
            TokenTree::Punct(punct) => {
                out.push(punct.as_char());

                if matches!(punct.as_char(), ',' | ';') {
                    out.push(' ');
                }
            }
            tt => out.push_str(&tt.to_string()),
        }
    }

    out
}
