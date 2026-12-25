//! Runtime dispatch over the [`Format`]s which message bodies can be encoded
//! with.
//!
//! Dispatch has to happen at runtime rather than through generics, since a
//! server adapts to whichever format a client asks for. See the [wire format]
//! for details.
//!
//! [wire format]: crate::api#wire-format

use core::fmt::{self, Write};
use core::str::{self, FromStr};

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use musli::alloc::Global;
use musli::reader::SliceReader;

use crate::api::{
    ChannelId, DecodeBody, EncodeBody, MessageId, Metadata, MetadataError, Mode, RequestHeader,
    ResponseHeader, VERSION,
};

/// The serialization format used for message bodies.
///
/// The format is negotiated once per connection via its MIME type in the
/// [`Metadata::CONTENT_TYPE`] (`$content-type`) negotiation entry, see the
/// [negotiation protocol]. Message *headers* are never affected by this and
/// always use a fixed envelope, which is what makes negotiation possible in the
/// first place.
///
/// The variants are ordered from least to most capable. Each capability that is
/// dropped makes the encoding more compact:
///
/// | | MIME type | `reorder` | `missing` | `unknown` | `self` |
/// |-|-|-|-|-|-|
/// | [`Packed`] | `application/vnd.musli.packed` | ✗ | ✗ | ✗ | ✗ |
/// | [`Storage`] | `application/vnd.musli.storage` | ✔ | ✔ | ✗ | ✗ |
/// | [`Wire`] | `application/vnd.musli.wire` | ✔ | ✔ | ✔ | ✗ |
/// | [`Descriptive`] | `application/vnd.musli.descriptive` | ✔ | ✔ | ✔ | ✔ |
/// | [`Json`] | `application/json` | ✔ | ✔ | ✔ | ✔ |
///
/// * `reorder` determines whether fields may be reordered in the model.
/// * `missing` determines whether decoding tolerates missing fields, which is
///   what allows new optional fields to be added.
/// * `unknown` determines whether decoding can skip fields it does not know
///   about. A format which can do this is *fully upgrade safe*, since an old
///   peer can talk to a new one.
/// * `self` determines whether the format is self-descriptive, so that the data
///   can be decoded without the model.
///
/// [negotiation protocol]: crate::api#negotiating-the-format
/// [`Packed`]: Format::Packed
/// [`Storage`]: Format::Storage
/// [`Wire`]: Format::Wire
/// [`Descriptive`]: Format::Descriptive
/// [`Json`]: Format::Json
///
/// # Examples
///
/// ```
/// use musli_net::Format;
///
/// assert_eq!(Format::default(), Format::Wire);
/// assert_eq!(Format::Wire.mime_type(), "application/vnd.musli.wire");
/// assert_eq!(Format::from_mime_type("application/json"), Some(Format::Json));
/// assert!(Format::Wire.is_upgrade_safe());
/// assert!(!Format::Storage.is_upgrade_safe());
/// assert!(Format::Json.is_human_readable());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Format {
    /// The `musli::packed` format (`application/vnd.musli.packed`).
    ///
    /// The most compact format, but it requires that both peers use exactly the
    /// same model. Suitable when client and server are deployed together.
    Packed,
    /// The `musli::storage` format (`application/vnd.musli.storage`).
    ///
    /// Tolerates missing fields, but cannot skip fields it does not know about.
    Storage,
    /// The `musli::wire` format (`application/vnd.musli.wire`).
    ///
    /// Fully upgrade safe, so peers built against different versions of the
    /// model can talk to each other. This is the default.
    Wire,
    /// The `musli::descriptive` format (`application/vnd.musli.descriptive`).
    ///
    /// Fully upgrade safe and self-descriptive, at the cost of a larger
    /// payload.
    Descriptive,
    /// The `musli::json` format (`application/json`).
    ///
    /// Human readable, which is useful when the traffic has to be inspected by
    /// hand. Encoded using the [`Text`] mode so that fields are keyed by name.
    ///
    /// [`Text`]: musli::mode::Text
    Json,
}

impl Format {
    /// The default format, which is [`Format::Wire`].
    ///
    /// This is used by a client which has not picked a format, and by a server
    /// for a connection which has not negotiated one.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert_eq!(Format::DEFAULT, Format::Wire);
    /// ```
    pub const DEFAULT: Self = Self::Wire;

    /// Every built-in format in order of increasing capability.
    ///
    /// Note that a runtime build may only support a subset of these formats.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert!(Format::ALL.contains(&Format::Json));
    /// ```
    pub const ALL: &'static [Format] = &[
        Format::Packed,
        Format::Storage,
        Format::Wire,
        Format::Descriptive,
        Format::Json,
    ];

    /// The short name of the format.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert_eq!(Format::Wire.name(), "wire");
    /// ```
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Format::Packed => "packed",
            Format::Storage => "storage",
            Format::Wire => "wire",
            Format::Descriptive => "descriptive",
            Format::Json => "json",
        }
    }

    /// The MIME type used to negotiate this format on the wire.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert_eq!(Format::Json.mime_type(), "application/json");
    /// assert_eq!(Format::Wire.mime_type(), "application/vnd.musli.wire");
    /// ```
    #[inline]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Format::Packed => "application/vnd.musli.packed",
            Format::Storage => "application/vnd.musli.storage",
            Format::Wire => "application/vnd.musli.wire",
            Format::Descriptive => "application/vnd.musli.descriptive",
            Format::Json => "application/json",
        }
    }

    /// Resolve a built-in format from its MIME type.
    ///
    /// Matching is exact and case sensitive.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert_eq!(Format::from_mime_type("application/json"), Some(Format::Json));
    /// assert_eq!(Format::from_mime_type("application/vnd.musli.wire"), Some(Format::Wire));
    /// assert_eq!(Format::from_mime_type("application/cbor"), None);
    /// ```
    #[inline]
    pub fn from_mime_type(mime: &str) -> Option<Self> {
        match mime {
            "application/vnd.musli.packed" => Some(Format::Packed),
            "application/vnd.musli.storage" => Some(Format::Storage),
            "application/vnd.musli.wire" => Some(Format::Wire),
            "application/vnd.musli.descriptive" => Some(Format::Descriptive),
            "application/json" => Some(Format::Json),
            _ => None,
        }
    }

    /// Test if this build of `musli-net` has support for this format.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert!(Format::DEFAULT.is_supported());
    /// ```
    #[inline]
    pub const fn is_supported(self) -> bool {
        is_supported(self)
    }

    /// Test if the format can skip over unknown fields, making it fully upgrade
    /// safe.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert!(Format::Wire.is_upgrade_safe());
    /// assert!(!Format::Packed.is_upgrade_safe());
    /// ```
    #[inline]
    pub const fn is_upgrade_safe(self) -> bool {
        matches!(self, Format::Wire | Format::Descriptive | Format::Json)
    }

    /// Test if the format is self-descriptive, so that data can be decoded
    /// without access to the model.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert!(Format::Descriptive.is_self_descriptive());
    /// assert!(!Format::Wire.is_self_descriptive());
    /// ```
    #[inline]
    pub const fn is_self_descriptive(self) -> bool {
        matches!(self, Format::Descriptive | Format::Json)
    }

    /// Test if the format produces output which is meant to be read by humans.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert!(Format::Json.is_human_readable());
    /// assert!(!Format::Wire.is_human_readable());
    /// ```
    #[inline]
    pub const fn is_human_readable(self) -> bool {
        matches!(self, Format::Json)
    }

    /// A dense internal index for storing the format in an atomic.
    #[cfg(feature = "client")]
    #[inline]
    pub(crate) const fn to_index(self) -> u8 {
        match self {
            Format::Packed => 0,
            Format::Storage => 1,
            Format::Wire => 2,
            Format::Descriptive => 3,
            Format::Json => 4,
        }
    }

    /// Recover a format from [`Format::to_index`].
    #[cfg(feature = "client")]
    #[inline]
    pub(crate) const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Format::Packed),
            1 => Some(Format::Storage),
            2 => Some(Format::Wire),
            3 => Some(Format::Descriptive),
            4 => Some(Format::Json),
            _ => None,
        }
    }
}

impl Default for Format {
    /// Construct the default format, which is [`Format::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert_eq!(Format::default(), Format::Wire);
    /// ```
    #[inline]
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Format {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error returned when parsing a [`Format`] from a string which is not the
/// [`name`] of any format.
///
/// [`name`]: Format::name
///
/// # Examples
///
/// ```
/// use musli_net::Format;
///
/// let error = "yaml".parse::<Format>().unwrap_err();
/// assert_eq!(error.to_string(), "unknown format, expected one of: packed, storage, wire, descriptive, json");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseFormatError {
    _private: (),
}

impl fmt::Display for ParseFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown format, expected one of: packed, storage, wire, descriptive, json")
    }
}

impl core::error::Error for ParseFormatError {}

impl FromStr for Format {
    type Err = ParseFormatError;

    /// Parse a format from exactly what its [`Display`] implementation and
    /// [`Format::name`] produce.
    ///
    /// Matching is case sensitive and does not trim whitespace.
    ///
    /// [`Display`]: fmt::Display
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net::Format;
    ///
    /// assert_eq!("wire".parse::<Format>(), Ok(Format::Wire));
    /// assert!("Wire".parse::<Format>().is_err());
    ///
    /// for format in Format::ALL {
    ///     assert_eq!(format.to_string().parse::<Format>(), Ok(*format));
    /// }
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for &format in Self::ALL {
            if format.name() == s {
                return Ok(format);
            }
        }

        Err(ParseFormatError { _private: () })
    }
}

