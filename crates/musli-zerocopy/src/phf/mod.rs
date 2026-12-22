//! A ZeroCopy [`Map`] and [`Set`] based on perfect hash functions.
//!
//! While these maps can be incredibly performant, they can be incredibly
//! expensive to build. So avoid these if you're storing many elements.
//!
//! For very large maps and sets, prefer to use [`swiss`] instead.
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
//! use musli_zerocopy::phf;
//!
//! let mut buf = OwnedBuf::new().with_byte_order::<endian::Big>();
//!
//! let map = phf::store_map(&mut buf, [(Endian::be(10u32), Endian::be(1u32))])?;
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
//! [`swiss`]: crate::swiss

// Map internals copied from rust-phf under the MIT license.
//
// See:
// https://github.com/rust-phf/rust-phf/tree/b7116ff519415d302c070aa313831cd473b1a911

#[cfg(feature = "alloc")]
pub(crate) mod generator;

pub(crate) mod hashing;

pub(crate) use self::entry::{Displacement, Entry};
mod entry;

#[doc(inline)]
pub use self::map::{Map, MapRef};
pub mod map;

#[doc(inline)]
pub use self::set::{Set, SetRef};
pub mod set;

#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[doc(inline)]
pub use self::factory::*;
#[cfg(feature = "alloc")]
mod factory;
