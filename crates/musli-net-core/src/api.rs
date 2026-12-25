use core::borrow::Borrow;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::num::NonZeroU8;
use core::str::FromStr;
use core::sync::atomic::{AtomicU16, Ordering};

#[cfg(doc)]
use crate::define;

#[cfg(feature = "alloc")]
use musli_core::alloc::Global;
use musli_core::de::{Decoder, UnsizedVisitor};
use musli_core::en::Encoder;
use musli_core::mode::{Binary, Text};
use musli_core::{Allocator, Context, Decode, Encode};

/// The version of the wire protocol this build speaks.
///
/// It is stated by every envelope and checked by every peer, see [the protocol
/// version]. A peer which states anything else is refused, since there is no
/// way to know which parts of what it said still mean what they used to.
///
/// [the protocol version]: crate#the-protocol-version
///
/// # History
///
/// * `4` - named [`MessageId`] headers carried as length-prefixed UTF-8 in
///   binary envelopes and verbatim in text envelopes, and numeric response
///   error codes.
/// * `3` - a [`MessageId::NEGOTIATE`] request may carry [connection metadata].
/// * `2` - a request may fail with a typed error, see [error responses], and
///   the handshake carries an [application version].
/// * `1` - the first versioned protocol.
///
/// [error responses]: crate#error-responses
/// [application version]: crate#application-versions
/// [connection metadata]: crate#connection-metadata
///
/// # Examples
///
/// ```
/// use musli_net_core::VERSION;
///
/// assert_eq!(VERSION, 4);
/// ```
pub const VERSION: u32 = 4;

/// The serialization format used for message bodies.
///
/// The format is negotiated per connection, see the [negotiation protocol] for the
/// details of how. Message *headers* are never affected by this and always use
/// a fixed envelope, which is what makes negotiation possible in the first
/// place.
///
/// The variants are ordered from least to most capable. Each capability that is
/// dropped makes the encoding more compact:
///
/// | | `reorder` | `missing` | `unknown` | `self` |
/// |-|-|-|-|-|
/// | [`Packed`] | ✗ | ✗ | ✗ | ✗ |
/// | [`Storage`] | ✔ | ✔ | ✗ | ✗ |
/// | [`Wire`] | ✔ | ✔ | ✔ | ✗ |
/// | [`Descriptive`] | ✔ | ✔ | ✔ | ✔ |
/// | [`Json`] | ✔ | ✔ | ✔ | ✔ |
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
/// [negotiation protocol]: crate#negotiating-the-format
/// [`Packed`]: Format::Packed
/// [`Storage`]: Format::Storage
/// [`Wire`]: Format::Wire
/// [`Descriptive`]: Format::Descriptive
/// [`Json`]: Format::Json
///
/// # Examples
///
/// ```
/// use musli_net_core::Format;
///
/// assert_eq!(Format::default(), Format::Wire);
/// assert!(Format::Wire.is_upgrade_safe());
/// assert!(!Format::Storage.is_upgrade_safe());
/// assert!(Format::Json.is_human_readable());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Format {
    /// The `musli::packed` format.
    ///
    /// The most compact format, but it requires that both peers use exactly the
    /// same model. Suitable when client and server are deployed together.
    Packed,
    /// The `musli::storage` format.
    ///
    /// Tolerates missing fields, but cannot skip fields it does not know about.
    Storage,
    /// The `musli::wire` format.
    ///
    /// Fully upgrade safe, so peers built against different versions of the
    /// model can talk to each other. This is the default.
    Wire,
    /// The `musli::descriptive` format.
    ///
    /// Fully upgrade safe and self-descriptive, at the cost of a larger
    /// payload.
    Descriptive,
    /// The `musli::json` format.
    ///
    /// Human readable, which is useful when the traffic has to be inspected by
    /// hand. Encoded using the [`Text`] mode so that fields are keyed by name.
    ///
    /// [`Text`]: musli_core::mode::Text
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
    /// use musli_net_core::Format;
    ///
    /// assert_eq!(Format::DEFAULT, Format::Wire);
    /// ```
    pub const DEFAULT: Self = Self::Wire;

    /// Every format in order of increasing capability.
    ///
    /// Note that a runtime build may only support a subset of these formats.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Format;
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

    /// Get the stable identifier used for this format on the wire.
    ///
    /// Zero is never used, so it is available to indicate an absent format.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Format;
    ///
    /// assert_eq!(Format::Wire.to_u8(), 3);
    /// assert_eq!(Format::from_u8(3), Some(Format::Wire));
    /// ```
    #[inline]
    pub const fn to_u8(self) -> u8 {
        match self {
            Format::Packed => 1,
            Format::Storage => 2,
            Format::Wire => 3,
            Format::Descriptive => 4,
            Format::Json => 5,
        }
    }

    /// Construct a format from the stable identifier used on the wire.
    ///
    /// Returns `None` if the identifier is not known, which is how a peer
    /// built against an older version of this crate reports a format it has
    /// never heard of.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Format;
    ///
    /// assert_eq!(Format::from_u8(1), Some(Format::Packed));
    /// assert_eq!(Format::from_u8(0), None);
    /// assert_eq!(Format::from_u8(200), None);
    /// ```
    #[inline]
    pub const fn from_u8(id: u8) -> Option<Self> {
        match id {
            1 => Some(Format::Packed),
            2 => Some(Format::Storage),
            3 => Some(Format::Wire),
            4 => Some(Format::Descriptive),
            5 => Some(Format::Json),
            _ => None,
        }
    }

    /// The name of the format.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Format;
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

    /// Test if the format can skip over unknown fields, making it fully upgrade
    /// safe.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Format;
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
    /// use musli_net_core::Format;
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
    /// use musli_net_core::Format;
    ///
    /// assert!(Format::Json.is_human_readable());
    /// assert!(!Format::Wire.is_human_readable());
    /// ```
    #[inline]
    pub const fn is_human_readable(self) -> bool {
        matches!(self, Format::Json)
    }
}

impl Default for Format {
    /// Construct the default format, which is [`Format::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Format;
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
/// use musli_net_core::Format;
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
    /// use musli_net_core::Format;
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

/// How a socket frames the messages it carries.
///
/// This picks between the two shapes a message can have on the wire. It is
/// orthogonal to the [`Format`] which bodies are encoded with, except that
/// [`Mode::Text`] requires a human readable one, see the [text envelope].
///
/// [text envelope]: crate#the-text-envelope
///
/// # Examples
///
/// ```
/// use musli_net_core::Mode;
///
/// assert_eq!(Mode::default(), Mode::Binary);
/// assert!(Mode::Text.is_text());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Mode {
    /// Messages are binary frames whose envelope is a block of tagged
    /// headers, see the [binary envelope].
    ///
    /// This is the compact representation and the default.
    ///
    /// [binary envelope]: crate#the-binary-envelope
    Binary,
    /// Messages are text frames whose envelope is a block of
    /// `<key>: <value>` lines.
    ///
    /// The whole frame is human readable, which is what makes it possible to
    /// read the traffic in a browser inspector or a proxy. Since the body is
    /// part of that frame it has to be human readable too, so this requires a
    /// [`Format`] for which [`Format::is_human_readable`] holds.
    Text,
}