/// Test if `format` can be carried in `mode`.
///
/// A [`Mode::Text`] frame has to be valid UTF-8 in its entirety, so it can only
/// carry human-readable formats.
///
/// # Examples
///
/// ```
/// use musli_net::{Format, Mode, format};
///
/// assert!(format::mode_accepts(Mode::Binary, Format::Wire));
/// assert!(format::mode_accepts(Mode::Text, Format::Json));
/// assert!(!format::mode_accepts(Mode::Text, Format::Wire));
/// ```
#[inline]
pub const fn mode_accepts(mode: Mode, format: Format) -> bool {
    match mode {
        Mode::Binary => true,
        Mode::Text => format.is_human_readable(),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InvalidMetadata {
    Core(MetadataError),
    InvalidUtf8,
    TooLarge,
    Truncated,
    Separator,
    UnknownProtocolKey,
    DuplicateProtocolKey,
    InvalidContentType,
}

impl fmt::Display for InvalidMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Core(error) => fmt::Display::fmt(error, f),
            Self::InvalidUtf8 => write!(
                f,
                "a value is not UTF-8 without control characters of at most {} bytes",
                Metadata::MAX_VALUE
            ),
            Self::TooLarge => {
                write!(f, "the block is larger than {} bytes", Metadata::MAX_BYTES)
            }
            Self::Truncated => write!(f, "an entry is truncated"),
            Self::Separator => write!(f, "a line has no `: ` separator"),
            Self::UnknownProtocolKey => write!(f, "an unknown protocol metadata key"),
            Self::DuplicateProtocolKey => {
                write!(f, "a protocol metadata key appears more than once")
            }
            Self::InvalidContentType => write!(f, "an invalid `$content-type` value"),
        }
    }
}

/// The tag byte which terminates a binary header block.
///
/// A header id is never zero, so this can never be confused for one.
const END_OF_HEADERS: u8 = 0;

/// The mask which recovers the header id out of a binary tag byte.
const ID_MASK: u8 = 0b0011_1111;

/// The shift which recovers the width class out of a binary tag byte.
const WIDTH_SHIFT: u32 = 6;

/// One header of a message envelope.
///
/// Each header is addressed by a small `id` in the binary envelope and by
/// `name` in the text one, so the two spellings carry exactly the same model.
#[derive(Clone, Copy)]
pub(crate) struct Header {
    /// The identifier used in the binary envelope, which is never zero and
    /// never wider than [`ID_MASK`].
    pub(crate) id: u8,
    /// The name used in the text envelope.
    pub(crate) name: &'static str,
    /// Whether this header carries an optional [`MessageId`] rather than an
    /// unsigned integer.
    pub(crate) is_id: bool,
}

/// The value read from or written to a single envelope header.
#[derive(Clone, Copy)]
pub(crate) enum HeaderField {
    /// An unsigned integer header value.
    Int(u32),
    /// An optional named message identifier header value.
    Id(Option<MessageId>),
}

/// A value which can be carried by a header.
pub(crate) trait HeaderValue
where
    Self: Copy,
{
    const ZERO: Self;
    const IS_ID: bool = false;

    /// Convert into the common header representation for writing.
    fn to_field(self) -> HeaderField;

    /// Apply an integer value read off the wire, returning `None` if out of
    /// range or wrong type.
    fn from_int(value: u32) -> Option<Self> {
        let _ = value;
        None
    }

    /// Apply a message id value read off the wire, returning `None` if wrong
    /// type.
    fn from_id(value: Option<MessageId>) -> Option<Self> {
        let _ = value;
        None
    }
}

macro_rules! header_value {
    ($($ty:ty),* $(,)?) => {
        $(
            impl HeaderValue for $ty {
                const ZERO: Self = 0;

                #[inline]
                fn to_field(self) -> HeaderField {
                    HeaderField::Int(u32::from(self))
                }

                #[inline]
                fn from_int(value: u32) -> Option<Self> {
                    Self::try_from(value).ok()
                }
            }
        )*
    };
}

header_value!(u8, u16);

impl HeaderValue for u32 {
    const ZERO: Self = 0;

    #[inline]
    fn to_field(self) -> HeaderField {
        HeaderField::Int(self)
    }

    #[inline]
    fn from_int(value: u32) -> Option<Self> {
        Some(value)
    }
}

impl HeaderValue for ChannelId {
    const ZERO: Self = ChannelId::NONE;

    #[inline]
    fn to_field(self) -> HeaderField {
        HeaderField::Int(u32::from(self.raw()))
    }

    #[inline]
    fn from_int(value: u32) -> Option<Self> {
        Some(ChannelId::from_u16(u16::try_from(value).ok()?))
    }
}

impl HeaderValue for Option<MessageId> {
    const ZERO: Self = None;
    const IS_ID: bool = true;

    #[inline]
    fn to_field(self) -> HeaderField {
        HeaderField::Id(self)
    }

    #[inline]
    fn from_id(value: Option<MessageId>) -> Option<Self> {
        Some(value)
    }
}

/// A message envelope, which is a block of headers in either spelling.
///
/// See the [wire format] for the shape this produces.
///
/// [wire format]: crate::api#wire-format
// NB: Only the modules which speak the protocol have any use for envelopes.
pub(crate) trait Envelope
where
    Self: Sized,
{
    /// Every header this envelope knows about, in the order they are written.
    const HEADERS: &'static [Header];

    /// The envelope with every header left at zero or `None`, which is what an
    /// absent header reads back as.
    fn empty() -> Self;

    /// Read the value of one of [`Envelope::HEADERS`].
    fn get(&self, id: u8) -> HeaderField;

    /// Apply an integer value to one of [`Envelope::HEADERS`].
    fn set_int(&mut self, id: u8, value: u32) -> Result<(), Error>;

    /// Apply a message id value to one of [`Envelope::HEADERS`].
    fn set_id(&mut self, id: u8, value: Option<MessageId>) -> Result<(), Error>;
}

macro_rules! envelope {
    ($ty:ident { $($id:literal => $field:ident : $field_ty:ty,)* }) => {
        impl Envelope for $ty {
            const HEADERS: &'static [Header] = &[
                $(Header { id: $id, name: stringify!($field), is_id: <$field_ty as HeaderValue>::IS_ID },)*
            ];

            #[inline]
            fn empty() -> Self {
                Self {
                    $($field: HeaderValue::ZERO,)*
                }
            }

            #[inline]
            fn get(&self, id: u8) -> HeaderField {
                match id {
                    $($id => self.$field.to_field(),)*
                    _ => HeaderField::Int(0),
                }
            }

            #[inline]
            fn set_int(&mut self, id: u8, value: u32) -> Result<(), Error> {
                match id {
                    $(
                        $id => {
                            if <$field_ty as HeaderValue>::IS_ID {
                                return Err(Error::new(Message::HeaderType {
                                    name: stringify!($field),
                                }));
                            }

                            let Some(value) = HeaderValue::from_int(value) else {
                                return Err(Error::new(Message::HeaderRange {
                                    name: stringify!($field),
                                    value,
                                }));
                            };

                            self.$field = value;
                        }
                    )*
                    // NB: Callers only ever pass an id which came out of
                    // `HEADERS`, an unknown one is reported before it gets
                    // here.
                    _ => return Err(Error::new(Message::UnknownHeader { id })),
                }

                Ok(())
            }

            #[inline]
            fn set_id(&mut self, id: u8, value: Option<MessageId>) -> Result<(), Error> {
                match id {
                    $(
                        $id => {
                            let Some(value) = HeaderValue::from_id(value) else {
                                return Err(Error::new(Message::HeaderType {
                                    name: stringify!($field),
                                }));
                            };

                            self.$field = value;
                        }
                    )*
                    _ => return Err(Error::new(Message::UnknownHeader { id })),
                }

                Ok(())
            }
        }
    };
}

/// Append a [`RequestHeader`] envelope in the selected socket mode.
pub fn encode_request_header(
    mode: Mode,
    out: &mut Vec<u8>,
    header: &RequestHeader,
) -> Result<(), Error> {
    encode_envelope(mode, out, header)
}

/// Decode a [`RequestHeader`] envelope, advancing `at` on success.
pub fn decode_request_header(
    mode: Mode,
    buf: &[u8],
    at: &mut usize,
) -> Result<RequestHeader, Error> {
    decode_envelope(mode, buf, at)
}

/// Append a [`ResponseHeader`] envelope in the selected socket mode.
pub fn encode_response_header(
    mode: Mode,
    out: &mut Vec<u8>,
    header: &ResponseHeader,
) -> Result<(), Error> {
    encode_envelope(mode, out, header)
}

/// Decode a [`ResponseHeader`] envelope, advancing `at` on success.
pub fn decode_response_header(
    mode: Mode,
    buf: &[u8],
    at: &mut usize,
) -> Result<ResponseHeader, Error> {
    decode_envelope(mode, buf, at)
}

// NB: `version` is first in both, and its id is fixed forever. It is the one
// header which has to keep meaning what it means across every version of the
// protocol, since it is what says which version the rest is written against.
envelope! {
    RequestHeader {
        1 => version: u32,
        2 => serial: u32,
        3 => id: Option<MessageId>,
        4 => channel: ChannelId,
        5 => app: u32,
    }
}

envelope! {
    ResponseHeader {
        1 => version: u32,
        2 => serial: u32,
        3 => broadcast: Option<MessageId>,
        4 => error: u8,
        5 => channel: ChannelId,
        6 => app: u32,
    }
}

/// The id of the `version` header, which is the same in every envelope.
const VERSION_ID: u8 = 1;

/// Look up a header by its binary id.
#[inline]
fn header_by_id<T>(id: u8) -> Option<&'static Header>
where
    T: Envelope,
{
    T::HEADERS.iter().find(|h| h.id == id)
}

/// Look up a header by its text name.
#[inline]
fn header_by_name<T>(name: &str) -> Option<&'static Header>
where
    T: Envelope,
{
    T::HEADERS.iter().find(|h| h.name == name)
}

/// Adapter which lets the text envelope be written straight into the outgoing
/// buffer without going through an intermediate [`String`].
///
/// [`String`]: alloc::string::String
struct Utf8Writer<'a> {
    out: &'a mut Vec<u8>,
}

impl Write for Utf8Writer<'_> {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.out.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

/// Write one integer header of a binary envelope.
///
/// The tag byte carries both the header id and how wide the value is, so a
/// reader can step over a header it does not know rather than losing its place.
#[inline]
fn write_binary_int_header(out: &mut Vec<u8>, id: u8, value: u32) {
    // NB: The narrowest class which holds the value, so a small value costs no
    // more than it has to.
    if let Ok(value) = u8::try_from(value) {
        out.push(id);
        out.push(value);
    } else if let Ok(value) = u16::try_from(value) {
        out.push(id | (1 << WIDTH_SHIFT));
        out.extend_from_slice(&value.to_le_bytes());
    } else {
        out.push(id | (2 << WIDTH_SHIFT));
        out.extend_from_slice(&value.to_le_bytes());
    }
}

