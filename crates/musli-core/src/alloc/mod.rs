//! # Müsli Rust core allocation and collections library
//!
//! This library provides smart pointers and collections for managing allocated
//! values. This is similar to the Rust [`alloc`][std-alloc] crate, it provides
//! similar but more limited functionality. However it can do so safely using
//! the Müsli-specific [`Allocator`] trait allowing these types to be used in
//! `no_std` environments without requiring a nightly compiler or `unsafe`.
//!
//! [std-alloc]: rust_alloc

mod to_owned;
#[doc(inline)]
pub use self::to_owned::ToOwned;

mod allocator;
#[doc(inline)]
pub use self::allocator::{Allocator, FromAllocator, GlobalAllocator};

mod disabled;
#[doc(inline)]
pub use self::disabled::Disabled;

#[cfg(feature = "alloc")]
mod global;
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[doc(inline)]
pub use self::global::Global;
#[cfg(feature = "alloc")]
#[doc(hidden)]
pub use self::global::GlobalAlloc;

mod string;
pub(crate) use self::string::collect_string;
#[doc(inline)]
pub use self::string::{FromUtf8Error, String};

mod vec;
#[doc(inline)]
pub use self::vec::Vec;

mod boxed;
#[doc(inline)]
pub use self::boxed::Box;

#[allow(clippy::module_inception)]
mod alloc;
#[doc(hidden)]
pub use self::alloc::Alloc;

use core::fmt;

/// An allocation error.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct AllocError;

impl AllocError {
    /// Construct a new allocation error.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_core::alloc::AllocError;
    ///
    /// assert_eq!(AllocError::new().to_string(), "Failed to allocate memory");
    /// ```
    #[inline]
    pub const fn new() -> Self {
        Self
    }
}

impl fmt::Display for AllocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Failed to allocate memory")
    }
}

impl core::error::Error for AllocError {}
