//! Basic functions for dealing with memory in zero copy.

pub use self::packed_maybe_uninit::PackedMaybeUninit;
mod packed_maybe_uninit;

pub use self::uninit_mut::UninitMut;
mod uninit_mut;