/// Write one length-prefixed byte header of a binary envelope.
#[inline]
fn write_binary_bytes_header(out: &mut Vec<u8>, id: u8, bytes: &[u8]) {
    out.push(id | (3 << WIDTH_SHIFT));
    out.push(bytes.len() as u8);
    out.extend_from_slice(bytes);
}

/// Encode the fixed envelope of a message.
///
/// The envelope never depends on which format has been negotiated for bodies,
/// which is what allows both peers to read it unconditionally. `mode` decides
/// how it is spelled, see the [wire format].
///
/// [wire format]: crate::api#wire-format
// NB: Only the modules which speak the protocol have any use for envelopes.
#[inline]
pub(crate) fn encode_envelope<T>(mode: Mode, out: &mut Vec<u8>, value: &T) -> Result<(), Error>
where
    T: Envelope,
{
    match mode {
        Mode::Binary => {
            for header in T::HEADERS {
                match value.get(header.id) {
                    HeaderField::Int(0) | HeaderField::Id(None) => {
                        // NB: An absent header reads back as zero/`None`, so
                        // writing one would say nothing.
                        continue;
                    }
                    HeaderField::Int(field) => {
                        write_binary_int_header(out, header.id, field);
                    }
                    HeaderField::Id(Some(id)) => {
                        write_binary_bytes_header(out, header.id, id.as_bytes());
                    }
                }
            }

            out.push(END_OF_HEADERS);
        }
        Mode::Text => {
            let mut writer = Utf8Writer { out };

            // NB: Every header is written, zero/absent or not. This spelling is
            // for people to read, so being explicit beats being terse.
            for header in T::HEADERS {
                let result = match value.get(header.id) {
                    HeaderField::Int(field) => writeln!(writer, "{}: {field}", header.name),
                    HeaderField::Id(Some(id)) => writeln!(writer, "{}: {id}", header.name),
                    HeaderField::Id(None) => writeln!(writer, "{}:", header.name),
                };

                if result.is_err() {
                    return Err(Error::new(Message::TextWrite));
                }
            }

            // NB: The empty line is what separates the envelope from the body.
            out.push(b'\n');
        }
        _ => return Err(Error::new_unsupported_mode(mode)),
    }

    Ok(())
}

/// The maximum length of a `$content-type` MIME value, in bytes.
const MAX_CONTENT_TYPE_LEN: usize = 255;

/// Write one metadata entry in `mode`.
fn write_metadata_entry(
    mode: Mode,
    out: &mut Vec<u8>,
    name: &str,
    value: &str,
) -> Result<(), Error> {
    match mode {
        Mode::Binary => {
            out.push(name.len() as u8);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&(value.len() as u16).to_le_bytes());
            out.extend_from_slice(value.as_bytes());
            Ok(())
        }
        Mode::Text => {
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(b": ");
            out.extend_from_slice(value.as_bytes());
            out.push(b'\n');
            Ok(())
        }
        _ => Err(Error::new_unsupported_mode(mode)),
    }
}

/// Encode a [`Metadata`] block, which is the body of a negotiation, see
/// [connection metadata].
///
/// [connection metadata]: crate::api#connection-metadata
pub fn encode_metadata(mode: Mode, out: &mut Vec<u8>, metadata: &Metadata) -> Result<(), Error> {
    encode_negotiate_metadata(mode, None, Some(metadata), out)
}

/// Encode a negotiation metadata block with an optional `$content-type` MIME
/// type and optional user [`Metadata`].
pub fn encode_negotiate_metadata(
    mode: Mode,
    content_type: Option<&str>,
    metadata: Option<&Metadata>,
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    if let Some(content_type) = content_type {
        if content_type.is_empty()
            || content_type.len() > MAX_CONTENT_TYPE_LEN
            || !Metadata::is_valid_value(content_type)
        {
            return Err(Error::invalid_metadata(InvalidMetadata::InvalidContentType));
        }
    }

    if let Some(metadata) = metadata {
        metadata
            .validate()
            .map_err(|error| Error::invalid_metadata(InvalidMetadata::Core(error)))?;
    }

    if let Some(content_type) = content_type {
        write_metadata_entry(mode, out, Metadata::CONTENT_TYPE, content_type)?;
    }

    if let Some(metadata) = metadata {
        for (name, value) in metadata.iter() {
            write_metadata_entry(mode, out, name, value)?;
        }
    }

    Ok(())
}

/// Decode a user-only [`Metadata`] block from everything in `buf`.
pub fn decode_metadata(mode: Mode, buf: &[u8]) -> Result<Metadata, Error> {
    let (content_type, metadata) = decode_negotiate_metadata_inner(mode, buf, false)?;
    debug_assert!(content_type.is_none());
    Ok(metadata)
}

/// Decode a negotiation metadata block from `buf`, separating the optional
/// `$content-type` MIME type from user [`Metadata`].
pub fn decode_negotiate_metadata(
    mode: Mode,
    buf: &[u8],
) -> Result<(Option<String>, Metadata), Error> {
    decode_negotiate_metadata_inner(mode, buf, true)
}

fn decode_negotiate_metadata_inner(
    mode: Mode,
    buf: &[u8],
    allow_protocol: bool,
) -> Result<(Option<String>, Metadata), Error> {
    fn push_entry(
        content_type: &mut Option<String>,
        metadata: &mut Metadata,
        name: &[u8],
        value: &[u8],
        allow_protocol: bool,
    ) -> Result<(), Error> {
        let Ok(name) = str::from_utf8(name) else {
            return Err(Error::invalid_metadata(InvalidMetadata::InvalidUtf8));
        };

        let Ok(value) = str::from_utf8(value) else {
            return Err(Error::invalid_metadata(InvalidMetadata::InvalidUtf8));
        };

        if allow_protocol && name.starts_with('$') {
            if name != Metadata::CONTENT_TYPE {
                return Err(Error::invalid_metadata(InvalidMetadata::UnknownProtocolKey));
            }

            if content_type.is_some() {
                return Err(Error::invalid_metadata(
                    InvalidMetadata::DuplicateProtocolKey,
                ));
            }

            if value.is_empty()
                || value.len() > MAX_CONTENT_TYPE_LEN
                || !Metadata::is_valid_value(value)
            {
                return Err(Error::invalid_metadata(InvalidMetadata::InvalidContentType));
            }

            *content_type = Some(value.to_string());
            return Ok(());
        }

        metadata
            .try_insert_unique(name, value)
            .map_err(|error| Error::invalid_metadata(InvalidMetadata::Core(error)))
    }

    let max_wire_bytes = if allow_protocol {
        Metadata::MAX_BYTES
            + Metadata::CONTENT_TYPE.len()
            + MAX_CONTENT_TYPE_LEN
            + Metadata::ENTRY_OVERHEAD
    } else {
        Metadata::MAX_BYTES
    };

    if buf.len() > max_wire_bytes {
        return Err(Error::invalid_metadata(InvalidMetadata::TooLarge));
    }

    let mut content_type = None;
    let mut metadata = Metadata::new();
    let mut rest = buf;

    match mode {
        Mode::Binary => {
            while let Some((&name_len, next)) = rest.split_first() {
                let Some((name, next)) = next.split_at_checked(usize::from(name_len)) else {
                    return Err(Error::invalid_metadata(InvalidMetadata::Truncated));
                };

                let Some((value_len, next)) = next.split_first_chunk::<2>() else {
                    return Err(Error::invalid_metadata(InvalidMetadata::Truncated));
                };

                let value_len = usize::from(u16::from_le_bytes(*value_len));

                let Some((value, next)) = next.split_at_checked(value_len) else {
                    return Err(Error::invalid_metadata(InvalidMetadata::Truncated));
                };

                rest = next;
                push_entry(
                    &mut content_type,
                    &mut metadata,
                    name,
                    value,
                    allow_protocol,
                )?;
            }
        }
        Mode::Text => {
            while !rest.is_empty() {
                let Some(end) = rest.iter().position(|&b| b == b'\n') else {
                    return Err(Error::invalid_metadata(InvalidMetadata::Truncated));
                };

                let (line, next) = rest
                    .split_at_checked(end)
                    .ok_or_else(|| Error::invalid_metadata(InvalidMetadata::Truncated))?;
                rest = next
                    .strip_prefix(b"\n")
                    .ok_or_else(|| Error::invalid_metadata(InvalidMetadata::Truncated))?;

                // NB: Tolerated like it is in the envelope. A value cannot
                // contain a carriage return, so this never eats into one.
                let line = line.strip_suffix(b"\r").unwrap_or(line);

                let Some(split) = line.windows(2).position(|w| w == b": ") else {
                    return Err(Error::invalid_metadata(InvalidMetadata::Separator));
                };

                let (name, value) = line
                    .split_at_checked(split)
                    .ok_or_else(|| Error::invalid_metadata(InvalidMetadata::Separator))?;
                let value = value
                    .strip_prefix(b": ")
                    .ok_or_else(|| Error::invalid_metadata(InvalidMetadata::Separator))?;
                push_entry(
                    &mut content_type,
                    &mut metadata,
                    name,
                    value,
                    allow_protocol,
                )?;
            }
        }
        _ => return Err(Error::new_unsupported_mode(mode)),
    }

    metadata
        .validate()
        .map_err(|error| Error::invalid_metadata(InvalidMetadata::Core(error)))?;

    Ok((content_type, metadata))
}