impl Mode {
    /// The default mode, which is [`Mode::Binary`].
    ///
    /// This is used by a client which has not picked a mode, and by a server
    /// for a connection which has not negotiated one.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Mode;
    ///
    /// assert_eq!(Mode::DEFAULT, Mode::Binary);
    /// ```
    pub const DEFAULT: Self = Self::Binary;

    /// Every mode a socket can run in.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Mode;
    ///
    /// assert!(Mode::ALL.contains(&Mode::Text));
    /// ```
    pub const ALL: &'static [Mode] = &[Mode::Binary, Mode::Text];

    /// The name of the mode.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Mode;
    ///
    /// assert_eq!(Mode::Text.name(), "text");
    /// ```
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Mode::Binary => "binary",
            Mode::Text => "text",
        }
    }

    /// Test if the mode uses text frames.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Mode;
    ///
    /// assert!(Mode::Text.is_text());
    /// assert!(!Mode::Binary.is_text());
    /// ```
    #[inline]
    pub const fn is_text(self) -> bool {
        matches!(self, Mode::Text)
    }

    /// Test if `format` can be used for message bodies in this mode.
    ///
    /// A text frame has to be valid UTF-8 in its entirety, so a mode which
    /// uses them can only carry bodies which are human readable.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::{Format, Mode};
    ///
    /// assert!(Mode::Binary.accepts(Format::Wire));
    /// assert!(Mode::Text.accepts(Format::Json));
    /// assert!(!Mode::Text.accepts(Format::Wire));
    /// ```
    #[inline]
    pub const fn accepts(self, format: Format) -> bool {
        match self {
            Mode::Binary => true,
            Mode::Text => format.is_human_readable(),
        }
    }

    /// A dense index for the mode, so that it can be kept in an atomic.
    ///
    /// This is not a wire representation, the frame type is what carries the
    /// mode between peers.
    #[inline]
    pub const fn to_index(self) -> u8 {
        match self {
            Mode::Binary => 0,
            Mode::Text => 1,
        }
    }

    /// Recover a mode from [`Mode::to_index`].
    #[inline]
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Mode::Binary),
            1 => Some(Mode::Text),
            _ => None,
        }
    }
}

impl Default for Mode {
    /// Construct the default mode, which is [`Mode::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Mode;
    ///
    /// assert_eq!(Mode::default(), Mode::Binary);
    /// ```
    #[inline]
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Mode {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error returned when parsing a [`Mode`] from a string which is not the
/// [`name`] of any mode.
///
/// [`name`]: Mode::name
///
/// # Examples
///
/// ```
/// use musli_net_core::Mode;
///
/// let error = "both".parse::<Mode>().unwrap_err();
/// assert_eq!(error.to_string(), "unknown mode, expected one of: binary, text");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseModeError {
    _private: (),
}

impl fmt::Display for ParseModeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown mode, expected one of: binary, text")
    }
}

impl core::error::Error for ParseModeError {}

impl FromStr for Mode {
    type Err = ParseModeError;

    /// Parse a mode from exactly what its [`Display`] implementation and
    /// [`Mode::name`] produce.
    ///
    /// Matching is case sensitive and does not trim whitespace.
    ///
    /// [`Display`]: fmt::Display
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::Mode;
    ///
    /// assert_eq!("text".parse::<Mode>(), Ok(Mode::Text));
    /// assert!("Text".parse::<Mode>().is_err());
    ///
    /// for mode in Mode::ALL {
    ///     assert_eq!(mode.to_string().parse::<Mode>(), Ok(*mode));
    /// }
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for &mode in Self::ALL {
            if mode.name() == s {
                return Ok(mode);
            }
        }

        Err(ParseModeError { _private: () })
    }
}

/// Types which can be encoded in every mode that this crate supports.
///
/// This is a blanket trait covering [`Encode`] in both the [`Binary`] and
/// [`Text`] modes, which is what allows a message body to be encoded with any
/// [`Format`] including [`Format::Json`].
///
/// Deriving [`Encode`] implements every mode, so this is implemented
/// automatically unless the type has been restricted to a specific mode.
pub trait EncodeBody
where
    Self: Encode<Binary> + Encode<Text>,
{
}

impl<T> EncodeBody for T where T: ?Sized + Encode<Binary> + Encode<Text> {}

/// Types which can be decoded in every mode that this crate supports.
///
/// This is a blanket trait covering [`Decode`] in both the [`Binary`] and
/// [`Text`] modes, which is what allows a message body to be decoded with any
/// [`Format`] including [`Format::Json`].
///
/// Deriving [`Decode`] implements every mode and allocator, so this is
/// implemented automatically unless the type has been restricted to a specific
/// mode or allocator.
///
/// With the `alloc` feature enabled the allocator defaults to [`Global`], so
/// the bound can be written as `DecodeBody<'de>`. Without `alloc`, specify the
/// allocator explicitly as `DecodeBody<'de, A>`.
#[cfg(feature = "alloc")]
pub trait DecodeBody<'de, A = Global>
where
    Self: Decode<'de, Binary, A> + Decode<'de, Text, A>,
    A: Allocator,
{
}

/// Types which can be decoded in every mode that this crate supports.
///
/// This is a blanket trait covering [`Decode`] in both the [`Binary`] and
/// [`Text`] modes, which is what allows a message body to be decoded with any
/// [`Format`] including [`Format::Json`].
///
/// Deriving [`Decode`] implements every mode and allocator, so this is
/// implemented automatically unless the type has been restricted to a specific
/// mode or allocator.
///
/// With the `alloc` feature enabled the allocator defaults to `Global`.
#[cfg(not(feature = "alloc"))]
pub trait DecodeBody<'de, A>
where
    Self: Decode<'de, Binary, A> + Decode<'de, Text, A>,
    A: Allocator,
{
}

impl<'de, T, A> DecodeBody<'de, A> for T
where
    T: Decode<'de, Binary, A> + Decode<'de, Text, A>,
    A: Allocator,
{
}

