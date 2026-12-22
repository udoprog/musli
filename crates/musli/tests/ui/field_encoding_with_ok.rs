use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Struct {
    /// The module is only used in one of the modes.
    #[musli(bytes)]
    #[musli(Text, with = module)]
    mode: Vec<u8>,
    /// The function is only used when decoding.
    #[musli(bytes, decode_with = module::decode)]
    decode: Vec<u8>,
    /// The module is only used when encoding.
    #[musli(bytes)]
    #[musli(encode_only, with = module)]
    encode: Vec<u8>,
}

mod module {
    use musli::{Decoder, Encoder};

    pub fn encode<E>(_: &Vec<u8>, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder,
    {
        encoder.encode_empty()
    }

    pub fn decode<'de, D>(decoder: D) -> Result<Vec<u8>, D::Error>
    where
        D: Decoder<'de>,
    {
        decoder.decode_empty()?;
        Ok(Vec::new())
    }
}

fn main() {}