/// Decode the fixed envelope of a message, advancing `at` past it.
///
/// A header which this build does not know about is stepped over and then
/// reported, since a peer which speaks headers we do not is a peer we cannot
/// safely act on.
pub(crate) fn decode_envelope<T>(mode: Mode, buf: &[u8], at: &mut usize) -> Result<T, Error>
where
    T: Envelope,
{
    let Some(tail) = buf.get(*at..) else {
        return Err(Error::new(Message::Overflow {
            at: *at,
            len: buf.len(),
        }));
    };

    let mut header = T::empty();
    // NB: Semantic header errors (unknown headers, type/range mismatches,
    // invalid message ids, non-numeric integer fields) are held until the
    // whole block has been walked and the `version` header has been checked,
    // so a peer speaking an older or newer protocol version always gets
    // `UnsupportedVersion` even when a header's shape changed across versions.
    let mut deferred = None;

    let consumed = match mode {
        Mode::Binary => {
            let mut rest = tail;

            loop {
                let Some((&tag, next)) = rest.split_first() else {
                    return Err(Error::new(Message::HeadersUnterminated));
                };

                rest = next;

                if tag == END_OF_HEADERS {
                    break;
                }

                let id = tag & ID_MASK;

                match tag >> WIDTH_SHIFT {
                    class @ (0..=2) => {
                        let width = match class {
                            0 => 1,
                            1 => 2,
                            _ => 4,
                        };

                        let Some((value, next)) = rest.split_at_checked(width) else {
                            return Err(Error::new(Message::HeaderTruncated { id, width }));
                        };

                        rest = next;

                        let mut bytes = [0; 4];
                        for (out, byte) in bytes.iter_mut().zip(value) {
                            *out = *byte;
                        }
                        let value = u32::from_le_bytes(bytes);

                        // NB: The tag said how wide this is, so an unknown
                        // header has already been stepped over by the time we
                        // get here.
                        if header_by_id::<T>(id).is_none() {
                            deferred.get_or_insert(Message::UnknownHeader { id });
                            continue;
                        }

                        if let Err(error) = header.set_int(id, value) {
                            if id == VERSION_ID {
                                return Err(error);
                            }
                            deferred.get_or_insert(error.message);
                        }
                    }
                    _ => {
                        let Some((&len, next)) = rest.split_first() else {
                            return Err(Error::new(Message::HeaderTruncated { id, width: 1 }));
                        };

                        let width = usize::from(len);
                        let Some((value, next)) = next.split_at_checked(width) else {
                            return Err(Error::new(Message::HeaderTruncated { id, width }));
                        };

                        rest = next;

                        let Some(found) = header_by_id::<T>(id) else {
                            deferred.get_or_insert(Message::UnknownHeader { id });
                            continue;
                        };

                        if id == VERSION_ID {
                            return Err(Error::new(Message::HeaderType { name: found.name }));
                        }

                        if !found.is_id {
                            deferred.get_or_insert(Message::HeaderType { name: found.name });
                            continue;
                        }

                        let Some(msg_id) = str::from_utf8(value).ok().and_then(MessageId::new)
                        else {
                            deferred.get_or_insert(Message::InvalidMessageId { name: found.name });
                            continue;
                        };

                        if let Err(error) = header.set_id(id, Some(msg_id)) {
                            deferred.get_or_insert(error.message);
                        }
                    }
                }
            }

            tail.len().saturating_sub(rest.len())
        }
        Mode::Text => {
            let Ok(text) = str::from_utf8(tail) else {
                return Err(Error::new(Message::TextNotUtf8));
            };

            let mut rest = text;

            loop {
                let Some((line, next)) = rest.split_once('\n') else {
                    return Err(Error::new(Message::HeadersUnterminated));
                };

                rest = next;

                // NB: Tolerated so that an envelope which has been through
                // something that insists on CRLF still reads.
                let line = line.strip_suffix('\r').unwrap_or(line);

                if line.is_empty() {
                    break;
                }

                let Some((name, value)) = line.split_once(':') else {
                    return Err(Error::new(Message::TextSeparator));
                };

                let name = name.trim();
                let value = value.trim();

                let Some(found) = header_by_name::<T>(name) else {
                    if deferred.is_none() {
                        deferred = Some(Message::UnknownHeaderName {
                            name: name.to_string(),
                        });
                    }

                    continue;
                };

                if found.is_id {
                    if value.is_empty() {
                        if let Err(error) = header.set_id(found.id, None) {
                            deferred.get_or_insert(error.message);
                        }
                    } else if let Some(msg_id) = MessageId::new(value) {
                        if let Err(error) = header.set_id(found.id, Some(msg_id)) {
                            deferred.get_or_insert(error.message);
                        }
                    } else {
                        deferred.get_or_insert(Message::InvalidMessageId { name: found.name });
                    }
                } else {
                    let Ok(value) = value.parse::<u32>() else {
                        if found.id == VERSION_ID {
                            return Err(Error::new(Message::TextField { key: found.name }));
                        }
                        deferred.get_or_insert(Message::TextField { key: found.name });
                        continue;
                    };

                    if let Err(error) = header.set_int(found.id, value) {
                        if found.id == VERSION_ID {
                            return Err(error);
                        }
                        deferred.get_or_insert(error.message);
                    }
                }
            }

            tail.len().saturating_sub(rest.len())
        }
        _ => return Err(Error::new_unsupported_mode(mode)),
    };

    // NB: Ahead of any deferred header error, since the version is what
    // explains how every other header is shaped. A peer which states a version
    // we do not have is refused outright: there is no way to know which parts
    // of what it said still mean what they used to, so acting on the parts we
    // recognize would be acting on a message we have not understood.
    let version = match header.get(VERSION_ID) {
        HeaderField::Int(version) => version,
        HeaderField::Id(_) => 0,
    };

    if version != VERSION {
        return Err(Error::new(Message::UnsupportedVersion { version }));
    }

    if let Some(kind) = deferred {
        return Err(Error::new(kind));
    }

    *at = at.checked_add(consumed).ok_or_else(|| {
        Error::new(Message::Overflow {
            at: *at,
            len: buf.len(),
        })
    })?;
    Ok(header)
}

/// Encode `value` with the given format, appending it to `out`.
macro_rules! encode_with {
    ($module:ident, $out:expr, $value:expr, $variant:ident) => {{
        musli::$module::encode($out, $value)
            .map(|_| ())
            .map_err(Error::$variant)
    }};
}

/// Decode a value with the given format from `buf` at `at`, advancing `at` past
/// what was consumed.
macro_rules! decode_with {
    ($module:ident, $tail:expr, $at:expr, $len:expr, $variant:ident) => {{
        let mut reader = SliceReader::new($tail);
        let value = musli::$module::decode(&mut reader).map_err(Error::$variant)?;
        *$at = $at
            .checked_add($tail.len().saturating_sub(reader.remaining()))
            .ok_or_else(|| {
                Error::new(Message::Overflow {
                    at: *$at,
                    len: $len,
                })
            })?;
        let _ = $len;
        Ok(value)
    }};
}

/// Test if this build of the crate has support for `format`.
///
/// Formats are gated behind features, so a peer might genuinely be unable to
/// speak a format which the other side asks for. This is what the [negotiation
/// protocol] uses to decide whether a request can be honored.
///
/// [negotiation protocol]: crate::api#negotiating-the-format
///
/// # Examples
///
/// ```
/// use musli_net::Format;
/// use musli_net::format;
///
/// // The default format is always available.
/// assert!(format::is_supported(Format::DEFAULT));
/// ```
#[inline]
#[allow(clippy::match_like_matches_macro)]
pub const fn is_supported(format: Format) -> bool {
    match format {
        Format::Packed => cfg!(feature = "format-packed"),
        Format::Storage => cfg!(feature = "format-storage"),
        Format::Wire => true,
        Format::Descriptive => cfg!(feature = "format-descriptive"),
        Format::Json => cfg!(feature = "format-json"),
    }
}

/// Iterate over every format this build of the crate supports.
///
/// # Examples
///
/// ```
/// use musli_net::Format;
/// use musli_net::format;
///
/// assert!(format::supported().any(|f| f == Format::DEFAULT));
/// ```
#[inline]
pub fn supported() -> impl Iterator<Item = Format> {
    Format::ALL.iter().copied().filter(|&f| is_supported(f))
}

/// Encode `value` with `format`, appending it to `out`.
pub fn encode<T>(format: Format, out: &mut Vec<u8>, value: &T) -> Result<(), Error>
where
    T: ?Sized + EncodeBody,
{
    match format {
        #[cfg(feature = "format-packed")]
        Format::Packed => encode_with!(packed, out, value, packed),
        #[cfg(feature = "format-storage")]
        Format::Storage => encode_with!(storage, out, value, storage),
        Format::Wire => encode_with!(wire, out, value, wire),
        #[cfg(feature = "format-descriptive")]
        Format::Descriptive => encode_with!(descriptive, out, value, descriptive),
        #[cfg(feature = "format-json")]
        Format::Json => musli::json::encode(out, value)
            .map(|_| ())
            .map_err(Error::json),
        #[allow(unreachable_patterns)]
        _ => Err(Error::unsupported(format)),
    }
}

/// Decode a value with `format` from `buf` starting at `at`, advancing `at`
/// past what was consumed.
///
/// Advancing `at` is what allows several payloads to be decoded in sequence out
/// of a single message.
pub fn decode<'de, T>(format: Format, buf: &'de [u8], at: &mut usize) -> Result<T, Error>
where
    T: DecodeBody<'de, Global>,
{
    let Some(tail) = buf.get(*at..) else {
        return Err(Error::new(Message::Overflow {
            at: *at,
            len: buf.len(),
        }));
    };

    match format {
        #[cfg(feature = "format-packed")]
        Format::Packed => decode_with!(packed, tail, at, buf.len(), packed),
        #[cfg(feature = "format-storage")]
        Format::Storage => decode_with!(storage, tail, at, buf.len(), storage),
        Format::Wire => decode_with!(wire, tail, at, buf.len(), wire),
        #[cfg(feature = "format-descriptive")]
        Format::Descriptive => decode_with!(descriptive, tail, at, buf.len(), descriptive),
        #[cfg(feature = "format-json")]
        Format::Json => {
            // NB: The borrow here is load-bearing. A `&mut &[u8]` selects
            // the parser which keeps the referenced slice up to date as it
            // parses, which is how the consumed length is recovered for a
            // format that is not read through a `Reader`. Passing the slice
            // by value selects a parser which does not write back, and the
            // position would silently never advance.
            let mut rest = tail;
            let cursor = &mut rest;
            let value = musli::json::decode(cursor).map_err(Error::json)?;
            *at = at
                .checked_add(tail.len().saturating_sub(rest.len()))
                .ok_or_else(|| {
                    Error::new(Message::Overflow {
                        at: *at,
                        len: buf.len(),
                    })
                })?;
            Ok(value)
        }
        #[allow(unreachable_patterns)]
        _ => Err(Error::unsupported(format)),
    }
}

