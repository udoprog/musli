//! A ZeroCopy [`Map`] and [`Set`] based on Google's [SwissTable] algorithm.
//!
//! While this results in slower map representation than [`phf`], it is more
//! suitable for large data sets.
//!
//! This implementation is derived from the [`hashbrown` crate], but has been
//! modified to:
//! * Write directly into a pre-allocated buffer rather that allocate
//!   internally.
//! * Tolerate unexpected representations. Since a loaded variant of this table
//!   can tolerate most byte representations we need to ensure that the table at
//!   most errors and don't end up exhibiting some under-specified behavior like
//!   looping forever on lookups.
//! * Use the same layout on every architecture.
//!
//! # Portability
//!
//! Stored tables have the same layout on every architecture, so they can be
//! read anywhere as long as the keys and values are portable as well. The byte
//! order of integers is specified with [`Endian<T, E>`], which can be looked up
//! using plain integers:
//!
//! ```
//! use musli_zerocopy::{Endian, OwnedBuf, endian};
//! use musli_zerocopy::swiss;
//!
//! let mut buf = OwnedBuf::new().with_byte_order::<endian::Big>();
//!
//! let map = swiss::store_map(&mut buf, [(Endian::be(10u32), Endian::be(1u32))])?;
//! let map = buf.bind(map)?;
//!
//! assert_eq!(map.get(&10u32)?.map(|v| v.to_ne()), Some(1));
//! # Ok::<_, musli_zerocopy::Error>(())
//! ```
//!
//! These are not portable:
//! * Keys and values containing `usize` or `isize`, and buffers which use
//!   `usize` as their [`Size`], since their width differs.
//! * Keys which are hashed as slices or arrays of integers wider than a byte,
//!   such as `Ref<[u32]>`, since the standard library hashes those in native
//!   byte order. Strings and slices of bytes are portable.
//! * Types with padding which depends on the alignment of an integer, since the
//!   alignment of `u64` and `u128` differs.
//!
//! Tables stored by `0.1.x` versions of this crate use a different format and
//! have to be rebuilt.
//!
//! [`Endian<T, E>`]: crate::Endian
//! [`Size`]: crate::Size
//! [`phf`]: crate::phf
//! [SwissTable]: <https://abseil.io/about/design/swisstables>
//! [`hashbrown` crate]: https://crates.io/crates/hashbrown

/// Map internals copied from hashbrown under the Apache 2.0 OR MIT license.
///
/// Copyright (c) 2016 Amanieu d'Antras
///
/// See:
/// <https://github.com/rust-lang/hashbrown/tree/3d2d1638d90053cb7d6a96090bc7c2bd2fd10d71>.
mod raw;

pub(crate) use self::entry::Entry;
mod entry;

#[doc(inline)]
pub use self::map::{Map, MapRef};
pub mod map;

#[doc(inline)]
pub use self::set::{Set, SetRef};
pub mod set;

#[cfg(feature = "alloc")]
mod constructor;

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[doc(inline)]
pub use self::factory::*;
#[cfg(feature = "alloc")]
mod factory;