/// A trait for constructing identifiers.
///
/// This is implemented by the `Request` and `Event` enums generated by
/// [`define!`], and can also be implemented by composed handler id types such
/// as [`ws::Either`].
///
/// [`ws::Either`]: <https://docs.rs/musli-net/latest/musli_net/ws/enum.Either.html>
pub trait Id
where
    Self: 'static + Send + Sized + fmt::Debug,
{
    /// The message ids this type knows.
    ///
    /// For a `Request` enum generated by [`define!`] these are the ids of its
    /// endpoints, and for an `Event` enum those of its broadcasts, in both
    /// cases along with those of every list it [includes]. An id outside of
    /// this set is what [`Id::from_id`] constructs an unknown identifier for.
    ///
    /// [includes]: define#including-other-lists
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_core::{Decode, Encode};
    /// use musli_net_core::Id;
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct HelloRequest;
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct TickEvent;
    ///
    /// musli_net_core::define! {
    ///     pub type Hello;
    ///
    ///     impl Endpoint for Hello {
    ///         impl Request for HelloRequest;
    ///         type Response<'de> = ();
    ///     }
    ///
    ///     pub type Tick;
    ///
    ///     impl Broadcast for Tick {
    ///         impl Event for TickEvent;
    ///     }
    /// }
    ///
    /// assert!(Request::IDS.contains(Hello::ID));
    /// assert!(!Request::IDS.contains(Tick::ID));
    /// assert!(Event::IDS.contains(Tick::ID));
    /// ```
    const IDS: IdSet;

    /// Get the raw message identifier for this type.
    fn id(&self) -> MessageId;

    /// Construct an identifier from a raw message identifier.
    ///
    /// An id which is not in [`Id::IDS`] constructs an unknown identifier,
    /// such as the `Unknown` variant of a `Request` enum generated by
    /// [`define!`].
    fn from_id(id: MessageId) -> Self;

    /// Construct an identifier from a raw message identifier, or `None` if
    /// the id is not in [`Id::IDS`].
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_core::{Decode, Encode};
    /// use musli_net_core::{Id, MessageId};
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct HelloRequest;
    ///
    /// musli_net_core::define! {
    ///     pub type Hello;
    ///
    ///     impl Endpoint for Hello {
    ///         impl Request for HelloRequest;
    ///         type Response<'de> = ();
    ///     }
    /// }
    ///
    /// assert_eq!(Request::try_from_id(Hello::ID), Some(Request::Hello));
    ///
    /// let unknown = MessageId::new("UnknownRequest").unwrap();
    /// assert_eq!(Request::try_from_id(unknown), None);
    /// assert_eq!(Request::from_id(unknown), Request::Unknown(unknown));
    /// ```
    fn try_from_id(id: MessageId) -> Option<Self>;
}

/// A set of message ids, such as the ids an [`Id`] type knows, see
/// [`Id::IDS`].
///
/// A set is built at compile time out of the ids of one [`define!`] list and
/// the sets of the lists it includes, so it is cheap to construct but looking
/// an id up in it is a linear scan. It is used to check, at compile time, that
/// two lists which share a connection never use the same id.
///
/// # Examples
///
/// Checking in a test (or a `const` item) that two lists which are never
/// included into one another, but are carried on the same connection, do not
/// share an id:
///
/// ```
/// use musli_core::{Decode, Encode};
/// use musli_net_core::Id;
///
/// mod app {
///     # use musli_core::{Decode, Encode};
///     #[derive(Encode, Decode)]
///     pub struct HelloRequest;
///
///     musli_net_core::define! {
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl Request for HelloRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// mod lib {
///     # use musli_core::{Decode, Encode};
///     #[derive(Encode, Decode)]
///     pub struct LoginRequest;
///
///     musli_net_core::define! {
///         #![musli(namespace = "auth")]
///
///         pub type Login;
///
///         impl Endpoint for Login {
///             impl Request for LoginRequest;
///             type Response<'de> = ();
///         }
///     }
/// }
///
/// const _: () = assert!(app::Request::IDS.is_disjoint(&lib::Request::IDS));
/// assert_eq!(app::Request::IDS.first_shared(&lib::Request::IDS), None);
/// ```
#[derive(Clone, Copy)]
pub struct IdSet {
    ids: &'static [MessageId],
    includes: &'static [&'static IdSet],
}

impl IdSet {
    /// The empty set.
    pub const EMPTY: Self = Self::new(&[], &[]);

    /// Construct a set of message ids from direct `ids` and `includes` sets.
    #[inline]
    pub const fn new(ids: &'static [MessageId], includes: &'static [&'static IdSet]) -> Self {
        Self { ids, includes }
    }

    /// The direct message ids declared in this set, excluding included sets.
    #[inline]
    pub const fn ids(&self) -> &'static [MessageId] {
        self.ids
    }

    /// The nested sets included into this set.
    #[inline]
    pub const fn includes(&self) -> &'static [&'static IdSet] {
        self.includes
    }

    /// The total number of message ids in this set, including all included sets.
    pub const fn len(&self) -> usize {
        let mut count = self.ids.len();
        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            count += include.len();
            includes = rest;
        }

        count
    }

    /// Call `f` for every message id in this set, including all included sets.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_core::{Decode, Encode};
    /// use musli_net_core::Id;
    ///
    /// #[derive(Encode, Decode)]
    /// pub struct HelloRequest;
    ///
    /// musli_net_core::define! {
    ///     pub type Hello;
    ///
    ///     impl Endpoint for Hello {
    ///         impl Request for HelloRequest;
    ///         type Response<'de> = ();
    ///     }
    /// }
    ///
    /// let mut seen = Vec::new();
    /// Request::IDS.for_each(|id| seen.push(Request::from_id(id)));
    /// assert_eq!(seen, [Request::Hello]);
    /// ```
    pub fn for_each(&self, mut f: impl FnMut(MessageId)) {
        fn visit(set: &IdSet, f: &mut impl FnMut(MessageId)) {
            for &id in set.ids {
                f(id);
            }

            for include in set.includes {
                visit(include, f);
            }
        }

        visit(self, &mut f);
    }

    /// Test if the set contains `id`.
    pub const fn contains(&self, id: MessageId) -> bool {
        let mut ids = self.ids;

        while let Some((candidate, rest)) = ids.split_first() {
            if candidate.eq_const(&id) {
                return true;
            }
            ids = rest;
        }

        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            if include.contains(id) {
                return true;
            }
            includes = rest;
        }

        false
    }

    /// Test if the set has no id in common with `other`.
    #[inline]
    pub const fn is_disjoint(&self, other: &IdSet) -> bool {
        self.first_shared(other).is_none()
    }

    /// Find the first id in this set which is also in `other`, if any.
    pub const fn first_shared(&self, other: &IdSet) -> Option<MessageId> {
        let mut ids = self.ids;

        while let Some((&id, rest)) = ids.split_first() {
            if other.contains(id) {
                return Some(id);
            }
            ids = rest;
        }

        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            if let Some(id) = include.first_shared(other) {
                return Some(id);
            }
            includes = rest;
        }

        None
    }

    /// Test if the set is empty.
    pub const fn is_empty(&self) -> bool {
        if !self.ids.is_empty() {
            return false;
        }

        let mut includes = self.includes;

        while let Some((include, rest)) = includes.split_first() {
            if !include.is_empty() {
                return false;
            }
            includes = rest;
        }

        true
    }
}