/// An error raised when encoding or decoding a message.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Source>,
}

impl Error {
    #[inline]
    const fn new(message: Message) -> Self {
        Self {
            message,
            source: None,
        }
    }

    /// Construct an error for a socket mode an integration cannot handle.
    pub const fn new_unsupported_mode(mode: Mode) -> Self {
        Self::new(Message::UnsupportedMode { mode })
    }

    /// Test if the error is caused by a socket mode which is not supported, and
    /// if so return it.
    #[inline]
    pub fn unsupported_mode(&self) -> Option<Mode> {
        match self.message {
            Message::UnsupportedMode { mode } => Some(mode),
            _ => None,
        }
    }

    /// Construct an error indicating that the given format is not supported by
    /// this build of the crate.
    #[inline]
    pub(crate) const fn unsupported(format: Format) -> Self {
        Self::new(Message::Unsupported(format))
    }

    #[inline]
    const fn invalid_metadata(invalid: InvalidMetadata) -> Self {
        Self::new(Message::InvalidMetadata(invalid))
    }

    /// Test if the error is caused by an invalid [`Metadata`] block, see
    /// [connection metadata].
    ///
    /// [connection metadata]: crate::api#connection-metadata
    #[inline]
    pub fn is_invalid_metadata(&self) -> bool {
        matches!(self.message, Message::InvalidMetadata(..))
    }

    /// Test if the error is caused by a format which is not supported, and if
    /// so return it.
    #[inline]
    pub fn unsupported_format(&self) -> Option<Format> {
        match self.message {
            Message::Unsupported(format) => Some(format),
            _ => None,
        }
    }

    /// Test if the error is caused by a peer speaking a different version of
    /// the protocol, and if so return the version it stated.
    ///
    /// A session between peers which do not agree on this is refused before
    /// either of them has acted on anything the other said, see [the protocol
    /// version].
    ///
    /// [the protocol version]: crate::api#the-protocol-version
    #[inline]
    pub fn unsupported_version(&self) -> Option<u32> {
        match self.message {
            Message::UnsupportedVersion { version } => Some(version),
            _ => None,
        }
    }

    /// Test if the error is caused by a header this build does not know about.
    ///
    /// A peer which writes one is speaking a protocol this build has never
    /// seen, which is never something to carry on through.
    #[inline]
    pub fn is_unknown_header(&self) -> bool {
        matches!(
            self.message,
            Message::UnknownHeader { .. } | Message::UnknownHeaderName { .. }
        )
    }
}

