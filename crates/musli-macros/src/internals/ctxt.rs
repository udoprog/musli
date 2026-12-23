use std::cell::RefCell;
#[cfg(not(feature = "verbose"))]
use std::collections::HashMap;
use std::fmt::{self, Write};

use proc_macro2::Span;

use super::Mode;
use super::attr::{ModeIdent, ModeKind};
use super::mode::DisplayModes;

enum Report {
    /// An error reported directly by syn.
    Syn(syn::Error),
    /// An error with the modes it applies to, which are empty if it does not
    /// depend on the mode.
    Message {
        span: Span,
        message: String,
        modes: Vec<ModeKind>,
    },
}

struct Inner {
    b1: String,
    modes: Vec<ModeIdent>,
    errors: Vec<Report>,
    #[cfg(not(feature = "verbose"))]
    names: HashMap<String, usize>,
    #[cfg(not(feature = "verbose"))]
    types: usize,
}

pub(crate) struct Ctxt {
    inner: RefCell<Inner>,
}

impl Ctxt {
    /// Construct a new handling context.
    pub(crate) fn new() -> Self {
        Self {
            inner: RefCell::new(Inner {
                b1: String::new(),
                modes: Vec::new(),
                errors: Vec::new(),
                #[cfg(not(feature = "verbose"))]
                names: HashMap::new(),
                #[cfg(not(feature = "verbose"))]
                types: 0,
            }),
        }
    }

    /// Register a mode, unless it already is.
    pub(crate) fn register_mode(&self, mode: ModeIdent) {
        let mut inner = self.inner.borrow_mut();

        if !inner.modes.iter().any(|m| m.kind == mode.kind) {
            inner.modes.push(mode);
        }
    }

    /// Test if context contains errors.
    pub(crate) fn has_errors(&self) -> bool {
        !self.inner.borrow().errors.is_empty()
    }

    /// Report an error with a span.
    pub(crate) fn error_span<T>(&self, span: Span, message: T)
    where
        T: fmt::Display,
    {
        self.report(span, message.to_string(), None);
    }

    /// Report an error with a span which applies to the given mode.
    pub(crate) fn mode_error<T>(&self, mode: &Mode<'_>, span: Span, message: T)
    where
        T: fmt::Display,
    {
        self.report(span, message.to_string(), mode.kind);
    }

    /// The same error is only reported once, with every mode it applies to.
    fn report(&self, span: Span, message: String, mode: Option<&ModeKind>) {
        let mut inner = self.inner.borrow_mut();

        // Spans can only be compared through their debug representation.
        let key = format!("{span:?}");

        for error in &mut inner.errors {
            let Report::Message {
                span,
                message: other,
                modes,
            } = error
            else {
                continue;
            };

            if *other != message || modes.is_empty() != mode.is_none() {
                continue;
            }

            if format!("{span:?}") != key {
                continue;
            }

            if let Some(mode) = mode {
                if !modes.contains(mode) {
                    modes.push(mode.clone());
                }
            }

            return;
        }

        inner.errors.push(Report::Message {
            span,
            message,
            modes: mode.cloned().into_iter().collect(),
        });
    }

    /// Error reported directly by syn.
    pub(crate) fn syn_error(&self, error: syn::Error) {
        self.inner.borrow_mut().errors.push(Report::Syn(error));
    }

    /// Access interior errors.
    pub(crate) fn into_errors(self) -> Vec<syn::Error> {
        let errors = std::mem::take(&mut self.inner.borrow_mut().errors);

        errors
            .into_iter()
            .map(|error| match error {
                Report::Syn(error) => error,
                Report::Message {
                    span,
                    message,
                    modes,
                } => {
                    if modes.is_empty() {
                        syn::Error::new(span, message)
                    } else {
                        let modes = DisplayModes(&modes);
                        syn::Error::new(span, format_args!("In {modes} {message}"))
                    }
                }
            })
            .collect()
    }

    /// Get all extra modes specified, in the order they were registered.
    pub(crate) fn modes(&self) -> Vec<ModeIdent> {
        self.inner.borrow().modes.clone()
    }

    pub(crate) fn reset(&self) {
        #[cfg(not(feature = "verbose"))]
        {
            let mut inner = self.inner.borrow_mut();
            inner.names.clear();
            inner.types = 0;
        }
    }

    /// Build a lifetime.
    #[allow(unused)]
    pub(crate) fn lifetime(&self, name: &str) -> syn::Lifetime {
        self.with_string("'", name, "", |s| syn::Lifetime::new(s, Span::call_site()))
    }

    /// Build an identifier with the given name, escaped so it's harder to conflict with.
    pub(crate) fn ident(&self, name: &str) -> syn::Ident {
        self.ident_with_span(name, Span::call_site(), "")
    }

    /// Build an identifier with the given name, escaped so it's harder to conflict with.
    pub(crate) fn ident_with_span(&self, name: &str, span: Span, extra: &str) -> syn::Ident {
        let name = name.trim_start_matches("r#");
        self.with_string("", name, extra, |s| syn::Ident::new(s, span))
    }

    fn with_string<F, O>(&self, prefix: &str, name: &str, suffix: &str, f: F) -> O
    where
        F: FnOnce(&str) -> O,
    {
        let mut inner = self.inner.borrow_mut();

        #[cfg(not(feature = "verbose"))]
        {
            let index = if let Some(index) = inner.names.get(name) {
                *index
            } else {
                let index = inner.names.len();
                inner.names.insert(name.to_owned(), index);
                index
            };

            _ = write!(inner.b1, "{prefix}_{index}{suffix}");
        }

        #[cfg(feature = "verbose")]
        {
            let name = name.strip_prefix('_').unwrap_or(name);
            _ = write!(inner.b1, "{prefix}_{name}{suffix}");
        }

        let ident = f(&inner.b1);
        inner.b1.clear();
        ident
    }

    /// Build a type identifier with a span, prefixed so that it does not
    /// conflict with the name of a type in scope.
    pub(crate) fn type_with_span<N>(&self, name: N, span: Span) -> syn::Ident
    where
        N: fmt::Display,
    {
        self.type_with_span_inner(name, span, false)
    }

    /// Build a type identifier with a span, using the exact name.
    pub(crate) fn type_with_span_permanent<N>(&self, name: N, span: Span) -> syn::Ident
    where
        N: fmt::Display,
    {
        self.type_with_span_inner(name, span, true)
    }

    fn type_with_span_inner<N>(&self, name: N, span: Span, permanent: bool) -> syn::Ident
    where
        N: fmt::Display,
    {
        let mut inner = self.inner.borrow_mut();

        #[cfg(not(feature = "verbose"))]
        {
            _ = name;

            let index;

            if permanent {
                _ = write!(inner.b1, "{name}");
            } else {
                index = inner.types;
                inner.types += 1;
                _ = write!(inner.b1, "__T{index}");
            }
        }

        #[cfg(feature = "verbose")]
        {
            let prefix = if permanent { "" } else { "__" };
            _ = write!(inner.b1, "{prefix}{name}");
        }

        let ident = syn::Ident::new(&inner.b1, span);
        inner.b1.clear();
        ident
    }
}