impl Default for IdSet {
    #[inline]
    fn default() -> Self {
        Self::EMPTY
    }
}

impl fmt::Debug for IdSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn entries(set: &IdSet, list: &mut fmt::DebugSet<'_, '_>) {
            list.entries(set.ids.iter().map(MessageId::as_str));

            for include in set.includes {
                entries(include, list);
            }
        }

        let mut list = f.debug_set();
        entries(self, &mut list);
        list.finish()
    }
}

/// A unique and opaque identifier for a channel over the websocket.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Encode, Decode)]
#[musli(crate = musli_core, transparent)]
pub struct ChannelId {
    repr: u16,
}

impl ChannelId {
    /// The channel id used for an invalid channel.
    pub const NONE: Self = Self::from_u16(0);

    /// Construct a new channel id from a raw `u16` representation.
    ///
    /// Using `0` is equivalent to [`ChannelId::NONE`]. When implementing a
    /// custom [`ChannelAllocator`] the allocator must avoid constructing
    /// identifiers with this value since it is equivalent to no channel.
    ///
    /// [`ChannelAllocator`]: https://docs.rs/musli-net/latest/musli_net/ws/trait.ChannelAllocator.html
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::ChannelId;
    /// let id = ChannelId::from_u16(0);
    /// assert_eq!(id, ChannelId::NONE);
    /// ```
    #[inline]
    pub const fn from_u16(repr: u16) -> Self {
        Self { repr }
    }

    /// Get the raw channel identifier.
    #[inline]
    pub const fn raw(&self) -> u16 {
        self.repr
    }
}

impl Default for ChannelId {
    #[inline]
    fn default() -> Self {
        Self::NONE
    }
}

impl fmt::Debug for ChannelId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.repr == 0 {
            f.write_str("NONE")
        } else {
            write!(f, "{:04x}", self.repr)
        }
    }
}

/// A [`ChannelId`] which can be shared and updated atomically.
///
/// This behaves like an atomic variable holding a [`ChannelId`], where the
/// value can be read, set, replaced, or taken. Each operation takes an
/// [`Ordering`] which is passed through to the underlying atomic.
///
/// [`Ordering`]: core::sync::atomic::Ordering
///
/// # Examples
///
/// ```
/// use core::sync::atomic::Ordering;
///
/// use musli_net_core::{AtomicChannelId, ChannelId};
///
/// let channel = AtomicChannelId::NONE;
/// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
///
/// channel.store(ChannelId::from_u16(42), Ordering::Release);
/// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(42));
///
/// assert_eq!(channel.take(Ordering::AcqRel), ChannelId::from_u16(42));
/// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
/// ```
#[repr(transparent)]
pub struct AtomicChannelId {
    repr: AtomicU16,
}

impl AtomicChannelId {
    /// An atomic channel id which contains [`ChannelId::NONE`].
    ///
    /// Since this is a constant every use of it constructs a new value, to
    /// share one it has to be bound to a `static` or a variable.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::NONE;
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
    /// ```
    #[allow(clippy::declare_interior_mutable_const)]
    pub const NONE: Self = Self::new(ChannelId::NONE);

    /// Construct a new atomic channel id containing `id`.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub const fn new(id: ChannelId) -> Self {
        Self {
            repr: AtomicU16::new(id.repr),
        }
    }

    /// Read the current channel id.
    ///
    /// `ordering` describes the memory ordering of this operation. Possible
    /// values are [`SeqCst`], [`Acquire`] and [`Relaxed`].
    ///
    /// [`SeqCst`]: Ordering::SeqCst
    /// [`Acquire`]: Ordering::Acquire
    /// [`Relaxed`]: Ordering::Relaxed
    ///
    /// # Panics
    ///
    /// Panics if `ordering` is [`Release`] or [`AcqRel`].
    ///
    /// [`Release`]: Ordering::Release
    /// [`AcqRel`]: Ordering::AcqRel
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub fn load(&self, ordering: Ordering) -> ChannelId {
        ChannelId::from_u16(self.repr.load(ordering))
    }

    /// Set the current channel id to `id`, discarding the old value.
    ///
    /// `ordering` describes the memory ordering of this operation. Possible
    /// values are [`SeqCst`], [`Release`] and [`Relaxed`].
    ///
    /// [`SeqCst`]: Ordering::SeqCst
    /// [`Release`]: Ordering::Release
    /// [`Relaxed`]: Ordering::Relaxed
    ///
    /// # Panics
    ///
    /// Panics if `ordering` is [`Acquire`] or [`AcqRel`].
    ///
    /// [`Acquire`]: Ordering::Acquire
    /// [`AcqRel`]: Ordering::AcqRel
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::NONE;
    /// channel.store(ChannelId::from_u16(1), Ordering::Release);
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub fn store(&self, id: ChannelId, ordering: Ordering) {
        self.repr.store(id.repr, ordering);
    }

    /// Replace the current channel id with `id`, returning the old value.
    ///
    /// `ordering` describes the memory ordering of this operation. All
    /// orderings are possible. Note that using [`Acquire`] makes the store part
    /// of this operation [`Relaxed`], and using [`Release`] makes the load part
    /// [`Relaxed`].
    ///
    /// [`Acquire`]: Ordering::Acquire
    /// [`Release`]: Ordering::Release
    /// [`Relaxed`]: Ordering::Relaxed
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    ///
    /// let old = channel.replace(ChannelId::from_u16(2), Ordering::AcqRel);
    /// assert_eq!(old, ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::from_u16(2));
    /// ```
    #[inline]
    pub fn replace(&self, id: ChannelId, ordering: Ordering) -> ChannelId {
        ChannelId::from_u16(self.repr.swap(id.repr, ordering))
    }

    /// Take the current channel id, leaving [`ChannelId::NONE`] in its place.
    ///
    /// `ordering` describes the memory ordering of this operation. All
    /// orderings are possible, see [`replace`] for details.
    ///
    /// [`replace`]: AtomicChannelId::replace
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    ///
    /// assert_eq!(channel.take(Ordering::AcqRel), ChannelId::from_u16(1));
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
    /// assert_eq!(channel.take(Ordering::AcqRel), ChannelId::NONE);
    /// ```
    #[inline]
    pub fn take(&self, ordering: Ordering) -> ChannelId {
        self.replace(ChannelId::NONE, ordering)
    }

    /// Consume the atomic channel id, returning the contained value.
    ///
    /// Since this takes ownership no synchronization is needed.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::new(ChannelId::from_u16(1));
    /// assert_eq!(channel.into_inner(), ChannelId::from_u16(1));
    /// ```
    #[inline]
    pub fn into_inner(self) -> ChannelId {
        ChannelId::from_u16(self.repr.into_inner())
    }
}

