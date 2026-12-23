use std::fmt;
use std::marker::PhantomData;

use musli::{Context, Decoder, Encoder};

struct Empty<C, M> {
    cx: C,
    _marker: PhantomData<M>,
}

#[musli::trait_defaults]
impl<'de, C, M> Decoder<'de> for Empty<C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Mode = M;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nothing")
    }
}

#[musli::trait_defaults]
impl<C, M> Encoder for Empty<C, M>
where
    C: Context,
    M: 'static,
{
    type Cx = C;
    type Mode = M;

    fn cx(&self) -> Self::Cx {
        self.cx
    }

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nothing")
    }
}

fn main() {}