#[derive(because::Message)]
enum Message {
    #[message("Socket mode `{mode}` is not supported")]
    UnsupportedMode { mode: Mode },
    #[message("Format `{0}` is not supported")]
    Unsupported(Format),
    #[message("Offset {at} is out of bounds for a message of {len} bytes")]
    Overflow { at: usize, len: usize },
    #[message("Failed to write text envelope")]
    TextWrite,
    #[message("Text envelope is not valid UTF-8")]
    TextNotUtf8,
    #[message("Text envelope has a line without a `:` separator")]
    TextSeparator,
    #[message("Text envelope header `{key}` is not a valid number")]
    TextField { key: &'static str },
    #[message("Envelope is missing its end of headers marker")]
    HeadersUnterminated,
    #[message("Header {id} is missing its {width} byte value")]
    HeaderTruncated { id: u8, width: usize },
    #[message("Header `{name}` cannot hold the value {value}")]
    HeaderRange { name: &'static str, value: u32 },
    #[message("Header `{name}` has the wrong value kind")]
    HeaderType { name: &'static str },
    #[message("Header `{name}` is not a valid message id")]
    InvalidMessageId { name: &'static str },
    #[message("Unknown header with id {id}")]
    UnknownHeader { id: u8 },
    #[message("Unknown header `{name}`")]
    UnknownHeaderName { name: String },
    #[message("Peer speaks protocol version {version}, this build speaks {supported}", supported = VERSION)]
    UnsupportedVersion { version: u32 },
    #[message("Invalid metadata: {0}")]
    InvalidMetadata(InvalidMetadata),
    #[message("Error in the `{format}` format")]
    Codec { format: &'static str },
}

macro_rules! sources {
    ($($(#[$meta:meta])* $variant:ident, $ctor:ident, $ty:path;)*) => {
        #[derive(Debug, because::Source)]
        enum Source {
            $($(#[$meta])* $variant($ty),)*
        }

        impl Error {
            $(
                $(#[$meta])*
                fn $ctor(error: $ty) -> Self {
                    Self {
                        message: Message::Codec { format: stringify!($ctor) },
                        source: Some(Source::$variant(error)),
                    }
                }
            )*
        }
    };
}

sources! {
    #[cfg(feature = "format-packed")]
    Packed, packed, musli::packed::Error;
    #[cfg(feature = "format-storage")]
    Storage, storage, musli::storage::Error;
    Wire, wire, musli::wire::Error;
    #[cfg(feature = "format-descriptive")]
    Descriptive, descriptive, musli::descriptive::Error;
    #[cfg(feature = "format-json")]
    Json, json, musli::json::Error;
}

#[cfg(test)]
mod tests {
    use super::*;

    use alloc::format;
    use alloc::vec::Vec;

    use musli::{Decode, Encode};

    use super::{Format, mode_accepts};
    use crate::api::{ChannelId, Mode, RequestHeader, ResponseHeader, VERSION};

    #[derive(Debug, PartialEq, Encode, Decode)]
    struct Message<'de> {
        message: &'de str,
        tick: u32,
    }

    #[cfg(feature = "format-json")]
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(Text, tag = "type")]
    enum JsonTarget {
        #[musli(Text, name = "port")]
        Port { id: u32 },
    }

    #[cfg(feature = "format-json")]
    #[derive(Debug, PartialEq, Encode, Decode)]
    #[musli(Text, tag = "type")]
    enum JsonRealtime {
        #[musli(Text, name = "rtkit")]
        Rtkit,
    }

    /// Every supported format must round-trip a value.
    #[test]
    fn round_trip() {
        for format in supported() {
            let mut buf = Vec::new();
            let expected = Message {
                message: "hello",
                tick: 42,
            };

            encode(format, &mut buf, &expected).unwrap();

            let mut at = 0;
            let actual: Message<'_> = decode(format, &buf, &mut at).unwrap();

            assert_eq!(actual, expected, "round trip failed for `{format}`");
            assert_eq!(at, buf.len(), "`{format}` did not consume the whole body");

            let id = MessageId::new("auth.Login").unwrap();
            buf.clear();
            encode(format, &mut buf, &id).unwrap();
            let mut at = 0;
            let decoded_id: MessageId = decode(format, &buf, &mut at).unwrap();
            assert_eq!(decoded_id, id);
            assert_eq!(at, buf.len());
        }
    }

    /// Several payloads must be decodable in sequence out of one buffer, which
    /// is what `RawPacket::decode` relies on.
    #[test]
    fn sequential_payloads() {
        for format in supported() {
            let mut buf = Vec::new();

            let first = Message {
                message: "first",
                tick: 1,
            };

            let second = Message {
                message: "second",
                tick: 2,
            };

            encode(format, &mut buf, &first).unwrap();
            let boundary = buf.len();
            encode(format, &mut buf, &second).unwrap();

            let mut at = 0;
            let a: Message<'_> = decode(format, &buf, &mut at).unwrap();
            assert_eq!(a, first, "first payload failed for `{format}`");
            assert_eq!(at, boundary, "`{format}` misreported the first boundary");

            let b: Message<'_> = decode(format, &buf, &mut at).unwrap();
            assert_eq!(b, second, "second payload failed for `{format}`");
            assert_eq!(at, buf.len(), "`{format}` did not consume both payloads");
        }
    }

    fn msg(s: &str) -> MessageId {
        MessageId::new(s).unwrap()
    }

    /// A body must follow the fixed envelope in the same frame, for every
    /// format, since that is the shape of every message on the wire.
    #[test]
    fn format_round_trips_and_mime_types() {
        for &format in Format::ALL {
            assert_eq!(format.name().parse::<Format>(), Ok(format));
            assert_eq!(format.to_string().parse::<Format>(), Ok(format));
            assert_eq!(Format::from_mime_type(format.mime_type()), Some(format));
        }

        for s in [
            "", " wire", "wire ", "Wire", "WIRE", "json\n", "binary", "w", "wire\0",
        ] {
            assert!(s.parse::<Format>().is_err(), "{s:?}");
        }

        assert_eq!(Format::from_mime_type("application/cbor"), None);
    }

    #[test]
    fn envelope_then_body() {
        for format in supported() {
            let header = RequestHeader {
                version: VERSION,
                serial: 7,
                id: Some(msg("Hello")),
                channel: ChannelId::from_u16(3),
                app: 0,
            };

            let mut buf = Vec::new();
            encode_envelope(Mode::DEFAULT, &mut buf, &header).unwrap();

            let expected = Message {
                message: "body",
                tick: 9,
            };

            encode(format, &mut buf, &expected).unwrap();

            let mut at = 0;
            let decoded: RequestHeader = decode_envelope(Mode::DEFAULT, &buf, &mut at).unwrap();

            assert_eq!(decoded.serial, 7);
            assert_eq!(decoded.id, Some(msg("Hello")));

            let body: Message<'_> = decode(format, &buf, &mut at).unwrap();
            assert_eq!(body, expected, "body failed for `{format}`");
            assert_eq!(at, buf.len());
        }
    }

    #[test]
    #[cfg(feature = "format-json")]
    fn json_tagged_payloads_are_sequential() {
        let first = JsonTarget::Port { id: 1 };
        let second = JsonRealtime::Rtkit;
        let mut buf = Vec::new();

        encode(Format::Json, &mut buf, &first).unwrap();
        let boundary = buf.len();
        encode(Format::Json, &mut buf, &second).unwrap();

        let mut at = 0;
        let decoded: JsonTarget = decode(Format::Json, &buf, &mut at).unwrap();
        assert_eq!(decoded, first);
        assert_eq!(at, boundary);

        let decoded: JsonRealtime = decode(Format::Json, &buf, &mut at).unwrap();
        assert_eq!(decoded, second);
        assert_eq!(at, buf.len());
    }

    #[cfg(feature = "format-json")]
    fn json_envelope_then_tagged_body(mode: Mode) {
        let header = RequestHeader {
            version: VERSION,
            serial: 7,
            id: Some(msg("Target")),
            channel: ChannelId::from_u16(3),
            app: 0,
        };

        let expected = JsonTarget::Port { id: 1 };
        let mut buf = Vec::new();

        encode_envelope(mode, &mut buf, &header).unwrap();
        let boundary = buf.len();
        encode(Format::Json, &mut buf, &expected).unwrap();

        let mut at = 0;
        let decoded: RequestHeader = decode_envelope(mode, &buf, &mut at).unwrap();
        assert_eq!(decoded.serial, header.serial, "`{mode}` lost the serial");
        assert_eq!(decoded.id, header.id, "`{mode}` lost the id");
        assert_eq!(at, boundary, "`{mode}` misreported the envelope boundary");

        let decoded: JsonTarget = decode(Format::Json, &buf, &mut at).unwrap();
        assert_eq!(decoded, expected, "`{mode}` body failed");
        assert_eq!(at, buf.len(), "`{mode}` did not consume the whole frame");
    }

    #[test]
    #[cfg(feature = "format-json")]
    fn json_binary_envelope_then_tagged_body() {
        json_envelope_then_tagged_body(Mode::Binary);
    }

    #[test]
    #[cfg(feature = "format-json")]
    fn json_text_envelope_then_tagged_body() {
        json_envelope_then_tagged_body(Mode::Text);
    }

    /// JSON must be keyed by field name, which is the point of offering it.
    #[test]
    #[cfg(feature = "format-json")]
    fn json_is_human_readable() {
        let mut buf = Vec::new();

        encode(
            Format::Json,
            &mut buf,
            &Message {
                message: "hello",
                tick: 42,
            },
        )
        .unwrap();

        assert_eq!(
            core::str::from_utf8(&buf).unwrap(),
            r#"{"message":"hello","tick":42}"#
        );
    }

    /// The application version is an ordinary header in both envelopes, so it
    /// round trips at every width and is left out of a binary one when unset.
    #[test]
    fn app_header_round_trips() {
        for app in [0, 7, 300, 70_000, u32::MAX] {
            for mode in Mode::ALL {
                let request = RequestHeader {
                    version: VERSION,
                    serial: 1,
                    id: Some(msg("Hello")),
                    channel: ChannelId::NONE,
                    app,
                };

                let mut buf = Vec::new();
                encode_envelope(*mode, &mut buf, &request).unwrap();
                let mut at = 0;
                let decoded: RequestHeader = decode_envelope(*mode, &buf, &mut at).unwrap();
                assert_eq!(decoded.app, app);
                assert_eq!(at, buf.len());

                let response = ResponseHeader {
                    version: VERSION,
                    serial: 0,
                    broadcast: Some(msg("Tick")),
                    error: 0,
                    channel: ChannelId::NONE,
                    app,
                };

                let mut buf = Vec::new();
                encode_envelope(*mode, &mut buf, &response).unwrap();
                let mut at = 0;
                let decoded: ResponseHeader = decode_envelope(*mode, &buf, &mut at).unwrap();
                assert_eq!(decoded.app, app);
                assert_eq!(at, buf.len());
            }
        }

        // NB: Request id 5 and response id 6, and absent when zero.
        let mut buf = Vec::new();

        let request = RequestHeader {
            version: VERSION,
            serial: 0,
            id: None,
            channel: ChannelId::NONE,
            app: 5,
        };

        encode_envelope(Mode::Binary, &mut buf, &request).unwrap();
        assert_eq!(buf, [0x01, VERSION as u8, 0x05, 5, 0x00]);

        buf.clear();

        let response = ResponseHeader {
            version: VERSION,
            serial: 0,
            broadcast: None,
            error: 0,
            channel: ChannelId::NONE,
            app: 0,
        };

        encode_envelope(Mode::Binary, &mut buf, &response).unwrap();
        assert_eq!(buf, [0x01, VERSION as u8, 0x00]);
    }

    /// The text envelope is what makes a frame readable by hand, so its exact
    /// shape is part of the protocol.
    #[test]
    fn text_envelope_is_http_like() {
        let mut buf = Vec::new();

        let header = RequestHeader {
            version: VERSION,
            serial: 7,
            id: Some(msg("Hello")),
            channel: ChannelId::from_u16(3),
            app: 9,
        };

        encode_envelope(Mode::Text, &mut buf, &header).unwrap();

        assert_eq!(
            core::str::from_utf8(&buf).unwrap(),
            "version: 4\nserial: 7\nid: Hello\nchannel: 3\napp: 9\n\n"
        );

        let mut buf = Vec::new();

        let header = ResponseHeader {
            version: VERSION,
            serial: 0,
            broadcast: Some(msg("auth.Tick")),
            error: 0,
            channel: ChannelId::NONE,
            app: 0,
        };

        encode_envelope(Mode::Text, &mut buf, &header).unwrap();

        assert_eq!(
            core::str::from_utf8(&buf).unwrap(),
            "version: 4\nserial: 0\nbroadcast: auth.Tick\nerror: 0\nchannel: 0\napp: 0\n\n"
        );

        let mut buf = Vec::new();

        let header = ResponseHeader {
            version: VERSION,
            serial: 1,
            broadcast: None,
            error: 0,
            channel: ChannelId::NONE,
            app: 0,
        };

        encode_envelope(Mode::Text, &mut buf, &header).unwrap();

        assert_eq!(
            core::str::from_utf8(&buf).unwrap(),
            "version: 4\nserial: 1\nbroadcast:\nerror: 0\nchannel: 0\napp: 0\n\n"
        );
    }

    /// Both envelopes must survive a round trip in either mode, and report
    /// exactly how much of the buffer they consumed.
    #[test]
    fn text_envelope_round_trip() {
        for mode in Mode::ALL.iter().copied() {
            let mut buf = Vec::new();

            let request = RequestHeader {
                version: VERSION,
                serial: 4294967295,
                id: Some(msg("auth.ExecuteAvoidanceManeuver")),
                channel: ChannelId::from_u16(65535),
                app: 0,
            };

            encode_envelope(mode, &mut buf, &request).unwrap();

            let mut at = 0;
            let decoded: RequestHeader = decode_envelope(mode, &buf, &mut at).unwrap();

            assert_eq!(decoded.serial, request.serial, "`{mode}` lost the serial");
            assert_eq!(decoded.id, request.id, "`{mode}` lost the id");
            assert_eq!(
                decoded.channel, request.channel,
                "`{mode}` lost the channel"
            );
            assert_eq!(at, buf.len(), "`{mode}` did not consume the whole envelope");

            let mut buf = Vec::new();

            let response = ResponseHeader {
                version: VERSION,
                serial: 9,
                broadcast: Some(msg("Tick")),
                error: ResponseHeader::TYPED_ERROR_MESSAGE,
                channel: ChannelId::from_u16(21),
                app: 0,
            };

            encode_envelope(mode, &mut buf, &response).unwrap();

            let mut at = 0;
            let decoded: ResponseHeader = decode_envelope(mode, &buf, &mut at).unwrap();

            assert_eq!(decoded.serial, response.serial, "`{mode}` lost the serial");
            assert_eq!(
                decoded.broadcast, response.broadcast,
                "`{mode}` lost the broadcast"
            );
            assert_eq!(decoded.error, response.error, "`{mode}` lost the error");
            assert_eq!(
                decoded.channel, response.channel,
                "`{mode}` lost the channel"
            );
            assert_eq!(at, buf.len(), "`{mode}` did not consume the whole envelope");
        }
    }

    /// A text envelope has to be followed by a body in the same frame, which is
    /// what the empty line separates it from.
    #[test]
    #[cfg(feature = "format-json")]
    fn text_envelope_then_body() {
        let mut buf = Vec::new();

        let header = RequestHeader {
            version: VERSION,
            serial: 1,
            id: Some(msg("Hello")),
            channel: ChannelId::NONE,
            app: 0,
        };

        encode_envelope(Mode::Text, &mut buf, &header).unwrap();

        let expected = Message {
            message: "hello",
            tick: 42,
        };

        encode(Format::Json, &mut buf, &expected).unwrap();

        assert_eq!(
            core::str::from_utf8(&buf).unwrap(),
            "version: 4\nserial: 1\nid: Hello\nchannel: 0\napp: 0\n\n{\"message\":\"hello\",\"tick\":42}"
        );

        let mut at = 0;
        let decoded: RequestHeader = decode_envelope(Mode::Text, &buf, &mut at).unwrap();
        assert_eq!(decoded.id, Some(msg("Hello")));

        let body: Message<'_> = decode(Format::Json, &buf, &mut at).unwrap();
        assert_eq!(body, expected);
        assert_eq!(at, buf.len());
    }

    /// Headers may arrive in any order and an absent one reads as zero/`None`,
    /// which is what lets a header be dropped from a message that has no use
    /// for it.
    #[test]
    fn text_envelope_is_order_independent() {
        // Headers in a different order, one which is absent, and CRLF line
        // endings throughout.
        let buf = b"channel: 3\r\nid: Hello\r\nversion: 4\r\n\r\n";

        let mut at = 0;
        let header: RequestHeader = decode_envelope(Mode::Text, buf, &mut at).unwrap();

        assert_eq!(header.id, Some(msg("Hello")));
        assert_eq!(header.channel, ChannelId::from_u16(3));
        assert_eq!(header.serial, 0, "an absent header reads as zero");
        assert_eq!(at, buf.len());
    }

    /// The binary envelope is a block of tagged headers so that an unknown one
    /// can be stepped over, and a header which is zero or absent is simply not
    /// written.
    #[test]
    fn binary_envelope_is_tagged() {
        let mut buf = Vec::new();

        let header = RequestHeader {
            version: VERSION,
            serial: 7,
            id: Some(msg("Hi")),
            channel: ChannelId::NONE,
            app: 0,
        };

        encode_envelope(Mode::Binary, &mut buf, &header).unwrap();

        assert_eq!(
            buf,
            [
                // `version` comes first and fits a byte.
                0x01,
                VERSION as u8, //
                // `serial` fits a byte, so it is written as one.
                0x02,
                7, //
                // `id` is class 3 (length-prefixed UTF-8 bytes).
                0xc3,
                2,
                b'H',
                b'i', //
                // `channel` and `app` are zero, so they are not written at all.
                0x00,
            ]
        );

        let mut at = 0;
        let decoded: RequestHeader = decode_envelope(Mode::Binary, &buf, &mut at).unwrap();

        assert_eq!(decoded.serial, 7);
        assert_eq!(decoded.id, Some(msg("Hi")));
        assert_eq!(decoded.channel, ChannelId::NONE);
        assert_eq!(at, buf.len());
    }

    /// A header this build does not know about has to be stepped over and then
    /// reported, in both spellings and across both integer and byte classes.
    #[test]
    fn unknown_headers_are_rejected() {
        // A two byte integer header with id 63, which nothing is ever assigned.
        let buf = [
            0x01,
            VERSION as u8,
            0x02,
            7,
            0x7f,
            0xff,
            0xff,
            0x04,
            5,
            0x00,
        ];

        let mut at = 0;
        let error = decode_envelope::<RequestHeader>(Mode::Binary, &buf, &mut at).unwrap_err();

        assert!(error.is_unknown_header(), "Unexpected error: {error}");
        assert!(
            error.to_string().contains("63"),
            "Unexpected error: {error}"
        );
        assert_eq!(at, 0, "a refused envelope must not advance the cursor");

        // A length-prefixed byte header with id 63 (class 3) carrying arbitrary
        // (even non-UTF-8) bytes must also be stepped over and reported as
        // unknown.
        let buf = [
            0x01,
            VERSION as u8,
            0xff,
            4,
            0xff,
            0xfe,
            0x00,
            0x01,
            0x04,
            5,
            0x00,
        ];

        let mut at = 0;
        let error = decode_envelope::<RequestHeader>(Mode::Binary, &buf, &mut at).unwrap_err();

        assert!(error.is_unknown_header(), "Unexpected error: {error}");
        assert!(
            error.to_string().contains("63"),
            "Unexpected error: {error}"
        );
        assert_eq!(at, 0, "a refused envelope must not advance the cursor");

        // Header id 0 with a non-zero width class is not END_OF_HEADERS and
        // must be stepped over and reported as unknown.
        let buf = [0x01, VERSION as u8, 0x40, 0x01, 0x02, 0x00];
        let mut at = 0;
        let error = decode_envelope::<RequestHeader>(Mode::Binary, &buf, &mut at).unwrap_err();
        assert!(error.is_unknown_header(), "Unexpected error: {error}");
        assert_eq!(at, 0);

        let buf = b"version: 4\nserial: 7\nfuture: whatever\nid: Hello\n\n";

        let mut at = 0;
        let error = decode_envelope::<RequestHeader>(Mode::Text, buf, &mut at).unwrap_err();

        assert!(error.is_unknown_header(), "Unexpected error: {error}");

        assert!(
            error.to_string().contains("future"),
            "The error has to name the header: {error}"
        );

        assert_eq!(at, 0, "a refused envelope must not advance the cursor");
    }

    /// A malformed binary envelope has to be reported rather than read as
    /// something else.
    #[test]
    fn binary_envelope_rejects_malformed_input() {
        // No end of headers marker.
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(Mode::Binary, &[0x01, VERSION as u8], &mut at)
                .is_err()
        );

        // An integer header whose value is cut short.
        let mut at = 0;
        assert!(decode_envelope::<RequestHeader>(Mode::Binary, &[0x42, 1], &mut at).is_err());

        // A byte header whose length or payload is cut short.
        let mut at = 0;
        assert!(decode_envelope::<RequestHeader>(Mode::Binary, &[0xc3], &mut at).is_err());
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(Mode::Binary, &[0xc3, 3, b'H', b'i'], &mut at)
                .is_err()
        );

        // Byte class sent for an integer header (`serial`, id 2).
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(
                Mode::Binary,
                &[0x01, VERSION as u8, 0xc2, 1, b'1', 0x00],
                &mut at
            )
            .is_err()
        );

        // Integer class sent for a `MessageId` header (`id`, id 3).
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(
                Mode::Binary,
                &[0x01, VERSION as u8, 0x03, 1, 0x00],
                &mut at
            )
            .is_err()
        );

        // Invalid `MessageId` bytes (empty or containing whitespace).
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(
                Mode::Binary,
                &[0x01, VERSION as u8, 0xc3, 0, 0x00],
                &mut at
            )
            .is_err()
        );
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(
                Mode::Binary,
                &[0x01, VERSION as u8, 0xc3, 3, b'a', b' ', b'b', 0x00],
                &mut at
            )
            .is_err()
        );

        // A value which does not fit the header it is written to: `error`
        // holds a `u8`, and this writes 256 into it.
        let mut at = 0;
        assert!(
            decode_envelope::<ResponseHeader>(
                Mode::Binary,
                &[0x01, VERSION as u8, 0x44, 0, 1, 0x00],
                &mut at
            )
            .is_err()
        );
    }

    /// A malformed text envelope has to be reported rather than silently read
    /// as something else.
    #[test]
    fn text_envelope_rejects_malformed_input() {
        // No empty line, so the envelope never ends.
        let mut at = 0;
        assert!(decode_envelope::<RequestHeader>(Mode::Text, b"version: 4\n", &mut at).is_err());

        // A value which does not fit the header it is written to.
        let mut at = 0;
        assert!(
            decode_envelope::<ResponseHeader>(Mode::Text, b"version: 4\nerror: 256\n\n", &mut at)
                .is_err()
        );

        // A line which is not a field.
        let mut at = 0;
        assert!(decode_envelope::<RequestHeader>(Mode::Text, b"id Hello\n\n", &mut at).is_err());

        // An integer field whose value is not a number.
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(Mode::Text, b"version: 4\nserial: none\n\n", &mut at)
                .is_err()
        );

        // A `MessageId` field whose value has invalid characters.
        let mut at = 0;
        assert!(
            decode_envelope::<RequestHeader>(Mode::Text, b"version: 4\nid: bad id\n\n", &mut at)
                .is_err()
        );

        // Not text at all.
        let mut at = 0;
        assert!(decode_envelope::<RequestHeader>(Mode::Text, &[0xff, 0xfe], &mut at).is_err());
    }

    /// A peer speaking a version this build does not have is refused, which is
    /// what keeps a session between mismatched peers from getting started.
    #[test]
    fn an_unsupported_version_is_refused() {
        // A well formed envelope which states a version from the future.
        let buf = [0x01, VERSION as u8 + 1, 0x02, 7, 0x00];

        let mut at = 0;
        let error = decode_envelope::<RequestHeader>(Mode::Binary, &buf, &mut at).unwrap_err();

        assert_eq!(error.unsupported_version(), Some(VERSION + 1));
        assert_eq!(at, 0, "a refused envelope must not advance the cursor");

        let buf = alloc::format!("version: {}\nserial: 7\n\n", VERSION + 1);

        let mut at = 0;
        let error =
            decode_envelope::<RequestHeader>(Mode::Text, buf.as_bytes(), &mut at).unwrap_err();

        assert_eq!(error.unsupported_version(), Some(VERSION + 1));
        assert_eq!(at, 0, "a refused envelope must not advance the cursor");
    }

    /// An envelope which states no version at all is refused too, since a peer
    /// which does not say what it speaks has not been understood either.
    #[test]
    fn an_unstated_version_is_refused() {
        for (mode, buf) in [
            (Mode::Binary, &[0x02, 7, 0x00][..]),
            (Mode::Text, &b"serial: 7\n\n"[..]),
        ] {
            let mut at = 0;
            let error = decode_envelope::<RequestHeader>(mode, buf, &mut at).unwrap_err();

            assert_eq!(
                error.unsupported_version(),
                Some(0),
                "`{mode}` accepted an envelope which states no version"
            );
        }
    }

    /// The version is what explains which headers may appear and how they are
    /// shaped, so a version which does not match is reported ahead of unknown
    /// headers or changed header types/ranges (such as v3 integer ids).
    #[test]
    fn the_version_is_reported_before_an_unknown_header() {
        // Both wrong at once: a version from the future, and a header from it.
        let buf = [0x01, VERSION as u8 + 1, 0x7f, 0xff, 0xff, 0x00];

        let mut at = 0;
        let error = decode_envelope::<RequestHeader>(Mode::Binary, &buf, &mut at).unwrap_err();

        assert_eq!(error.unsupported_version(), Some(VERSION + 1));

        assert!(
            !error.is_unknown_header(),
            "The version explains the header, so it is the more useful error"
        );

        // v3 binary SERVER_HELLO sent `broadcast` as a 2-byte integer.
        let v3_hello = [0x01, 3, 0x43, 0x03, 0x80, 0x00];
        let mut at = 0;
        let error =
            decode_envelope::<ResponseHeader>(Mode::Binary, &v3_hello, &mut at).unwrap_err();
        assert_eq!(error.unsupported_version(), Some(3));
        assert_eq!(at, 0);

        // v3 binary NEGOTIATE sent `id` as a 2-byte integer.
        let v3_negotiate = [0x01, 3, 0x02, 1, 0x43, 0x04, 0x80, 0x04, 3, 0x00];
        let mut at = 0;
        let error =
            decode_envelope::<RequestHeader>(Mode::Binary, &v3_negotiate, &mut at).unwrap_err();
        assert_eq!(error.unsupported_version(), Some(3));
        assert_eq!(at, 0);

        // v3 text error response sent `error: 32769` (exceeds v4 `u8`).
        let v3_text_error = b"version: 3\nserial: 1\nbroadcast: 0\nerror: 32769\nformat: 5\n\n";
        let mut at = 0;
        let error =
            decode_envelope::<ResponseHeader>(Mode::Text, v3_text_error, &mut at).unwrap_err();
        assert_eq!(error.unsupported_version(), Some(3));
        assert_eq!(at, 0);
    }

    /// A `MessageId` containing `:` must round-trip cleanly in text envelopes.
    #[test]
    fn text_envelope_colon_in_message_id() {
        for raw_id in ["ns:v1:Hello", ":Leading", "a/b:c.d_e-f"] {
            let id = msg(raw_id);
            let header = RequestHeader {
                version: VERSION,
                serial: 1,
                id: Some(id),
                channel: ChannelId::NONE,
                app: 0,
            };

            let mut buf = Vec::new();
            encode_envelope(Mode::Text, &mut buf, &header).unwrap();

            let mut at = 0;
            let decoded: RequestHeader = decode_envelope(Mode::Text, &buf, &mut at).unwrap();
            assert_eq!(decoded.id, Some(id));
            assert_eq!(at, buf.len());
        }
    }

    /// Only a human readable format can be carried in a text frame, since the
    /// whole frame has to be valid UTF-8.
    #[test]
    fn text_mode_only_accepts_human_readable_formats() {
        for format in Format::ALL.iter().copied() {
            assert!(
                mode_accepts(Mode::Binary, format),
                "`{format}` must fit a binary frame"
            );

            assert_eq!(
                mode_accepts(Mode::Text, format),
                format.is_human_readable(),
                "`{format}` is accepted by `text` exactly when it is human readable"
            );
        }
    }

    /// A format the crate was not built with must fail cleanly rather than
    /// misbehaving.
    #[test]
    fn unsupported_is_reported() {
        for format in Format::ALL.iter().copied() {
            if is_supported(format) {
                continue;
            }

            let mut buf = Vec::new();
            let error = encode(format, &mut buf, &1u32).unwrap_err();
            assert_eq!(error.unsupported_format(), Some(format));
        }
    }

    fn sample_metadata() -> Metadata {
        let mut metadata = Metadata::new();
        metadata.insert("watchword-session", "abc: def");
        metadata.insert("a.b_c-9", "");
        metadata.insert("unicode", " ünïcödé ");
        metadata
    }

    /// Metadata round-trips in both modes, after an envelope, and keeps its
    /// order.
    #[test]
    fn metadata_round_trips() {
        for &mode in Mode::ALL {
            let metadata = sample_metadata();
            let header = RequestHeader {
                version: VERSION,
                serial: 1,
                id: Some(MessageId::NEGOTIATE),
                channel: ChannelId::NONE,
                app: 0,
            };

            let mut buf = Vec::new();
            encode_envelope(mode, &mut buf, &header).unwrap();
            encode_negotiate_metadata(
                mode,
                Some(Format::Json.mime_type()),
                Some(&metadata),
                &mut buf,
            )
            .unwrap();

            let mut at = 0;
            assert_eq!(
                decode_envelope::<RequestHeader>(mode, &buf, &mut at).unwrap(),
                header
            );
            let (content_type, decoded) = decode_negotiate_metadata(mode, &buf[at..]).unwrap();

            assert_eq!(content_type.as_deref(), Some(Format::Json.mime_type()));
            assert_eq!(decoded, metadata, "{mode}");
            assert_eq!(decoded.get("watchword-session"), Some("abc: def"));
            assert_eq!(
                decoded.iter().map(|(n, _)| n).collect::<Vec<_>>(),
                ["watchword-session", "a.b_c-9", "unicode"]
            );

            // Unknown protocol keys and duplicate `$content-type` must fail.
            let mut bad = Vec::new();
            write_metadata_entry(mode, &mut bad, "$unknown", "x").unwrap();
            assert!(decode_negotiate_metadata(mode, &bad).is_err());

            let mut dup = Vec::new();
            write_metadata_entry(mode, &mut dup, Metadata::CONTENT_TYPE, "application/json")
                .unwrap();
            write_metadata_entry(mode, &mut dup, Metadata::CONTENT_TYPE, "application/json")
                .unwrap();
            assert!(decode_negotiate_metadata(mode, &dup).is_err());

            // NB: No body is valid and states nothing.
            assert!(decode_metadata(mode, &[]).unwrap().is_empty());
            assert_eq!(
                decode_negotiate_metadata(mode, &[]).unwrap(),
                (None, Metadata::new())
            );
        }
    }

    #[test]
    fn metadata_spelling() {
        let mut metadata = Metadata::new();
        metadata.insert("k", "v1");

        let mut buf = Vec::new();
        encode_metadata(Mode::Text, &mut buf, &metadata).unwrap();
        assert_eq!(buf, b"k: v1\n");

        let mut buf = Vec::new();
        encode_metadata(Mode::Binary, &mut buf, &metadata).unwrap();
        assert_eq!(buf, b"\x01k\x02\x00v1");

        let decoded = decode_metadata(Mode::Text, b"k: v1\r\nother: x\n").unwrap();
        assert_eq!(decoded.get("k"), Some("v1"));
        assert_eq!(decoded.get("other"), Some("x"));
    }

    /// Invalid inserts are remembered and fail encoding.
    #[test]
    fn metadata_rejects_invalid_inserts() {
        let cases: [(&str, &str, &str); 6] = [
            ("", "v", "a name"),
            ("Upper", "v", "a name"),
            ("has space", "v", "a name"),
            ("k", "line\nbreak", "a value"),
            ("k", "tab\there", "a value"),
            ("k", "nul\0", "a value"),
        ];

        for (name, value, expected) in cases {
            let mut metadata = Metadata::new();
            metadata.insert(name, value);
            assert!(metadata.is_empty());
            let err = metadata.validate().unwrap_err();
            assert!(err.to_string().contains(expected), "{name:?}: {err}");

            for &mode in Mode::ALL {
                let error = encode_metadata(mode, &mut Vec::new(), &metadata).unwrap_err();
                assert!(error.is_invalid_metadata());
            }
            assert!(!metadata.is_valid());
            metadata.clear();
            assert!(metadata.is_valid());
        }

        let long = "a".repeat(256);
        let mut metadata = Metadata::new();
        metadata.insert(&long, "v");
        assert!(metadata.validate().is_err());

        let mut metadata = Metadata::new();
        metadata.insert(&long[..255], "v");
        assert_eq!(metadata.validate(), Ok(()));

        let mut metadata = Metadata::new();
        metadata.insert("k", &"v".repeat(65536));
        assert!(metadata.validate().is_err());

        // NB: An invalid insert spoils the block even after valid ones.
        let mut metadata = Metadata::new();
        metadata.insert("ok", "v");
        metadata.insert("NOT", "v");
        assert_eq!(metadata.len(), 1);
        assert!(metadata.validate().is_err());
    }

    #[test]
    fn metadata_limits_on_encode() {
        let mut metadata = Metadata::new();

        for n in 0..64 {
            metadata.insert(&format!("k{n}"), "v");
        }

        assert_eq!(metadata.validate(), Ok(()));
        metadata.insert("k64", "v");
        assert!(
            metadata
                .validate()
                .unwrap_err()
                .to_string()
                .contains("entries")
        );

        let mut metadata = Metadata::new();
        // NB: Exactly at the limit, counting three bytes per entry.
        metadata.insert("k", &"v".repeat(Metadata::MAX_BYTES - 4));
        assert_eq!(metadata.validate(), Ok(()));
        metadata.insert("k", &"v".repeat(Metadata::MAX_BYTES - 3));
        assert!(
            metadata
                .validate()
                .unwrap_err()
                .to_string()
                .contains("larger")
        );
    }

    fn binary_entry(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
        out.push(name.len() as u8);
        out.extend_from_slice(name);
        out.extend_from_slice(&(value.len() as u16).to_le_bytes());
        out.extend_from_slice(value);
    }

    fn decode_error(mode: Mode, buf: &[u8]) -> String {
        let error = decode_metadata(mode, buf).unwrap_err();
        assert!(error.is_invalid_metadata(), "{error}");
        error.to_string()
    }

    /// Every way a block read off the wire can be invalid.
    #[test]
    fn metadata_rejects_invalid_blocks() {
        let truncated = InvalidMetadata::Truncated.to_string();

        // Bad name.
        assert!(decode_error(Mode::Text, b"Bad: v\n").contains("a name"));
        assert!(decode_error(Mode::Text, b": v\n").contains("a name"));
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"", b"v");
        assert!(decode_error(Mode::Binary, &buf).contains("a name"));
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"a:b", b"v");
        assert!(decode_error(Mode::Binary, &buf).contains("a name"));