impl Default for AtomicChannelId {
    /// Construct an atomic channel id containing [`ChannelId::NONE`].
    ///
    /// # Examples
    ///
    /// ```
    /// use core::sync::atomic::Ordering;
    ///
    /// use musli_net_core::{AtomicChannelId, ChannelId};
    ///
    /// let channel = AtomicChannelId::default();
    /// assert_eq!(channel.load(Ordering::Acquire), ChannelId::NONE);
    /// ```
    #[inline]
    fn default() -> Self {
        Self::NONE
    }
}

impl From<ChannelId> for AtomicChannelId {
    #[inline]
    fn from(id: ChannelId) -> Self {
        Self::new(id)
    }
}

impl fmt::Debug for AtomicChannelId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.load(Ordering::Relaxed).fmt(f)
    }
}

/// A named identifier for a message.
///
/// Message identifiers are inline, zero-allocation ASCII names of 1 to
/// [`MessageId::MAX_LEN`] (31) bytes. User message identifiers consist of
/// `a-z`, `A-Z`, `0-9`, `.`, `_`, `-`, `/` and `:`. Identifiers starting with
/// `$` are reserved for protocol control messages such as
/// [`MessageId::NEGOTIATE`] and [`MessageId::SERVER_HELLO`].
///
/// # Examples
///
/// ```
/// use musli_net_core::MessageId;
///
/// let id = MessageId::new("Hello").unwrap();
/// assert_eq!(id.as_str(), "Hello");
/// assert!(id.is_user());
/// assert!(!id.is_control());
///
/// assert!(MessageId::SERVER_HELLO.is_control());
/// assert!(MessageId::new("").is_none());
/// assert!(MessageId::new("has space").is_none());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MessageId {
    // NB: Unused trailing bytes are always zero, so derived `PartialEq`/`Eq`
    // supports `match` patterns and derived `PartialOrd`/`Ord` matches
    // lexicographical `&str` ordering.
    bytes: [u8; Self::MAX_LEN],
    len: NonZeroU8,
}

impl fmt::Debug for MessageId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("MessageId").field(&self.as_str()).finish()
    }
}

impl fmt::Display for MessageId {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Hash for MessageId {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl Borrow<str> for MessageId {
    #[inline]
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for MessageId {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// The error returned when parsing a [`MessageId`] from an invalid string.
///
/// # Examples
///
/// ```
/// use musli_net_core::MessageId;
///
/// assert!("Hello".parse::<MessageId>().is_ok());
/// assert!("has space".parse::<MessageId>().is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseMessageIdError {
    _private: (),
}

impl fmt::Display for ParseMessageIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid message id")
    }
}

impl core::error::Error for ParseMessageIdError {}

impl FromStr for MessageId {
    type Err = ParseMessageIdError;

    #[inline]
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s).ok_or(ParseMessageIdError { _private: () })
    }
}

impl<M> Encode<M> for MessageId {
    const IS_BITWISE_ENCODE: bool = false;
    type Encode = Self;

    #[inline]
    fn encode<E>(&self, encoder: E) -> Result<(), E::Error>
    where
        E: Encoder<Mode = M>,
    {
        encoder.encode_string(self.as_str())
    }

    #[inline]
    fn as_encode(&self) -> &Self::Encode {
        self
    }
}

impl<'de, M, A> Decode<'de, M, A> for MessageId
where
    A: Allocator,
{
    const IS_BITWISE_DECODE: bool = false;

    #[inline]
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = A>,
    {
        struct Visitor;

        #[musli_core::trait_defaults]
        impl<C> UnsizedVisitor<'_, C, str> for Visitor
        where
            C: Context,
        {
            type Ok = MessageId;

            #[inline]
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a message id")
            }

            #[inline]
            fn visit_ref(self, cx: C, string: &str) -> Result<Self::Ok, Self::Error> {
                match MessageId::new(string) {
                    Some(id) => Ok(id),
                    None => Err(cx.message("invalid message id")),
                }
            }
        }

        decoder.decode_string(Visitor)
    }
}

impl MessageId {
    /// The maximum length of a message identifier in bytes.
    pub const MAX_LEN: usize = 31;

    /// A connect of a channel.
    pub const CONNECT: Self = Self::const_new("$connect");

    /// A clean disconnect of a channel.
    pub const DISCONNECT: Self = Self::const_new("$disconnect");

    /// The first message the server sends to indicate that a connection is open.
    pub const SERVER_HELLO: Self = Self::const_new("$hello");

    /// A request from the client to use a particular [`Format`] for the
    /// remainder of the connection.
    ///
    /// See the [negotiation protocol] for how this is used.
    ///
    /// [negotiation protocol]: crate#negotiating-the-format
    pub const NEGOTIATE: Self = Self::const_new("$negotiate");

    /// The message id reserved for empty packets.
    pub const EMPTY: Self = Self::const_new("$empty");

    /// Construct a message id from a string, returning `None` if it is empty,
    /// longer than [`MessageId::MAX_LEN`] bytes, or contains invalid
    /// characters.
    #[inline]
    pub const fn new(id: &str) -> Option<Self> {
        let src = id.as_bytes();

        if src.is_empty() || src.len() > Self::MAX_LEN {
            return None;
        }

        if !is_valid_message_id(src) {
            return None;
        }

        let mut bytes = [0u8; Self::MAX_LEN];
        let mut i = 0;

        while i < src.len() {
            bytes[i] = src[i];
            i += 1;
        }

        let Some(len) = NonZeroU8::new(src.len() as u8) else {
            return None;
        };

        Some(Self { bytes, len })
    }

    /// Construct a message id from a static string literal, panicking at
    /// compile time if invalid.
    #[doc(hidden)]
    #[inline]
    pub(crate) const fn const_new(id: &str) -> Self {
        match Self::new(id) {
            Some(id) => id,
            None => panic!("invalid message id"),
        }
    }

