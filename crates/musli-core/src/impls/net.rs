use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use core::str::FromStr;

use crate::de::{Decode, Decoder, SequenceDecoder, VariantDecoder};
use crate::en::{Encode, Encoder, SequenceEncoder, VariantEncoder};
use crate::mode::{Binary, DefaultMode, Text};
use crate::{Allocator, Context};

#[derive(Encode, Decode)]
#[musli(crate)]
#[musli(Text, name_all = "kebab-case")]
enum IpAddrTag {
    Ipv4,
    Ipv6,
}

#[derive(Encode, Decode)]
#[musli(crate)]
#[musli(Text, name_all = "kebab-case")]
enum SocketAddrTag {
    V4,
    V6,
}

impl<M> Encode<M> for Ipv4Addr
where
    M: DefaultMode,
{
    type Encode = Self;

    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        if M::IS_TEXT {
            encoder.collect_string(self)
        } else {
            encoder.encode_array(&self.octets())
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for Ipv4Addr
where
    M: DefaultMode,
    A: Allocator,
{
    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        if M::IS_TEXT {
            let cx = decoder.cx();
            decoder.decode_unsized(|string: &str| Ipv4Addr::from_str(string).map_err(cx.map()))
        } else {
            decoder.decode_array::<4>().map(Ipv4Addr::from)
        }
    }
}

impl<M> Encode<M> for Ipv6Addr
where
    M: DefaultMode,
{
    type Encode = Self;

    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        if M::IS_TEXT {
            encoder.collect_string(self)
        } else {
            encoder.encode_array(&self.octets())
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for Ipv6Addr
where
    M: DefaultMode,
    A: Allocator,
{
    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        if M::IS_TEXT {
            let cx = decoder.cx();
            decoder.decode_unsized(|string: &str| Ipv6Addr::from_str(string).map_err(cx.map()))
        } else {
            decoder.decode_array::<16>().map(Ipv6Addr::from)
        }
    }
}

impl<M> Encode<M> for IpAddr
where
    M: DefaultMode,
{
    type Encode = Self;

    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        let mut variant = encoder.encode_variant()?;

        let tag = match self {
            IpAddr::V4(_) => IpAddrTag::Ipv4,
            IpAddr::V6(_) => IpAddrTag::Ipv6,
        };

        if M::IS_TEXT {
            variant.encode_tag()?.with_mode::<Text>().encode(&tag)?;
        } else {
            variant.encode_tag()?.with_mode::<Binary>().encode(&tag)?;
        }

        match self {
            IpAddr::V4(v4) => variant.encode_data()?.encode(v4)?,
            IpAddr::V6(v6) => variant.encode_data()?.encode(v6)?,
        }

        variant.finish_variant()
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for IpAddr
where
    M: DefaultMode,
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        decoder.decode_variant(|variant| {
            let tag: IpAddrTag = if M::IS_TEXT {
                variant.decode_tag()?.with_mode::<Text>().decode()?
            } else {
                variant.decode_tag()?.with_mode::<Binary>().decode()?
            };

            Ok(match tag {
                IpAddrTag::Ipv4 => Self::V4(variant.decode_value()?.decode()?),
                IpAddrTag::Ipv6 => Self::V6(variant.decode_value()?.decode()?),
            })
        })
    }
}

impl<M> Encode<M> for SocketAddrV4
where
    M: DefaultMode,
{
    type Encode = Self;

    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        if M::IS_TEXT {
            encoder.collect_string(self)
        } else {
            encoder.encode_pack_fn(|pack| {
                pack.push(self.ip())?;
                pack.push(self.port())?;
                Ok(())
            })
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for SocketAddrV4
where
    M: DefaultMode,
    A: Allocator,
{
    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        if M::IS_TEXT {
            let cx = decoder.cx();
            decoder.decode_unsized(|string: &str| SocketAddrV4::from_str(string).map_err(cx.map()))
        } else {
            decoder.decode_pack(|p| Ok(SocketAddrV4::new(p.next()?, p.next()?)))
        }
    }
}

impl<M> Encode<M> for SocketAddrV6
where
    M: DefaultMode,
{
    type Encode = Self;

    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        if M::IS_TEXT {
            encoder.collect_string(self)
        } else {
            encoder.encode_pack_fn(|pack| {
                pack.push(self.ip())?;
                pack.push(self.port())?;
                pack.push(self.flowinfo())?;
                pack.push(self.scope_id())?;
                Ok(())
            })
        }
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for SocketAddrV6
where
    M: DefaultMode,
    A: Allocator,
{
    // Not packed since it doesn't have a strongly defined memory layout, even
    // though it has a particular size.
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        if M::IS_TEXT {
            let cx = decoder.cx();
            decoder.decode_unsized(|string: &str| SocketAddrV6::from_str(string).map_err(cx.map()))
        } else {
            decoder.decode_pack(|p| Ok(Self::new(p.next()?, p.next()?, p.next()?, p.next()?)))
        }
    }
}

impl<M> Encode<M> for SocketAddr
where
    M: DefaultMode,
{
    const IS_BITWISE_ENCODE: bool = false;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        let mut variant = encoder.encode_variant()?;

        let tag = match self {
            SocketAddr::V4(_) => SocketAddrTag::V4,
            SocketAddr::V6(_) => SocketAddrTag::V6,
        };

        if M::IS_TEXT {
            variant.encode_tag()?.with_mode::<Text>().encode(&tag)?;
        } else {
            variant.encode_tag()?.with_mode::<Binary>().encode(&tag)?;
        }

        match self {
            SocketAddr::V4(v4) => variant.encode_data()?.encode(v4)?,
            SocketAddr::V6(v6) => variant.encode_data()?.encode(v6)?,
        }

        variant.finish_variant()
    }

    type Encode = Self;

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for SocketAddr
where
    M: DefaultMode,
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        decoder.decode_variant(|variant| {
            let tag: SocketAddrTag = if M::IS_TEXT {
                variant.decode_tag()?.with_mode::<Text>().decode()?
            } else {
                variant.decode_tag()?.with_mode::<Binary>().decode()?
            };

            Ok(match tag {
                SocketAddrTag::V4 => Self::V4(variant.decode_value()?.decode()?),
                SocketAddrTag::V6 => Self::V6(variant.decode_value()?.decode()?),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use core::net::{IpAddr, SocketAddr};

    use crate::{Decode, Encode};

    #[derive(Encode, Decode)]
    #[musli(crate)]
    #[allow(dead_code)]
    struct Container {
        ip_addr: IpAddr,
        sock_addr: SocketAddr,
    }
}
