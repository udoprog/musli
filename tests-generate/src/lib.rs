#![no_std]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

/// Default random seed to use.
pub const RNG_SEED: u64 = 2718281828459045235;

#[macro_export]
macro_rules! options {
    (
        $init_vis:vis unsafe fn $init:ident();
        $enumerate_vis:vis fn $enumerate:ident();
        $($(#[$($meta:meta)*])* $vis:vis static $ident:ident: $value_ty:ty = $range:expr, $miri:expr;)*
    ) => {
        /// Initialize the specified statics.
        ///
        /// # Safety
        ///
        /// Must only be called ONCE at the start of a program.
        $init_vis unsafe fn $init() {
            $(unsafe {
                let key = concat!("MUSLI_", stringify!($ident));

                if let Ok(var) = ::std::env::var(key) {
                    if let Some(value) = $crate::parse::<$value_ty>(&var) {
                        _ = $ident.replace(value);
                    } else {
                        std::eprintln!("Could not parse {key}={var}")
                    }
                }
            })*
        }

        #[allow(unused)]
        $enumerate_vis fn $enumerate<F, E>(mut out: F) -> Result<(), E>
        where
            F: FnMut(&str, &dyn core::fmt::Debug) -> Result<(), E>
        {
            $({
                let key = concat!("MUSLI_", stringify!($ident));
                let value = $ident.get();
                out(key, &value)?;
            })*

            Ok(())
        }

        $(
            $(#[$($meta)*])*
            #[cfg(miri)]
            $vis static $ident: $crate::Opt<$value_ty> = $crate::Opt::new($miri);
            $(#[$($meta)*])*
            #[cfg(not(miri))]
            $vis static $ident: $crate::Opt<$value_ty> = $crate::Opt::new($range);
        )*
    }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for ::core::ops::Range<usize> {}
    impl Sealed for usize {}
}

pub trait Parse: Sized + self::sealed::Sealed {
    fn parse(input: &str) -> Option<Self>;
}

impl Parse for ::core::ops::Range<usize> {
    #[inline]
    fn parse(input: &str) -> Option<Self> {
        if let Some((from, to)) = input.split_once("..=") {
            let from = from.parse().ok()?;
            let to: usize = to.parse().ok()?;
            return Some(from..(to + 1));
        }

        if let Some((from, to)) = input.split_once("..") {
            return Some(from.parse().ok()?..to.parse().ok()?);
        }

        let value: usize = input.parse().ok()?;
        Some(value..(value + 1))
    }
}

impl Parse for usize {
    #[inline]
    fn parse(input: &str) -> Option<Self> {
        input.parse().ok()
    }
}

#[doc(hidden)]
pub fn parse<T: Parse>(input: &str) -> Option<T> {
    T::parse(input)
}

pub mod generate;
#[doc(inline)]
pub use self::generate::{Generate, Rng};

mod opt;
#[doc(hidden)]
pub use self::opt::Opt;

/// Build common RNG with custom seed.
pub fn rng_with_seed(seed: u64) -> generate::Rng {
    generate::Rng::from_seed(seed)
}

/// Build common RNG.
pub fn rng() -> generate::Rng {
    rng_with_seed(RNG_SEED)
}