    /// View the identifier as a byte slice.
    #[inline]
    pub const fn as_bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len.get() as usize).0
    }

    /// View the identifier as a string slice.
    #[inline]
    pub const fn as_str(&self) -> &str {
        match core::str::from_utf8(self.as_bytes()) {
            Ok(s) => s,
            Err(_) => "",
        }
    }

    /// Test if this is a protocol control identifier (starts with `$`).
    #[inline]
    pub const fn is_control(&self) -> bool {
        self.bytes[0] == b'$'
    }

    /// Test if this is a user message identifier (does not start with `$`).
    #[inline]
    pub const fn is_user(&self) -> bool {
        !self.is_control()
    }

    /// Test equality in a `const` context.
    #[inline]
    pub const fn eq_const(&self, other: &Self) -> bool {
        if self.len.get() != other.len.get() {
            return false;
        }

        let len = self.len.get() as usize;
        let mut i = 0;

        while i < len {
            if self.bytes[i] != other.bytes[i] {
                return false;
            }
            i += 1;
        }

        true
    }
}

const fn is_valid_message_id(bytes: &[u8]) -> bool {
    let Some((&first, rest)) = bytes.split_first() else {
        return false;
    };

    if first == b'$' {
        if rest.is_empty() {
            return false;
        }

        let mut rest = rest;

        while let Some((&b, next)) = rest.split_first() {
            if !matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-') {
                return false;
            }

            rest = next;
        }

        return true;
    }

    let mut rest = bytes;

    while let Some((&b, next)) = rest.split_first() {
        if !matches!(
            b,
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'/' | b':'
        ) {
            return false;
        }
        rest = next;
    }

    true
}

/// A trait implemented for types which can be decoded into something.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Decodable {
    /// The decodable type related to this.
    type Type<'de>;

    #[doc(hidden)]
    fn __do_not_implement_decodable();
}

/// An endpoint marker trait.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Endpoint
where
    Self: 'static,
    for<'de> Self: Decodable<Type<'de> = Self::Response<'de>>,
{
    /// The message id of the endpoint.
    const ID: MessageId;

    /// The primary response type related to the endpoint.
    type Response<'de>;

    #[doc(hidden)]
    fn __do_not_implement_endpoint();
}

/// The marker trait used for broadcasts.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Broadcast
where
    Self: 'static,
{
    /// The message id of the broadcast.
    const ID: MessageId;

    #[doc(hidden)]
    fn __do_not_implement_broadcast();
}

/// Trait implemented for broadcasts which have a primary event.
pub trait BroadcastWithEvent
where
    Self: Broadcast,
    for<'de> Self: Decodable<Type<'de> = Self::Event<'de>>,
{
    /// The event type related to the broadcast.
    type Event<'de>: Event<Broadcast = Self>;

    #[doc(hidden)]
    fn __do_not_implement_broadcast_with_event();
}

/// A marker indicating a request type.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Request
where
    Self: EncodeBody,
{
    /// The endpoint related to the request.
    type Endpoint: Endpoint;

    #[doc(hidden)]
    fn __do_not_implement_request();
}

/// The event of a broadcast.
///
/// Do not implement manually, instead use the [`define!`] macro.
pub trait Event
where
    Self: EncodeBody,
{
    /// The broadcast related to this event.
    type Broadcast: Broadcast;

    #[doc(hidden)]
    fn __do_not_implement_event();
}

/// The header of a response.
///
/// This is the envelope of every message the server sends, see the [wire
/// format].
///
/// [wire format]: crate#wire-format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResponseHeader {
    /// The version of the protocol this envelope was written against, which is
    /// always [`VERSION`].
    pub version: u32,
    /// The serial request this is a response to.
    pub serial: u32,
    /// This is a broadcast over the specified type. If this is `Some`, the
    /// serial is 0.
    pub broadcast: Option<MessageId>,
    /// If non-zero, the response is an error and this says what its body
    /// carries, see [error responses](crate#error-responses).
    pub error: u8,
    /// The [`Format`] the body of this response is encoded with, as given by
    /// [`Format::to_u8`]. Zero if the response carries no body.
    pub format: u8,
    /// The channel over which the response will be sent.
    pub channel: ChannelId,
    /// The application version the server states, see [application
    /// versions]. Only [`MessageId::SERVER_HELLO`] carries it, and zero means
    /// that none is stated.
    ///
    /// [application versions]: crate#application-versions
    pub app: u32,
}

impl ResponseHeader {
    /// The error code of a response whose body is an [`ErrorMessage`].
    ///
    /// See [error responses](crate#error-responses).
    pub const ERROR_MESSAGE: u8 = 1;

    /// The error code of a response whose body is an [`ErrorMessage`] followed
    /// by a typed payload.
    ///
    /// See [error responses](crate#error-responses).
    pub const TYPED_ERROR_MESSAGE: u8 = 2;
}

/// The body of an error response.
///
/// When the response carries [`ResponseHeader::TYPED_ERROR_MESSAGE`] the typed
/// payload follows it in the same body, see [error
/// responses](crate#error-responses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Encode, Decode)]
#[musli(crate = musli_core, packed)]
pub struct ErrorMessage<'de> {
    /// The error message.
    pub message: &'de str,
}

/// Error returned when a [`Metadata`] entry or block violates protocol limits.
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MetadataError {
    kind: MetadataErrorKind,
}

#[cfg(feature = "alloc")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MetadataErrorKind {
    Name,
    Value,
    Duplicate,
    TooManyEntries,
    TooLarge,
}

#[cfg(feature = "alloc")]
impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            MetadataErrorKind::Name => write!(
                f,
                "a name is not 1 to {} bytes of `a-z`, `0-9`, `.`, `_` or `-`",
                Metadata::MAX_NAME
            ),
            MetadataErrorKind::Value => write!(
                f,
                "a value is not UTF-8 without control characters of at most {} bytes",
                Metadata::MAX_VALUE
            ),
            MetadataErrorKind::Duplicate => write!(f, "a name appears more than once"),
            MetadataErrorKind::TooManyEntries => {
                write!(f, "more than {} entries", Metadata::MAX_ENTRIES)
            }
            MetadataErrorKind::TooLarge => {
                write!(f, "the block is larger than {} bytes", Metadata::MAX_BYTES)
            }
        }
    }
}

#[cfg(feature = "alloc")]
impl core::error::Error for MetadataError {}

