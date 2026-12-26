//! Readers and writers advance the context by the number of bytes they
//! process, which is what the positions in errors are based on.

use core::mem::size_of;

use musli::alloc::Global;
use musli::reader::{Reader, SliceReader};
use musli::writer::{BufWriter, IntoWriter};
use musli::{Context, Decode, Encode, Encoder, FixedBytes, Writer, context};

/// The error message for an error which is raised at the given position.
fn bad(at: usize) -> String {
    format!("bad (at byte {at})")
}

macro_rules! position {
    ($cx:expr) => {{
        $cx.message("bad");
        $cx.errors().last().unwrap().to_string()
    }};
}

#[test]
fn readers() {
    fn read<'de, R>(mut reader: R)
    where
        R: Reader<'de>,
    {
        let cx = &context::new().with_trace();

        assert_eq!(reader.read_array::<_, 4>(cx).unwrap(), [1, 2, 3, 4]);
        assert_eq!(position!(cx), bad(4));

        assert_eq!(reader.read_byte(cx).unwrap(), 5);
        assert_eq!(position!(cx), bad(5));

        let mut buf = [0; 2];
        reader.read(cx, &mut buf).unwrap();
        assert_eq!(buf, [6, 7]);
        assert_eq!(position!(cx), bad(7));

        reader.skip(cx, 1).unwrap();
        assert_eq!(position!(cx), bad(8));

        // Nothing is consumed if there is not enough input.
        assert!(reader.read_array::<_, 2>(cx).is_err());
        assert_eq!(position!(cx), bad(8));

        assert_eq!(reader.read_array::<_, 0>(cx).unwrap(), []);
        assert_eq!(reader.read_byte(cx).unwrap(), 9);
        assert_eq!(position!(cx), bad(9));

        assert!(reader.read_byte(cx).is_err());
        assert!(reader.is_eof());
        assert_eq!(position!(cx), bad(9));
    }

    let bytes = &[1, 2, 3, 4, 5, 6, 7, 8, 9][..];

    read(bytes);
    read(SliceReader::new(bytes));
    read(&mut SliceReader::new(bytes));
    read(bytes.limit(9));
    read(SliceReader::new(bytes).limit(9));
}

#[test]
fn slice_reader_as_input() {
    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Person {
        name: String,
        age: u32,
    }

    const ENCODING: musli::storage::Encoding = musli::storage::Encoding::new();

    let person = Person {
        name: String::from("Aristotle"),
        age: 61,
    };

    let bytes = ENCODING.to_vec(&person).unwrap();

    let actual: Person = ENCODING.decode(SliceReader::new(&bytes)).unwrap();
    assert_eq!(actual, person);

    let cx = context::new();
    let actual: Person = ENCODING.decode_with(&cx, SliceReader::new(&bytes)).unwrap();
    assert_eq!(actual, person);
}

#[test]
fn writers() {
    fn write<W>(mut writer: W)
    where
        W: Writer,
    {
        let cx = &context::new().with_trace();

        writer.write_bytes(cx, &[1, 2, 3]).unwrap();
        assert_eq!(position!(cx), bad(3));

        writer.write_byte(cx, 4).unwrap();
        assert_eq!(position!(cx), bad(4));

        let mut buffer = musli::alloc::Vec::new_in(Global::new());
        buffer.extend_from_slice(&[5, 6]).unwrap();
        writer.extend(cx, buffer).unwrap();
        assert_eq!(position!(cx), bad(6));
    }

    write(&mut Vec::new());
    write(&mut FixedBytes::<6>::new());
    write([0; 6].as_mut_slice().into_writer());
    write(BufWriter::new(Global::new()));
    write(musli::wrap::wrap(Vec::new()));
}

/// Nothing is counted if it does not fit.
#[test]
fn slice_writer_overflow() {
    let cx = &context::new().with_trace();

    let mut buf = [0; 2];
    let mut writer = buf.as_mut_slice().into_writer();

    writer.write_byte(cx, 1).unwrap();
    assert!(writer.write_bytes(cx, &[2, 3]).is_err());
    assert_eq!(position!(cx), bad(1));

    writer.write_byte(cx, 2).unwrap();
    assert!(writer.write_byte(cx, 3).is_err());
    assert_eq!(position!(cx), bad(2));
}

/// Fails to encode.
struct Bad;

impl<M> Encode<M> for Bad {
    type Encode = Self;

    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        Err(encoder.cx().message("bad"))
    }

    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

#[derive(Encode)]
#[musli(packed)]
struct Pack<T>(u32, [u8; 4], T);

#[derive(Encode)]
enum Variant {
    Tuple(u32, u32),
    Struct { a: Vec<u32>, b: u32 },
}

macro_rules! encode_error {
    ($format:ident, $writer:expr, $value:expr) => {{
        let cx = context::new().with_trace();
        let encoding = musli::$format::Encoding::new();
        assert!(encoding.encode_with(&cx, $writer, &$value).is_err());
        cx.errors().next().unwrap().to_string()
    }};
}

/// What is buffered before it's written is only counted once.
#[test]
fn buffered_is_counted_once() {
    macro_rules! test {
        ($format:ident, $value:expr) => {{
            let mut out = Vec::new();
            let error = encode_error!($format, &mut out, ($value, $value, Bad));

            // All that has been written comes before the value which is bad.
            assert!(!out.is_empty());
            assert_eq!(error, bad(out.len()));

            let mut slice = [0; 256];
            let slice = encode_error!($format, slice.as_mut_slice(), ($value, $value, Bad));
            assert_eq!(slice, error);
        }};
    }

    test!(storage, Pack(1, [2; 4], 3u32));
    test!(wire, Pack(1, [2; 4], 3u32));
    test!(descriptive, Pack(1, [2; 4], 3u32));
    test!(json, Pack(1, [2; 4], 3u32));
}

/// The size of a container in JSONB comes before its content, so everything is
/// buffered and an error is raised before anything has been written.
#[test]
fn jsonb_is_counted_once() {
    macro_rules! test {
        ($value:expr) => {{
            let len = musli::sqlite_jsonb::to_vec(&$value).unwrap().len();
            let error = encode_error!(sqlite_jsonb, &mut Vec::new(), ($value, $value, Bad));
            assert_eq!(error, bad(len * 2));
        }};
    }

    test!(vec![1u32, 2, 3]);
    test!(vec![vec![1u32, 2, 3], vec![4]]);
    test!(std::collections::BTreeMap::from([("a", 1u32), ("b", 2)]));
    test!(Pack(1, [2; 4], 3u32));
    test!(musli::compat::Bytes([1u8, 2, 3]));
    test!(Variant::Tuple(1, 2));
    test!(Variant::Struct {
        a: vec![1, 2, 3],
        b: 4
    });
}

/// Inside of a pack, positions are relative to where the pack starts.
#[test]
fn inside_of_pack() {
    #[derive(Encode)]
    #[musli(packed)]
    struct Native(#[musli(bytes)] [u8; 4], Bad);

    macro_rules! test {
        ($format:ident) => {{
            let mut out = Vec::new();
            let error = encode_error!($format, &mut out, (1u32, Native([1; 4], Bad)));
            let at = out.len() + size_of::<[u8; 4]>();
            assert_eq!(error, format!(".1: {}", bad(at)));
        }};
    }

    test!(wire);
    test!(descriptive);
}