        // Control character or invalid UTF-8 in a value.
        assert!(decode_error(Mode::Text, b"k: a\x07b\n").contains("a value"));
        assert!(decode_error(Mode::Text, b"k: a\rb\n").contains("a value"));
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"k", b"a\nb");
        assert!(decode_error(Mode::Binary, &buf).contains("a value"));
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"k", b"\xff");
        assert!(decode_error(Mode::Binary, &buf).contains("a value"));

        // Duplicate name.
        assert!(decode_error(Mode::Text, b"k: 1\nk: 2\n").contains("more than once"));
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"k", b"1");
        binary_entry(&mut buf, b"k", b"2");
        assert!(decode_error(Mode::Binary, &buf).contains("more than once"));

        // Too many entries.
        let mut text = Vec::new();
        let mut binary = Vec::new();

        for n in 0..65 {
            text.extend_from_slice(format!("k{n}: v\n").as_bytes());
            binary_entry(&mut binary, format!("k{n}").as_bytes(), b"v");
        }

        assert!(decode_error(Mode::Text, &text).contains("entries"));
        assert!(decode_error(Mode::Binary, &binary).contains("entries"));

        // Oversized block.
        let big = "v".repeat(Metadata::MAX_BYTES);
        assert!(decode_error(Mode::Text, format!("k: {big}\n").as_bytes()).contains("larger"));
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"k", big.as_bytes());
        assert!(decode_error(Mode::Binary, &buf).contains("larger"));

        // Truncated binary entry, at every point inside it.
        let mut buf = Vec::new();
        binary_entry(&mut buf, b"key", b"value");

        for len in 1..buf.len() {
            assert!(
                decode_error(Mode::Binary, &buf[..len]).contains(&truncated),
                "{len}"
            );
        }

        // Unterminated or unseparated text line.
        assert!(decode_error(Mode::Text, b"k: v").contains(&truncated));
        assert!(decode_error(Mode::Text, b"k:v\n").contains("separator"));
        assert!(decode_error(Mode::Text, b"\n").contains("separator"));
    }
}