/// Connection metadata, the named values a client states when it negotiates,
/// see [connection metadata].
///
/// Entries keep the order they were first inserted in. Names are 1 to 255
/// bytes of `a-z`, `0-9`, `.`, `_` and `-`; values are UTF-8 without control
/// characters. A block holds at most 64 entries and 16 KiB.
///
/// Values may be credentials, so the [`Debug`] implementation only shows
/// names.
///
/// [connection metadata]: crate#connection-metadata
///
/// # Examples
///
/// ```
/// use musli_net_core::Metadata;
///
/// let mut metadata = Metadata::new();
/// metadata.insert("session", "abc");
/// metadata.insert("session", "def");
///
/// assert_eq!(metadata.get("session"), Some("def"));
/// assert_eq!(metadata.len(), 1);
/// ```
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    entries: alloc::vec::Vec<(alloc::string::String, alloc::string::String)>,
    /// The first invalid insert, which makes the whole block invalid.
    invalid: Option<MetadataError>,
}

#[cfg(feature = "alloc")]
impl Metadata {
    /// The longest name a [`Metadata`] entry may have, in bytes.
    pub const MAX_NAME: usize = 255;

    /// The longest value a [`Metadata`] entry may have, in bytes.
    pub const MAX_VALUE: usize = u16::MAX as usize;

    /// The most entries a [`Metadata`] block may hold.
    pub const MAX_ENTRIES: usize = 64;

    /// The most bytes an encoded [`Metadata`] block may take.
    pub const MAX_BYTES: usize = 16 * 1024;

    /// The bytes an entry costs on top of its name and value, which is the same
    /// in both modes: `u8` + `u16` lengths in binary, `": "` + `"\n"` in text.
    pub const ENTRY_OVERHEAD: usize = 3;

    /// Construct empty metadata.
    #[inline]
    pub const fn new() -> Self {
        Self {
            entries: alloc::vec::Vec::new(),
            invalid: None,
        }
    }

    /// Insert an entry, replacing any entry with the same name.
    ///
    /// An invalid name or value is not inserted. It instead makes the block
    /// invalid, so that sending it fails rather than silently dropping the
    /// entry.
    pub fn insert(&mut self, name: &str, value: &str) {
        if !is_metadata_name(name.as_bytes()) {
            self.invalid.get_or_insert(MetadataError {
                kind: MetadataErrorKind::Name,
            });
            return;
        }

        if !is_metadata_value(value) {
            self.invalid.get_or_insert(MetadataError {
                kind: MetadataErrorKind::Value,
            });
            return;
        }

        if let Some((_, existing)) = self.entries.iter_mut().find(|(n, _)| n == name) {
            existing.clear();
            existing.push_str(value);
            return;
        }

        self.entries.push((name.into(), value.into()));
    }

    /// Insert a unique entry, refusing invalid names or values, duplicate
    /// names, and exceeding [`Metadata::MAX_ENTRIES`] or [`Metadata::MAX_BYTES`].
    ///
    /// Unlike [`Metadata::insert`], this returns an error immediately without
    /// modifying the metadata block.
    pub fn try_insert_unique(&mut self, name: &str, value: &str) -> Result<(), MetadataError> {
        if !is_metadata_name(name.as_bytes()) {
            return Err(MetadataError {
                kind: MetadataErrorKind::Name,
            });
        }

        if !is_metadata_value(value) {
            return Err(MetadataError {
                kind: MetadataErrorKind::Value,
            });
        }

        if self.get(name).is_some() {
            return Err(MetadataError {
                kind: MetadataErrorKind::Duplicate,
            });
        }

        if self.entries.len() >= Self::MAX_ENTRIES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooManyEntries,
            });
        }

        let new_bytes = self
            .encoded_len()
            .and_then(|total| total.checked_add(name.len()))
            .and_then(|total| total.checked_add(value.len()))
            .and_then(|total| total.checked_add(Self::ENTRY_OVERHEAD))
            .ok_or(MetadataError {
                kind: MetadataErrorKind::TooLarge,
            })?;

        if new_bytes > Self::MAX_BYTES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooLarge,
            });
        }

        self.entries.push((name.into(), value.into()));
        Ok(())
    }

    /// Get the value of the entry named `name`.
    #[inline]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Iterate over the entries as `(name, value)` pairs, in insertion order.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.entries.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }

    /// The number of entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Test if there are no entries.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Test if this metadata block is valid and within wire limits.
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Clear all entries and reset any recorded invalid state.
    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
        self.invalid = None;
    }

    fn encoded_len(&self) -> Option<usize> {
        self.entries.iter().try_fold(0usize, |total, (n, v)| {
            total
                .checked_add(n.len())?
                .checked_add(v.len())?
                .checked_add(Self::ENTRY_OVERHEAD)
        })
    }

    /// Check that the block is valid and within wire limits.
    pub fn validate(&self) -> Result<(), MetadataError> {
        if let Some(invalid) = self.invalid {
            return Err(invalid);
        }

        if self.entries.len() > Self::MAX_ENTRIES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooManyEntries,
            });
        }

        let bytes = self.encoded_len().ok_or(MetadataError {
            kind: MetadataErrorKind::TooLarge,
        })?;

        if bytes > Self::MAX_BYTES {
            return Err(MetadataError {
                kind: MetadataErrorKind::TooLarge,
            });
        }

        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl fmt::Debug for Metadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut list = f.debug_list();

        for (name, _) in &self.entries {
            list.entry(name);
        }

        list.finish()
    }
}

