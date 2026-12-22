use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Bytes {
    #[musli(bytes, with = module)]
    field: Vec<u8>,
}

#[derive(Encode, Decode)]
struct Packed {
    #[musli(with = module)]
    #[musli(packed)]
    field: Vec<u8>,
}

#[derive(Encode, Decode)]
struct Trace {
    #[musli(trace, encode_with = module::encode, decode_with = module::decode)]
    field: Vec<u8>,
}

#[derive(Encode, Decode)]
struct EncodeOnly {
    #[musli(encode_only, bytes, encode_with = module::encode)]
    field: Vec<u8>,
}

#[derive(Encode, Decode)]
struct ModeEncoding {
    #[musli(with = module)]
    #[musli(Text, bytes)]
    field: Vec<u8>,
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
