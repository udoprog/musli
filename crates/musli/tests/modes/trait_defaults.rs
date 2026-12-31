use std::fmt;
use std::marker::PhantomData;

use musli::alloc::Global;
use musli::de::{Decoder, SequenceDecoder, UnsizedVisitor, Visitor};
use musli::en::SequenceEncoder;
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
    type Cx = C;
    type Mode = M;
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
    fn cx(&self) -> Self::Cx {
        self.cx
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
    type Cx = C;
    type Mode = M;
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
    fn cx(&self) -> Self::Cx {
        self.cx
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
    type Cx = C;
    type Mode = M;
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
    fn cx(&self) -> Self::Cx {
        self.cx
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
            type Cx = C;
            type Mode = M;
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

            #[inline]
            fn cx(&self) -> Self::Cx {
                self.cx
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
        type Error = C::Error;
        #[cfg(not(test))]
        type Allocator = C::Allocator;
        #[cfg(not(test))]
        type TryClone = Self;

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
        type Error = C::Error;
        #[cfg(test)]
        type Allocator = C::Allocator;
        // Every attribute has to be active.
        #[cfg(test)]
        #[cfg(not(not(test)),)]
        type TryClone = Self;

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

/// The names of type parameters and fields do not matter.
#[test]
fn names() {
    struct Named<Cursor, Mark, X, Y> {
        cx: Cursor,
        context: X,
        _marker: PhantomData<(Mark, Y)>,
    }

    #[musli::trait_defaults]
    impl<'de, Cursor, Mark, X, Y> Decoder<'de> for Named<Cursor, Mark, X, Y>
    where
        X: Context,
        Y: 'static,
    {
        type Cx = X;
        type Mode = Y;
        type WithMode<N>
            = Named<Cursor, Mark, X, N>
        where
            N: 'static;

        #[inline]
        fn with_mode<N>(self) -> Self::WithMode<N>
        where
            N: 'static,
        {
            Named {
                cx: self.cx,
                context: self.context,
                _marker: PhantomData,
            }
        }

        #[inline]
        fn cx(&self) -> Self::Cx {
            self.context
        }

        #[inline]
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "nothing")
        }
    }

    struct AnyVisitor<Capture>(Capture);

    #[musli::trait_defaults]
    impl<'de, Capture, X> Visitor<'de, X> for AnyVisitor<Capture>
    where
        X: Context,
    {
        type Ok = Capture;

        #[inline]
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "nothing")
        }

        #[inline]
        fn visit_empty(self, _: X) -> Result<Self::Ok, Self::Error> {
            Ok(self.0)
        }
    }

    #[musli::trait_defaults]
    impl<'de, Capture, X> UnsizedVisitor<'de, X, str> for AnyVisitor<Capture>
    where
        X: Context,
    {
        type Ok = Capture;

        #[inline]
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "nothing")
        }

        #[inline]
        fn visit_ref(self, _: X, _: &str) -> Result<Self::Ok, Self::Error> {
            Ok(self.0)
        }
    }

    let cx = &context::new_in(Global::new());

    let decoder = Named {
        cx: 42u32,
        context: cx,
        _marker: PhantomData::<(u32, Binary)>,
    };

    assert_decoder(cx, &decoder);
    assert!(matches!(AnyVisitor(1u32).visit_empty(cx), Ok(1)));
    assert!(matches!(AnyVisitor(2u32).visit_ref(cx, "text"), Ok(2)));
}

/// The traits which decoders and encoders are made up of are supported, where
/// the error and allocator are the ones of the context.
#[test]
fn parts() {
    struct Part<C>(C);

    #[musli::trait_defaults]
    impl<'de, C> SequenceDecoder<'de> for Part<C>
    where
        C: Context,
    {
        type Cx = C;
        type Mode = Binary;
        type DecodeNext<'this>
            = MyDecoder<C, Binary>
        where
            Self: 'this;

        #[inline]
        fn cx(&self) -> Self::Cx {
            self.0
        }

        #[inline]
        fn decode_next(&mut self) -> Result<Self::DecodeNext<'_>, Self::Error> {
            Ok(MyDecoder {
                cx: self.0,
                _marker: PhantomData,
            })
        }

        #[inline]
        fn try_decode_next(&mut self) -> Result<Option<Self::DecodeNext<'_>>, Self::Error> {
            Ok(None)
        }
    }

    #[musli::trait_defaults]
    impl<C> SequenceEncoder for Part<C>
    where
        C: Context,
    {
        type Cx = C;
        type Mode = Binary;
        type EncodeNext<'this>
            = musli::__priv::Never<(C, Binary)>
        where
            Self: 'this;

        #[inline]
        fn cx(&self) -> Self::Cx {
            self.0
        }

        #[inline]
        fn encode_next(&mut self) -> Result<Self::EncodeNext<'_>, Self::Error> {
            Err(self.0.message("unsupported"))
        }

        #[inline]
        fn finish_sequence(self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    let cx = &context::new_in(Global::new());
    assert!(matches!(Part(cx).next::<u32>(), Ok(42)));
    assert!(Part(cx).push(42u32).is_err());
    assert!(Part(cx).finish_sequence().is_ok());
}