#[cfg(feature = "alloc")]
fn is_metadata_name(name: &[u8]) -> bool {
    (1..=Metadata::MAX_NAME).contains(&name.len())
        && name
            .iter()
            .all(|&b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

#[cfg(feature = "alloc")]
fn is_metadata_value(value: &str) -> bool {
    value.len() <= Metadata::MAX_VALUE && !value.chars().any(char::is_control)
}

/// A request header.
///
/// This is the envelope of every message the client sends, see the [wire
/// format].
///
/// [wire format]: crate#wire-format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestHeader {
    /// The version of the protocol this envelope was written against, which is
    /// always [`VERSION`].
    pub version: u32,
    /// The serial of the request.
    pub serial: u32,
    /// The kind of the request.
    pub id: Option<MessageId>,
    /// The [`Format`] the body of this request is encoded with, as given by
    /// [`Format::to_u8`]. Zero if the request carries no body.
    pub format: u8,
    /// The channel over which the request was received.
    pub channel: ChannelId,
    /// The application version the client states, see [application
    /// versions]. Only [`MessageId::NEGOTIATE`] carries it, and zero means
    /// that none is stated.
    ///
    /// [application versions]: crate#application-versions
    pub app: u32,
}

#[cfg(test)]
mod from_str_tests {
    #[cfg(feature = "alloc")]
    use alloc::string::ToString;

    use super::{Format, Mode};

    #[test]
    fn format_round_trips() {
        for &format in Format::ALL {
            assert_eq!(format.name().parse::<Format>(), Ok(format));
            #[cfg(feature = "alloc")]
            assert_eq!(format.to_string().parse::<Format>(), Ok(format));
        }
    }

    #[test]
    fn mode_round_trips() {
        for &mode in Mode::ALL {
            assert_eq!(mode.name().parse::<Mode>(), Ok(mode));
            #[cfg(feature = "alloc")]
            assert_eq!(mode.to_string().parse::<Mode>(), Ok(mode));
        }
    }

    #[test]
    fn format_rejects() {
        for s in [
            "", " wire", "wire ", "Wire", "WIRE", "json\n", "binary", "w", "wire\0",
        ] {
            assert!(s.parse::<Format>().is_err(), "{s:?}");
        }
    }

    #[test]
    fn mode_rejects() {
        for s in [
            "", " text", "text ", "Text", "BINARY", "wire", "bin", "text\0",
        ] {
            assert!(s.parse::<Mode>().is_err(), "{s:?}");
        }
    }

    #[test]
    fn message_id_basics() {
        use super::MessageId;

        assert_eq!(core::mem::size_of::<MessageId>(), 32);
        assert_eq!(core::mem::size_of::<Option<MessageId>>(), 32);

        let a = MessageId::new("Hello").unwrap();
        let b = MessageId::new("HelloWorld").unwrap();
        let c = MessageId::new("auth.Login").unwrap();

        assert_eq!(a.as_str(), "Hello");
        assert!(a.is_user());
        assert!(!a.is_control());
        assert!(a < b);
        assert!(b < c);
        assert!(a.eq_const(&MessageId::new("Hello").unwrap()));
        assert!(!a.eq_const(&b));

        assert!(MessageId::SERVER_HELLO.is_control());
        assert!(!MessageId::SERVER_HELLO.is_user());
        assert!(MessageId::new("$custom-1").unwrap().is_control());

        let max = [b'a'; MessageId::MAX_LEN];
        let max = core::str::from_utf8(&max).unwrap();
        assert!(MessageId::new(max).is_some());

        let too_long = [b'a'; MessageId::MAX_LEN + 1];
        let too_long = core::str::from_utf8(&too_long).unwrap();
        assert!(MessageId::new(too_long).is_none());

        for bad in ["", "$", "$Upper", "a b", "a\nb", "a\0b", "a$b", "héllo"] {
            assert!(MessageId::new(bad).is_none(), "{bad:?}");
        }

        assert_eq!("Hello".parse::<MessageId>(), Ok(a));
        assert!("bad id".parse::<MessageId>().is_err());

        #[cfg(feature = "alloc")]
        {
            let mut map = alloc::collections::BTreeMap::new();
            map.insert(a, 1u32);
            assert_eq!(map.get("Hello"), Some(&1));
        }

        // Verify `Hash` matches `str::hash` as required by `Borrow<str>`.
        struct SimpleHasher(u64);
        impl core::hash::Hasher for SimpleHasher {
            fn finish(&self) -> u64 {
                self.0
            }
            fn write(&mut self, bytes: &[u8]) {
                for &b in bytes {
                    self.0 = self.0.wrapping_mul(1099511628211) ^ u64::from(b);
                }
            }
        }

        fn hash_of(v: &(impl core::hash::Hash + ?Sized)) -> u64 {
            let mut h = SimpleHasher(14695981039346656037);
            v.hash(&mut h);
            core::hash::Hasher::finish(&h)
        }
        assert_eq!(hash_of(&a), hash_of("Hello"));
        assert_eq!(hash_of(&c), hash_of("auth.Login"));
    }

    #[test]
    fn no_std_define_and_decode_body() {
        use musli_core::alloc::Disabled;
        use musli_core::{Decode, Encode};

        use super::{BroadcastWithEvent, Decodable, DecodeBody, Endpoint, Id};

        #[derive(Encode, Decode)]
        #[musli(crate = musli_core)]
        pub struct Ping;

        #[derive(Encode, Decode)]
        #[musli(crate = musli_core)]
        pub struct Pong<'de> {
            pub text: &'de str,
        }

        #[derive(Encode, Decode)]
        #[musli(crate = musli_core)]
        pub struct TickEvent {
            pub tick: u32,
        }

        crate::define! {
            #![musli(crate = crate)]

            pub type PingEndpoint;

            impl Endpoint for PingEndpoint {
                impl Request for Ping;
                type Response<'de> = Pong<'de>;
            }

            pub type Tick;

            impl Broadcast for Tick {
                impl Event for TickEvent;
            }
        }

        fn assert_decode_body<'de, T: DecodeBody<'de, Disabled>>() {}
        fn assert_endpoint<E: Endpoint>() {}
        fn assert_request<R: super::Request>(_: R) {}
        fn assert_broadcast<B: BroadcastWithEvent + Decodable>() {}

        assert_endpoint::<PingEndpoint>();
        assert_request(Ping);
        assert_broadcast::<Tick>();
        assert_decode_body::<Pong<'_>>();
        assert_decode_body::<TickEvent>();
        assert_eq!(Pong { text: "ok" }.text, "ok");
        assert_eq!(TickEvent { tick: 1 }.tick, 1);
        assert_eq!(Request::from_id(PingEndpoint::ID), Request::PingEndpoint);
        assert_eq!(Event::from_id(Tick::ID), Event::Tick);

        assert_eq!(Request::IDS.ids(), &[PingEndpoint::ID]);
        assert!(Request::IDS.includes().is_empty());
        assert_eq!(Request::IDS.len(), 1);

        let mut count = 0usize;
        Request::IDS.for_each(|id| {
            assert_eq!(id, PingEndpoint::ID);
            count += 1;
        });
        assert_eq!(count, 1);
    }

    #[cfg(feature = "alloc")]
    #[test]
    fn metadata_try_insert_unique_limits() {
        use alloc::format;
        use alloc::string::String;

        use super::Metadata;

        // Rejects inserting beyond MAX_ENTRIES even if `insert` already exceeded it.
        let mut metadata = Metadata::new();

        for i in 0..=Metadata::MAX_ENTRIES {
            let name = format!("k{i}");
            metadata.insert(&name, "v");
        }

        assert!(metadata.len() > Metadata::MAX_ENTRIES);
        assert!(metadata.try_insert_unique("extra", "v").is_err());

        // Rejects entries that would exceed MAX_BYTES without mutating metadata.
        let mut sized = Metadata::new();
        let big = String::from_utf8(alloc::vec![b'a'; Metadata::MAX_BYTES - 4]).unwrap();
        assert!(sized.try_insert_unique("a", &big).is_ok());
        assert!(sized.try_insert_unique("b", "x").is_err());
        assert_eq!(sized.len(), 1);
        assert!(sized.is_valid());
    }
}
