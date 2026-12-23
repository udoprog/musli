use std::fmt;
use std::marker::PhantomData;

use musli::alloc::Global;
use musli::de::Decoder;
use musli::mode::Binary;
use musli::{Context, context};

pub struct MyDecoder<C, M> {
    cx: C,
    _marker: PhantomData<M>,
}

#[musli::trait_defaults]
impl<'de, C, M> Decoder<'de> for MyDecoder<C, M>
where
    C: Context,
    M: 'static,
{
    type WithMode<N>
        = MyDecoder<C, N>
    where
        N: 'static;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        MyDecoder {
            cx: self.cx,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "32-bit unsigned integers")
    }

    #[inline]
    fn decode_u32(self) -> Result<u32, Self::Error> {
        Ok(42)
    }
}

pub struct DocumentedDecoder<C, M> {
    cx: C,
    _marker: PhantomData<M>,
}

/// Attributes on the implementation are kept.
#[musli::trait_defaults]
/// Also when they come after the attribute.
#[cfg(test)]
#[allow(clippy::needless_lifetimes)]
impl<'de, C, M> Decoder<'de> for DocumentedDecoder<C, M>
where
    C: Context,
    M: 'static,
{
    type WithMode<N>
        = DocumentedDecoder<C, N>
    where
        N: 'static;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        DocumentedDecoder {
            cx: self.cx,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nothing")
    }
}

// If the attribute is not kept this conflicts with the implementation above.
#[musli::trait_defaults]
#[cfg(not(test))]
impl<'de, C, M> Decoder<'de> for DocumentedDecoder<C, M>
where
    C: Context,
    M: 'static,
{
    type WithMode<N>
        = DocumentedDecoder<C, N>
    where
        N: 'static;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        DocumentedDecoder {
            cx: self.cx,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nothing")
    }
}

macro_rules! decoder {
    ($name:ident { $($tt:tt)* }) => {
        pub struct $name<C, M> {
            cx: C,
            _marker: PhantomData<M>,
        }

        impl<C, M> $name<C, M> {
            fn new(cx: C) -> Self {
                Self {
                    cx,
                    _marker: PhantomData,
                }
            }
        }

        #[musli::trait_defaults]
        impl<'de, C, M> Decoder<'de> for $name<C, M>
        where
            C: Context,
            M: 'static,
        {
            type WithMode<N>
                = $name<C, N>
            where
                N: 'static;

            #[inline]
            fn with_mode<N>(self) -> Self::WithMode<N>
            where
                N: 'static,
            {
                $name {
                    cx: self.cx,
                    _marker: PhantomData,
                }
            }

            $($tt)*

            #[inline]
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "nothing")
            }
        }
    };
}

fn assert_decoder<'de, C, D>(cx: C, decoder: &D)
where
    C: Context,
    D: Decoder<'de, Cx = C, Error = C::Error, Allocator = C::Allocator, Mode = Binary>,
{
    // Both of these are the context which the decoder was constructed with.
    cx.advance(1);
    decoder.cx().advance(1);
}

/// Exactly one of the alternatives is active, whichever comes first.
#[test]
fn cfg_alternatives() {
    decoder!(First {
        #[cfg(test)]
        type TryClone = Self;
        #[cfg(not(test))]
        type TryClone = Self;

        #[cfg(test)]
        fn try_clone(&self) -> Option<Self::TryClone> {
            Some(Self::new(self.cx))
        }
        #[cfg(not(test))]
        fn try_clone(&self) -> Option<Self::TryClone> {
            None
        }
    });

    decoder!(Second {
        #[cfg(not(test))]
        type TryClone = Self;
        #[cfg(test)]
        type TryClone = Self;

        #[cfg(not(test))]
        fn try_clone(&self) -> Option<Self::TryClone> {
            None
        }
        #[cfg(test)]
        fn try_clone(&self) -> Option<Self::TryClone> {
            Some(Self::new(self.cx))
        }
    });

    let cx = &context::new_in(Global::new());

    let decoder = First::<_, Binary>::new(cx);
    assert_decoder(cx, &decoder);
    assert!(decoder.try_clone().is_some());

    let decoder = Second::<_, Binary>::new(cx);
    assert_decoder(cx, &decoder);
    assert!(decoder.try_clone().is_some());
}

/// Items which are configured out use the same defaults as if they were
/// missing.
#[test]
fn cfg_inactive() {
    decoder!(Inactive {
        #[cfg(not(test))]
        type Cx = C;
        #[cfg(not(test))]
        type Error = C::Error;
        #[cfg(not(test))]
        type Mode = M;
        #[cfg(not(test))]
        type Allocator = C::Allocator;
        #[cfg(not(test))]
        type TryClone = Self;

        #[cfg(not(test))]
        fn cx(&self) -> C {
            self.cx
        }

        #[cfg(not(test))]
        fn try_clone(&self) -> Option<Self::TryClone> {
            Some(Self::new(self.cx))
        }
    });

    let cx = &context::new_in(Global::new());
    let decoder = Inactive::<_, Binary>::new(cx);
    assert_decoder(cx, &decoder);
    assert!(decoder.try_clone().is_none());
}

/// Items which are active are used, and have no default beside them.
#[test]
fn cfg_active() {
    decoder!(Active {
        #[cfg(test)]
        type Cx = C;
        #[cfg(test)]
        type Error = C::Error;
        #[cfg(test)]
        type Mode = M;
        #[cfg(test)]
        type Allocator = C::Allocator;
        // Every attribute has to be active.
        #[cfg(test)]
        #[cfg(not(not(test)),)]
        type TryClone = Self;

        #[cfg(test)]
        fn cx(&self) -> C {
            self.cx
        }

        #[cfg(test)]
        fn try_clone(&self) -> Option<Self::TryClone> {
            Some(Self::new(self.cx))
        }
    });

    let cx = &context::new_in(Global::new());
    let decoder = Active::<_, Binary>::new(cx);
    assert_decoder(cx, &decoder);
    assert!(decoder.try_clone().is_some());
}

/// Only one of the attributes is active.
#[test]
fn cfg_partially_active() {
    decoder!(Partial {
        #[cfg(test)]
        #[cfg(not(test))]
        type TryClone = Self;

        #[cfg(test)]
        #[cfg(not(test))]
        fn try_clone(&self) -> Option<Self::TryClone> {
            Some(Self::new(self.cx))
        }
    });

    let cx = &context::new_in(Global::new());
    let decoder = Partial::<_, Binary>::new(cx);
    assert_decoder(cx, &decoder);
    assert!(decoder.try_clone().is_none());
}

/// A default for an item which is configured out does not affect an
/// implementation which has no type parameter to base it on.
#[test]
fn cfg_without_mode_parameter() {
    pub struct Fixed<C> {
        cx: C,
    }

    #[musli::trait_defaults]
    impl<'de, C> Decoder<'de> for Fixed<C>
    where
        C: Context,
    {
        type WithMode<N>
            = MyDecoder<C, N>
        where
            N: 'static;

        #[inline]
        fn with_mode<N>(self) -> Self::WithMode<N>
        where
            N: 'static,
        {
            MyDecoder {
                cx: self.cx,
                _marker: PhantomData,
            }
        }

        #[cfg(test)]
        type Mode = Binary;

        #[inline]
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "nothing")
        }
    }

    let cx = &context::new_in(Global::new());
    assert_decoder(cx, &Fixed { cx });
}
