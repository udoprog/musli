## Deriving [`Encode`] and [`Decode`] in Müsli

The [`Encode`] and [`Decode`] traits can be automatically implemented through
derives.

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Person {
    name: String,
    age: u32,
}
```

These derives come with a number of options for customizing the implementation
being generated documented below.

<br>

## Attributes

* [*Meta attributes*](#meta-attributes) which apply to the attribute itself. It
  is used to filter what scope the current attribute applies to, such as only
  applying to an `Encode` derive using `#[musli(encode_only, ..)]` or a specific
  mode such as `#[musli(mode = Json, ..)]`.

* [*Container attributes*](#container-attributes) are attributes which apply to
  the `struct` or `enum`.

* [*Variant attributes*](#variant-attributes) are attributes which apply to each
  individual variant in an `enum`.

* [*Field attributes*](#field-attributes) are attributes which apply to each
  individual field either in a `struct` or an `enum` variant.

<br>

## Meta attributes

Certain attributes affect which other attributes apply to a given context. These
are called *meta* attributes.

Meta attributes are applicable to any context, and can be used on containers,
variants, and fields.

<br>

#### `#[musli(Binary)]`, `#[musli(Text)]`, or `#[musli(mode = <path>)]`

Any sibling attributes only apply to the given `mode`. For `binary` the mode
will be [`Binary`]. For `text` the mode will be [`Text`]. Custom modes can be
specified with `#[musli(mode = <path>)]`.

A `<path>` which is `Binary` or `Text`, or which ends with `mode::Binary` or
`mode::Text` like `musli::mode::Text`, always refers to the default mode of that
name. Any other path is a custom mode, which has to be written the same way every
time it is used in a type: `Alt` and `crate::Alt` count as two different modes.

This allows for building multiple distinct implementations of `Encode` and
`Decode` in parallel which has different behaviors. See [modes](#modes) for more
information.

<br>

##### Examples

The `Person` struct below uses string field names by default when the `Text`
mode is enabled, but we can change this behavior only for that particular mode
like this:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(Text, name(type = usize))]
struct Person<'a> {
    name: &'a str,
    age: u32,
}
```

<br>

#### `#[musli(encode_only)]`

The attributes only apply when implementing the `Encode` trait.

An example where this is useful is if you want to apply `#[musli(untagged)]` in
a different mode, but only for encoding.

This can't be used to change the mode of a field in only one direction, see
[`#[musli(as = <path>)]`](#muslias--path-1).

<br>

##### Examples

```rust
use musli::mode::Binary;
use musli::{Decode, Encode};

enum Packed {}

#[derive(Encode, Decode)]
#[musli(mode = Packed, encode_only, untagged)]
enum Name<'a> {
    Full(&'a str),
    Given(&'a str),
}
```

<br>

#### `#[musli(decode_only)]`

The attributes only apply when implementing the `Decode` trait.

This can't be used to change the mode of a field in only one direction, see
[`#[musli(as = <path>)]`](#muslias--path-1).

<br>

##### Examples

```rust
use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Name<'a> {
    sur_name: &'a str,
    #[musli(Text, decode_only, name = "last")]
    last_name: &'a str,
}
```

<br>

## Container attributes

Container attributes apply to the container, such as directly on the `struct` or
`enum`. Like the uses of `#[musli(packed)]` and `#[musli(name_all =
"PascalCase")]` here:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(packed)]
struct Struct {
    /* the body of the struct */
}

#[derive(Encode, Decode)]
#[musli(name_all = "PascalCase")]
enum Enum {
    /* the body of the enum */
}
```

<br>

#### `#[musli(name_all = "..")]`

Allows for renaming every field or variant in the container. It can take any of
the following values:

* `"index"` - the index starting at `0` of the field or variant will be used.
  This is the default for the [`Binary`] mode.
* `"name"` - the literal name of the field or variant will be used. This is the
  default for the [`Text`] mode.
* `"PascalCase"` - the literal name of the field or variant will be converted to
  pascal case.
* `"camelCase"` - the literal name of the field or variant will be converted to
  camel case.
* `"snake_case"` - the literal name of the field or variant will be converted to
  snake case.
* `"SCREAMING_SNAKE_CASE"` - the literal name of the field or variant will be
  converted to screaming snake case.
* `"kebab-case"` - the literal name of the field or variant will be converted to
  kebab case.
* `"SCREAMING-KEBAB-CASE"` - the literal name of the field or variant will be
  converted to screaming kebab case.

<br>

##### Renaming struct fields

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(name_all = "PascalCase")]
struct PascalCaseStruct {
    // This will be named `FieldName`.
    field_name: u32,
}
```

<br>

##### Renaming enum variants

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(name_all = "kebab-case")]
enum KebabCase {
    // This will be named `first-variant`.
    FirstVariant {
        field_name: u32,
    },
    // This will be named `second-variant`.
    SecondVariant {
        field_name: u32,
    },
}
```

<br>

#### `#[musli(transparent)]`

This can only be used on types which have a single field. It will cause that
field to define how that variant is encoded or decoded transparently without
being treated as a field.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode)]
#[musli(transparent)]
struct Struct(u32);

let data = musli::wire::to_vec(&Struct(42))?;
let actual: u32 = musli::wire::from_slice(&data)?;
assert_eq!(actual, 42u32);
Ok::<_, musli::wire::Error>(())
```

<br>

#### `#[musli(as = <path>)]`

Encode and decode every field in the mode `<path>`, instead of the mode of the
container. This includes the fields of every variant in an enum, and is the same
as using [`#[musli(as = <path>)]`](#muslias--path-1) on each of them.

Combine it with `#[musli(mode = <path>)]` to only change the mode of the fields
in a [custom mode](#modes) which their types do not support.

* A field which has an `as` of its own uses that instead. A field which supports
  the custom mode specifies it, like `#[musli(mode = Packed, as = Packed)]`.
* The functions used by [`#[musli(with = <path>)]`](#musliwith--path) and similar
  are also called in the mode `<path>`.
* The field of a [`#[musli(transparent)]`](#muslitransparent) container or
  variant is encoded and decoded in the mode `<path>`.
* Type parameters have to support the modes of the fields which use them. One
  which is not used, or only by skipped fields, has to support `<path>`.
* The names of fields and variants, and the tag of an enum, are still encoded in
  the mode of the container.

It is an error if it has no effect, because the type has no fields or because
`<path>` is the mode which is already in use. It is also an error if a field
would be encoded in one mode and decoded in another, because of `encode_only` or
`decode_only`.

<br>

##### Examples

```rust
use std::net::Ipv4Addr;

use musli::{Decode, Encode};

enum Packed {}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Version(u8, u8);

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed, as = Binary)]
struct Peer {
    addr: Ipv4Addr,
    gateway: Option<Ipv4Addr>,
    #[musli(mode = Packed, as = Packed)]
    version: Version,
}

let encoding = musli::storage::Encoding::new().with_mode::<Packed>();

let peer = Peer {
    addr: Ipv4Addr::LOCALHOST,
    gateway: Some(Ipv4Addr::LOCALHOST),
    version: Version(1, 2),
};

let data = encoding.to_vec(&peer)?;
assert_eq!(encoding.from_slice::<Peer>(&data)?, peer);
# Ok::<_, musli::storage::Error>(())
```

<br>

#### `#[musli(display)]`

The type is a string on the wire. It is encoded through its [`Display`]
implementation and decoded through its [`FromStr`] implementation, and its
fields and variants are not used. A string which does not parse is reported as
a decoding error, with the [`FromStr`] error formatted through its [`Display`]
implementation.

The implementations apply to every mode, so this attribute can not be combined
with `#[musli(mode = ..)]`, `#[musli(encode_only)]` or `#[musli(decode_only)]`,
nor with any other container attribute except `#[musli(crate = ..)]`. A type
which only derives [`Encode`] only needs to implement [`Display`].

Since the type implements [`Encode`] and [`Decode`] itself, it can be used in
an `Option<T>`, a `Vec<T>` or any other container without further attributes.
For a type defined in another crate, use [`musli::display`] as a field adapter
instead, as described in [`#[musli(with = <path>)]`](#musliwith--path).

<br>

##### Examples

```rust
use core::fmt;
use core::str::FromStr;

use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(display)]
enum Level {
    Low,
    High,
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Level::Low => f.write_str("low"),
            Level::High => f.write_str("high"),
        }
    }
}

impl FromStr for Level {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "low" => Ok(Level::Low),
            "high" => Ok(Level::High),
            other => Err(format!("unknown level `{other}`")),
        }
    }
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct Alarm {
    level: Level,
    escalate: Option<Level>,
}

let alarm = Alarm { level: Level::Low, escalate: Some(Level::High) };
let json = musli::json::to_string(&alarm)?;
assert_eq!(json, r#"{"level":"low","escalate":"high"}"#);
assert_eq!(musli::json::from_str::<Alarm>(&json)?, alarm);

let error = musli::json::from_str::<Level>(r#""medium""#).unwrap_err();
assert!(error.to_string().contains("unknown level `medium`"));
Ok::<_, musli::json::Error>(())
```

<br>

#### `#[musli(packed)]`

This attribute will disable all *tagging* and the structure will simply be
encoded with one field following another in the order in which they are defined.

Structures which are *packed* cannot be easily versioned and the two systems
communicating using them need to handle field versioning out of bounds.

This attribute is useful for performing simple decoding over "raw" bytes when
combined with an encoder which does minimal prefixing and packs fields. Using a
packed format is typically also the most efficient mode of operation in Müsli.

<br>

##### Optional, default and skipped fields

The fields of a packed container are identified by their position, so a value
can only be left out *at the end* of the container:

* [`#[musli(skip)]`](#musliskip) can be used on any field. It is neither encoded
  nor decoded.
* [`#[musli(default)]`](#muslidefault--path) can be used on the last fields. They
  take their default value if the input ends before them, so fields can be added
  at the end of a packed container.
* An `Option<T>` can be used on any field, but the binary formats do not write
  anything for `None`. It is decoded as `None` if the input ends where its value
  would be, so encoding anything after a `None` is an error. Only more fields
  which are `None` can follow it. Encoding `Some(None)` is also an error, since
  it can't be told apart from `None`. This applies to everything inside of the
  container, such as the elements of a `Vec<Option<T>>`. Textual formats such as
  JSON write a `None` as `null` and do not have this limitation.
* [`#[musli(skip_encoding_if = <path>)]`][skip-if] and
  [`#[musli(skip_default)]`](#musliskip_default) are not supported, since every
  field after one which is left out would be read from the wrong position.

```rust
use musli::{Encode, Decode};

#[derive(Encode)]
#[musli(packed)]
struct Version1 {
    a: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Version2 {
    a: u32,
    #[musli(default)]
    b: u32,
    #[musli(skip)]
    cached: Option<u32>,
}

let data = musli::storage::to_vec(&Version1 { a: 1 })?;
let actual: Version2 = musli::storage::from_slice(&data)?;
assert_eq!(actual, Version2 { a: 1, b: 0, cached: None });
Ok::<_, musli::storage::Error>(())
```

```rust
use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(packed)]
struct Packed {
    a: Option<u32>,
    b: Option<u32>,
}

let data = musli::storage::to_vec(&Packed { a: Some(1), b: None })?;
let actual: Packed = musli::storage::from_slice(&data)?;
assert_eq!(actual, Packed { a: Some(1), b: None });

// This would be decoded as `Packed { a: Some(2), b: None }`.
assert!(musli::storage::to_vec(&Packed { a: None, b: Some(2) }).is_err());
Ok::<_, musli::storage::Error>(())
```

This requires that the format can tell where the packed container ends:

* The [`storage`] and [`packed`] formats do not store the length of a packed
  container, so there it only works if the container is the last value in the
  input. If anything follows it, that is read as the missing field. Encoding
  anything after a container which ends with `None` is an error.
* The same applies in any binary format to a packed container which is inside of
  another packed container.
* A trailing `Option<T>` which is `None` can't be told apart from a field which
  is missing, so if it has a default value it is decoded as that.

<br>

##### Bitwise optimizations

If a struct is tagged with `#[musli(packed)]`, and the bitwise pattern of a
given serialization is *identical* to the bitwise memory pattern of the struct,
then serialization and deserialization can be made more efficient.

Note that since [`#[repr(Rust)]`][repr-rust] is not strictly defined, it might
be necessary to mark the struct with `#[repr(C)]` to benefit from this
optimization. But this has no safety implications.

You can test if bitwise optimizations are possible through [`musli::is_bitwise_encode`] and
[`musli::is_bitwise_decode`].

Bitwise optimizations are disabled if:
* Any of the field uses a custom encoding method through for example
  [`#[musli(with = <path>)]`](#musliwith--path).
* If the type implements `Drop`.
* Any field uses [`#[musli(skip)]`](#musliskip), or when decoding,
  [`#[musli(default)]`](#muslidefault--path).
* When encoding, a field uses [`#[musli(decode_with = <path>)]`](#muslidecode_with--path)
  while another one is empty, such as `()`, and uses
  [`#[musli(default)]`](#muslidefault--path). This does not apply if the type of
  a field using `decode_with` is an array or empty.

<br>

##### Packed struct

```rust
use musli::{Encode, Decode};

#[derive(Encode)]
#[musli(packed)]
struct Struct {
    field1: u32,
    field2: u64,
}

let data = musli::storage::to_vec(&Struct {
    field1: 1,
    field2: 2,
})?;

assert_eq!(data.as_slice(), [1, 2]);
Ok::<_, musli::storage::Error>(())
```

<br>

##### Bitwise encoded fields

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(packed)]
struct Struct {
    a: u32,
    b: u32,
}

const _: () = assert!(musli::is_bitwise_encode::<Struct>());
const _: () = assert!(musli::is_bitwise_decode::<Struct>());
```

Note that some combinations of fields currently only support encoding in one
direction. This is the case for `NonZero` types, since they cannot inhabit all
possible bit patterns.

```rust
use core::num::NonZero;
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(packed)]
struct Struct {
    a: NonZero<u32>,
    b: u32,
}

const _: () = assert!(musli::is_bitwise_encode::<Struct>());
const _: () = assert!(!musli::is_bitwise_decode::<Struct>());
```

Bitwise optimizations are disabled if custom encoding is specified:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(packed)]
struct Struct {
    a: u32,
    #[musli(with = musli::serde)]
    b: u32,
}

const _: () = assert!(!musli::is_bitwise_encode::<Struct>());
const _: () = assert!(!musli::is_bitwise_decode::<Struct>());
```

Bitwise optimizations are disabled if the type implements [`Drop`]:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(packed)]
struct Struct {
    a: u32,
    b: u32,
}

const _: () = assert!(!musli::is_bitwise_encode::<Struct>());
const _: () = assert!(!musli::is_bitwise_decode::<Struct>());

impl Drop for Struct {
    fn drop(&mut self) {
    }
}
```

<br>

#### `#[musli(name(type = <type>))]`

This indicates which type any contained `#[musli(name = ..)]` attributes should
have. Tags can usually be inferred, but specifying this field ensures that all
tags have a single well-defined type.

The following values are treated specially:
* `str` applies `#[musli(name_all = "name")]` by default.
* `[u8]` applies `#[musli(name_all = "name")]` by default.

Apart from those two types, the `name(type)` must be a sized type which
implements [`Encode`] and [`Decode`].

The default type depends on the mode in use:
* [`Binary`] and any other custom mode uses indexed fields, the equivalent of
  `#[musli(name(type = usize))]`.
* [`Text`] uses literal text fields by their name, the equivalent of
  `#[musli(name(type = str))]`.

<br>

##### Examples

```rust
use core::fmt;

use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Eq, Encode, Decode)]
#[musli(transparent)]
struct CustomTag<'a>(&'a [u8]);

impl fmt::Display for CustomTag<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.0, f)
    }
}

#[derive(Encode, Decode)]
#[musli(name(type = CustomTag))]
struct Struct {
    #[musli(name = CustomTag(b"name in bytes"))]
    name: String,
}

#[derive(Encode, Decode)]
#[musli(name(type = CustomTag))]
enum EnumWithCustomTag {
    #[musli(name = CustomTag(b"variant one"))]
    Variant1 {
        /* .. */
    },
}
```

<br>

#### `#[musli(name(format_with = <path>))]`

This indicates the method which should be used to format `#[musli(name = ..)]`
attributes for diagnostics.

This can be useful if the default [`Debug`] implementation might not be
particularly helpful, one example is `#[musli(name(type = [u8]))]` which formats
the value as an array of numbers. Here `#[musli(name(format_with = BStr::new))]`
might be more helpful.

<br>

##### Examples

```rust
use bstr::BStr;
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(name(type = [u8], format_with = BStr::new))]
struct StructBytesArray {
    #[musli(name = b"field1")]
    field1: u32,
    #[musli(name = b"field2")]
    field2: u32,
}

```

<br>

#### `#[musli(name(method = "sized" | "unsized" | "unsized_bytes"))]`

This allows for explicitly setting which method should be used to decode names.
Available options are:

* `"sized"` (default) - decode as a sized value.
* `"unsized"` - the name is decoded as an unsized value, this is the default if
  for example `#[musli(name(type = str))]` is used.
* `"unsized_bytes"` - the name is decoded as a unsized bytes, this is the
  default if for example `#[musli(name(type = [u8]))]` is used. Names of the
  type `[u8]` are also encoded as bytes.

This can be overrided for values which are unsized, but cannot be determined
through heuristics. Such a type must also implement [`Decode`] (for `"sized"`),
`DecodeUnsized`, or `DecodeUnsizedBytes` as appropriate.

<br>

#### `#[musli(bound = {..})]` and `#[musli(decode_bound<'de, A> = {..})]`

These attributes can be used to apply bounds to an [`Encode`] or [`Decode`]
implementation.

These are necessary to use when a generic container is used to ensure that the
given parameter implements the necessary bounds.

`#[musli(bound = {..})]` applies to all implementations while
`#[musli(decode_bound<'de, A> = {..})]` only applies to the [`Decode`]
implementation. The latter allows for using the decode lifetime and allocator
parameter. If these parameters are not part of the type signature, they can be
specified in the `decode_bound` parameter directly like
`#[musli(decode_bound<'de, A> = {..})]`. If both are specified, the [`Decode`]
implementation has the bounds of both.

An HRTB can also be used like `#[musli(decode_bound<A> = {T: for<'de>
Decode<'de, Binary, A>})]`.

By default, a bound is added for every type parameter allowing types like these
to compile without additional specification:

```rust
use musli::{Decode, Encode};

#[derive(Debug, Clone, Encode, Decode)]
pub struct Mesh<V: AsRef<[u32]> = Vec<u32>> {
    pub triangles: V,
}
```

Note that any type parameter mentioned in `bound` will cause its default bound
to be excluded from the [`Encode`] implementation, and any type parameter
mentioned in `decode_bound` from the [`Decode`] implementation.

```rust
use std::marker::PhantomData;
use musli::{Decode, Encode};

#[derive(Debug, Clone, Encode, Decode)]
#[musli(Binary, bound = {T}, decode_bound = {T})]
pub struct Ignore<T> {
    #[musli(default)]
    pub _marker: PhantomData<T>,
}
```

<br>

##### Examples

```rust
use musli::{Decode, Encode};
use musli::mode::{Binary, Text};

#[derive(Clone, Debug, PartialEq, Encode, Decode)]
#[musli(Binary, bound = {T: Encode<Binary>}, decode_bound<'de, A> = {T: Decode<'de, Binary, A>})]
#[musli(Text, bound = {T: Encode<Text>}, decode_bound<'de, A> = {T: Decode<'de, Text, A>})]
pub struct GenericWithBound<T> {
    value: T,
}
```

<br>

#### `#[musli(allocator = <type>)]` and `#[musli(global)]`

By default the [`Decode`] implementation is generic over the allocator of the
decoder, expanding to something like this:

```rust,ignore
impl<'de, A> Decode<'de, Binary, A> for Struct
where
    A: Allocator
{
    /* .. */
}
```

Müsli's own allocator-tied containers are not a problem. [`String<Global>`],
[`Vec<T, Global>`] and [`Value<Global>`] can be decoded by a decoder using any
allocator, so a type holding them needs none of the attributes below:

```rust
use musli::alloc::{Global, String, Vec};
use musli::value::Value;
use musli::{Decode, Encode};

#[derive(Encode, Decode)]
struct Struct {
    string: String<Global>,
    numbers: Vec<u32, Global>,
    #[musli(bytes)]
    bytes: Vec<u8, Global>,
    value: Value,
}
```

It is a problem for fields whose type only implements [`Decode`] for a
*specific* allocator, such as the following type which is only decoded by a
decoder using the [`Global`] allocator. The bound `OnlyGlobal: Decode<'de,
Binary, A>` can never be satisfied for a generic `A`:

```rust
use musli::alloc::Global;
use musli::{Decode, Decoder, Encode};

#[derive(Encode)]
struct OnlyGlobal(u32);

impl<'de, M> Decode<'de, M, Global> for OnlyGlobal {
    fn decode<D>(decoder: D) -> Result<Self, D::Error>
    where
        D: Decoder<'de, Mode = M, Allocator = Global>,
    {
        Ok(Self(decoder.decode()?))
    }
}
```

`#[musli(allocator = <type>)]` pins the allocator of the generated [`Decode`]
implementation to a concrete type instead, so that such fields can be used:

```rust
# use musli::alloc::Global;
# use musli::{Decode, Decoder, Encode};
# #[derive(Encode)]
# struct OnlyGlobal(u32);
# impl<'de, M> Decode<'de, M, Global> for OnlyGlobal {
#     fn decode<D>(decoder: D) -> Result<Self, D::Error>
#     where
#         D: Decoder<'de, Mode = M, Allocator = Global>,
#     {
#         Ok(Self(decoder.decode()?))
#     }
# }
#[derive(Encode, Decode)]
#[musli(allocator = Global)]
struct Struct {
    field: OnlyGlobal,
}
```

`#[musli(global)]` is shorthand for pinning the allocator to the [`Global`]
allocator, so the following is equivalent to the above:

```rust
# use musli::alloc::Global;
# use musli::{Decode, Decoder, Encode};
# #[derive(Encode)]
# struct OnlyGlobal(u32);
# impl<'de, M> Decode<'de, M, Global> for OnlyGlobal {
#     fn decode<D>(decoder: D) -> Result<Self, D::Error>
#     where
#         D: Decoder<'de, Mode = M, Allocator = Global>,
#     {
#         Ok(Self(decoder.decode()?))
#     }
# }
#[derive(Encode, Decode)]
#[musli(global)]
struct Struct {
    field: OnlyGlobal,
}
```

Note that this restricts the type to being decoded by a decoder using that exact
allocator. Where a field is a container which can be allocated in any
allocator, the alternative is to make the type generic over the allocator, which
decodes the container in the allocator of the decoder:

```rust
use musli::alloc::{Global, String};
use musli::{Allocator, Decode, Encode};

#[derive(Encode, Decode)]
struct Struct<A = Global>
where
    A: Allocator,
{
    string: String<A>,
}
```

These attributes only affect the [`Decode`] implementation, since [`Encode`] is
not parameterized over the allocator. They cannot be combined with each other,
with a type which already has an `A` allocator parameter, or with
`#[musli(decode_bound<'de, A> = {..})]`.

<br>

#### `#[musli(crate = <path>)]`

Sets the path of the crate the generated implementation refers to.

The derives exported by `musli` refer to `musli`, and the ones exported by
`musli_core` refer to `musli_core`, so neither needs this attribute while the
crate it was imported from is a dependency under its own name. A crate which
renames the dependency in `Cargo.toml` names it here:

```toml
[dependencies]
musli_core02 = { package = "musli-core", version = "0.2" }
```

```rust
# extern crate musli_core as musli_core02;
use musli_core02::{Decode, Encode};

#[derive(Encode, Decode)]
#[musli(crate = musli_core02)]
struct Person {
    age: u32,
}
```

`#[musli(crate)]` without a path refers to `crate`, for use inside `musli` or
`musli_core` themselves.

<br>

## Enum attributes

<br>

#### `#[musli(tag = ..)]`

This attribute causes the enum to be internally tagged, with the given tag. See
[enum representations](#enum-representations) for details on this
representation.

The value of the attributes specifies the name of the tag to use for this.

The `tag` attribute supports the same options such as `name`, which are:
* `#[musli(tag(value = ..))]` - Specify the value of the tag when list options are
  used.
* `#[musli(tag(type = ..))]` - Specify the type of the tag.
* `#[musli(tag(format_with = ..))]` - Specify how to format the tag for diagnostics.

<br>

##### Using a string tag

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(tag = "type")]
enum Message {
    Request { id: String, method: String },
    Reply { id: String, body: Vec<u8> },
}
```

The tag may be of another type than the names of the fields in a variant, such
as in [`Binary`] mode where fields are named by index. A variant which is
[`#[musli(transparent)]`](#muslitransparent-1) is decoded from all of the fields
including the tag, so the names it expects have to be of the same type as the
tag.

This also means that a map in a transparent variant takes the tag as one of its
entries when it's decoded, so it does not round trip. Use a variant with a named
field or an [adjacently tagged](#adjacently-tagged) enum instead:

```rust
use std::collections::BTreeMap;
use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
enum Internal {
    Headers { headers: BTreeMap<String, String> },
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type", content = "data")]
enum Adjacent {
    #[musli(transparent)]
    Headers(BTreeMap<String, String>),
}

let headers = BTreeMap::from([(String::from("host"), String::from("example.com"))]);

let value = Internal::Headers { headers: headers.clone() };
let json = musli::json::to_string(&value)?;
assert_eq!(json, r#"{"type":"Headers","headers":{"host":"example.com"}}"#);
assert_eq!(musli::json::from_str::<Internal>(&json)?, value);

let value = Adjacent::Headers(headers);
let json = musli::json::to_string(&value)?;
assert_eq!(json, r#"{"type":"Headers","data":{"host":"example.com"}}"#);
assert_eq!(musli::json::from_str::<Adjacent>(&json)?, value);
# Ok::<_, musli::json::Error>(())
```

<br>

#### `#[musli(tag = .., content = ..)]`

This attribute causes the enum to be adjacently tagged, with the given tag. See
[enum representations](#enum-representations) for details on this
representation.

The value of the attributes specifies the name of the tag to use and the content
where the data will be stored. Specifying `content` without `tag` is an error.

The `tag` and `content` attributes support the same options such as `name`,
which are:
* `#[musli(tag(value = ..))]` or `#[musli(content(value = ..))]` - Specify the value of the
  tag or content when list options are used.
* `#[musli(tag(type = ..))]` or `#[musli(content(type = ..))]` - Specify the type of the tag
  or content.
* `#[musli(tag(format_with = ..))]` or `#[musli(content(format_with = ..))]` - Specify how to
  format the tag or content for diagnostics.

<br>

##### Using a string tag

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(tag = "type", content = "data")]
enum Message {
    Request { id: String, method: String },
    Reply { id: String, body: Vec<u8> },
}
```

##### Using a tag with custom formatting

```rust
use bstr::BStr;
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(tag(value = b"type", format_with = BStr::new), content(value = b"data", format_with = BStr::new))]
enum Message {
    Request { id: String, method: String },
    Reply { id: String, body: Vec<u8> },
}
```

<br>

##### Using a numerical tag

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
#[musli(name(type = usize), tag = 10)]
enum Message {
    #[musli(name = 1)]
    Request { id: String, method: String },
    #[musli(name = 2)]
    Reply { id: String, body: Vec<u8> },
}
```

<br>

#### `#[musli(untagged)]`

The `#[musli(untagged)]` attribute results in variants being encoded as-is
without any information about which variant is being encoded. When decoding,
variants will be decoded one after another in declaration order. The first one
to be successfully decoded is the one which will be used.

Note that this *can* result in encoding being assymetric. And exactly which
variant is being decoded depends on the format.

An enum where every variant is empty is encoded as the name of the variant, even
if it is untagged, since there is nothing else which tells its variants apart.

A [`#[musli(default)]`](#muslidefault) variant is decoded like any other variant
of an untagged enum, and is not used when no other variant matches.

Note that a decoder must implement [`Decoder::try_clone`] for untagged enums to
be decoded. If this is not implemented, the decoder must support
[`Decoder::decode_buffer`] instead.

Note that standard decoders do not support [`Decoder::try_clone`] when decoding
`&mut &[u8]`. The root cause of this is that exclusive references cannot be
cloned. This limitation might be lifted in the future:

```rust,compile_fail
fn require_clone(_: impl Clone) {}

fn main() {
    let mut value: [u8; 4] = [1, 2, 3, 4];
    require_clone(&value[..]);
    require_clone(&mut &value[..]); // the trait `Clone` is not implemented for `&mut &[u8]`
}
```

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Encode, Decode)]
pub struct Numbers {
    foo: u32,
    bar: u32,
    baz: u32,
}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(untagged)]
pub enum Untagged {
    Person {
        name: String,
        age: u32,
    },
    #[musli(transparent)]
    Numbers(Numbers),
}
```

<br>

## Variant attributes

*Variant attributes* are attributes which apply to each individual variant in an
`enum`. Like the use of `#[musli(name = ..)]` here:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
enum Enum {
    #[musli(transparent)]
    Variant(Variant),
    #[musli(Text, name = "Other")]
    Something {
        /* variant body */
    },
}

#[derive(Encode, Decode)]
struct Variant {
    field: String,
}
```

<br>

#### `#[musli(name = ..)]`

This allows for renaming a variant from its default value. It can take any value
(including complex ones) that can be serialized with the current encoding, such
as:

* `#[musli(name = 1)]`
* `#[musli(name = "Hello World")]`
* `#[musli(name = b"box\0")]`
* `#[musli(name = SomeStruct { field: 42 })]` (if `SomeStruct` implements
  [`Encode`] and [`Decode`] as appropriate).

If the type of the tag is ambiguous it can be explicitly specified through the
`#[musli(name(type = ..))]` attribute.

It is an error to decode two variants with the same literal name, unless one of
them uses `#[musli(pattern = ..)]`.

<br>

#### `#[musli(pattern = ..)]` or `#[musli(pattern = (<pat> | <pat2> | ..))]`

A pattern to match for decoding a variant.

This allows for more flexibility when decoding variants.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
enum Enum {
    Variant1,
    Variant2,
    #[musli(Binary, pattern = 2..=4)]
    Deprecated,
}
```

Multiple patterns are supported with parenthesis:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
enum Enum {
    Variant1,
    Variant2,
    #[musli(Binary, pattern = (2..=4 | 10..=20))]
    Deprecated,
}
```

<br>

#### `#[musli(name_all = "..")]`

Allows for renaming every field in a variant. It can take any of the following
values:

* `"index"` - the index starting at `0` of the field will be used. This is the
  default for the [`Binary`] mode.
* `"name"` - the literal name of the field will be used. This is the default for
  the [`Text`] mode.
* `"PascalCase"` - the literal name of the field will be converted to pascal
  case.
* `"camelCase"` - the literal name of the field will be converted to camel case.
* `"snake_case"` - the literal name of the field will be converted to snake
  case.
* `"SCREAMING_SNAKE_CASE"` - the literal name of the field will be converted to
  screaming snake case.
* `"kebab-case"` - the literal name of the field will be converted to kebab
  case.
* `"SCREAMING-KEBAB-CASE"` - the literal name of the field will be converted to
  screaming kebab case.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
enum PascalCaseEnum {
    #[musli(name_all = "PascalCase")]
    Variant {
        // This field will be named `FieldName`.
        field_name: u32,
    }
}
```

<br>

#### `#[musli(name(type = <type>))]`

This indicates which type any contained `#[musli(tag = ..)]` attributes should
have. Tags can usually be inferred, but specifying this field ensures that all
tags have a well-defined type.

The following values are treated specially:
* `str` applies `#[musli(name_all = "name")]` by default.
* `[u8]` applies `#[musli(name_all = "name")]` by default.

<br>

##### Examples

```rust
use core::fmt;

use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Eq, Encode, Decode)]
#[musli(transparent)]
struct CustomTag<'a>(&'a [u8]);

impl fmt::Display for CustomTag<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.0, f)
    }
}

#[derive(Encode, Decode)]
#[musli(name(type = usize))]
enum Enum {
    #[musli(name = 0, name(type = CustomTag))]
    Variant {
        #[musli(name = CustomTag(b"field1"))]
        field1: u32,
        #[musli(name = CustomTag(b"field2"))]
        field2: u32,
    },
    #[musli(name = 1, name_all = "name")]
    Variant2 {
        field1: u32,
        field2: u32,
    },
}
```

<br>

#### `#[musli(name(method = "sized" | "unsized" | "unsized_bytes"))]`

This allows for explicitly setting which method should be used to decode field
names. Available options are:

* `"sized"` (default) - the name is decoded as a sized value.
* `"unsized"` - the name is decoded as an unsized value, this is the default if
  for example `#[musli(name(type = str))]` is used.
* `"unsized_bytes"` - the name is decoded as a unsized bytes, this is the
  default if for example `#[musli(name(type = [u8]))]` is used.

This can be overrided for values which are unsized, but cannot be determined
through heuristics. Such a type must also implement [`Decode`] (for `"sized"`),
`DecodeUnsized`, or `DecodeUnsizedBytes` as appropriate.

<br>

##### Examples

```rust
use bstr::BStr;
use musli::{Encode, Decode};
use musli::de::{Decoder, DecodeUnsized};

use core::fmt;
use core::ops::Deref;

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(name(type = UnsizedBytes, method = "unsized"))]
pub struct StructWithUnsizedBytes {
    #[musli(name = UnsizedBytes::new(&[1, 2, 3, 4]), pattern = UnsizedBytes([1, 2, 3, 4]))]
    field1: u32,
    #[musli(name = UnsizedBytes::new(&[2, 3, 4, 5]), pattern = UnsizedBytes([2, 3, 4, 5]))]
    field2: u32,
}

#[derive(Encode)]
#[repr(transparent)]
#[musli(transparent)]
struct UnsizedBytes(#[musli(bytes)] [u8]);

impl<'de, M> DecodeUnsized<'de, M> for UnsizedBytes {
    fn decode_unsized<D, F, O>(decoder: D, f: F) -> Result<O, D::Error>
    where
        D: Decoder<'de, Mode = M>,
        F: FnOnce(&Self) -> Result<O, D::Error>,
    {
        decoder.decode_unsized_bytes(|bytes: &[u8]| f(UnsizedBytes::new(bytes)))
    }
}

impl UnsizedBytes {
    const fn new(data: &[u8]) -> &Self {
        // SAFETY: `UnsizedBytes` is a transparent wrapper around `[u8]`.
        unsafe { &*(data as *const [u8] as *const UnsizedBytes) }
    }
}

impl Deref for UnsizedBytes {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for UnsizedBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        BStr::new(&self.0).fmt(f)
    }
}

impl fmt::Debug for UnsizedBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        BStr::new(&self.0).fmt(f)
    }
}
```

<br>

#### `#[musli(transparent)]`

This can only be used on variants which have a single field. It will cause that
field to define how that variant is encoded or decoded transparently without
being treated as a field.

<br>

#### `#[musli(default)]`

This defines the variant that will be used in case no other variant matches.
Only one such variant can be defined, and it must be empty. Anything stored in
the unknown variant is skipped over.

This can be used in enums which are externally, internally or adjacently tagged,
but not in ones which are [`#[musli(untagged)]`](#musliuntagged).

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Eq, Encode, Decode)]
enum Animal {
    Cat,
    Dog,
    #[musli(default)]
    Unknown,
}
```

Ignoring messages of an unknown type:

```rust
use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(tag = "type")]
enum Message {
    Ping { id: u32 },
    #[musli(default)]
    Unknown,
}

let message: Message = musli::json::from_str(r#"{"type":"Ping","id":1}"#)?;
assert_eq!(message, Message::Ping { id: 1 });

let message: Message = musli::json::from_str(r#"{"type":"Pong","at":[1,2]}"#)?;
assert_eq!(message, Message::Unknown);
Ok::<_, musli::json::Error>(())
```

<br>

## Field attributes

*Field attributes* are attributes which apply to each individual field either in
a `struct` or an `enum` variant. Like the uses of `#[musli(name = ..)]` here:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Struct {
    #[musli(Text, name = "other")]
    something: String,
    #[musli(skip, default = default_field)]
    skipped_field: u32,
}

fn default_field() -> u32 {
    42
}

#[derive(Encode, Decode)]
enum Enum {
    Variant {
        #[musli(Text, name = "other")]
        something: String,
    }
}
```

<br>

#### `#[musli(skip)]`

This attribute means that the entire field is skipped. If a field is decoded it
uses [`Default::default`] to construct the value. Other defaults can be
specified with [`#[musli(default = <path>)]`](#muslidefault--path).

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Person {
    name: String,
    #[musli(skip)]
    age: Option<u32>,
    #[musli(skip, default = default_country)]
    country: Option<String>,
}

fn default_country() -> Option<String> {
    Some(String::from("Earth"))
}
```

<br>

#### `#[musli(default [= <path>])]`

When a field is absent or disabled with `#[musli(skip)]`, this attribute
specifies that a default value should be used instead.

If `#[musli(default)]` is specified, the default value is constructed using
[`Default::default`].

If `#[musli(default = <path>)]` is specified, the default value is constructed
by calling the function at `<path>`.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Person {
    name: String,
    #[musli(default)]
    age: Option<u32>,
    #[musli(default = default_height)]
    height: Option<u32>,
    #[musli(skip, default = default_meaning)]
    meaning: u32,
}

fn default_height() -> Option<u32> {
    Some(180)
}

fn default_meaning() -> u32 {
    42
}
```

To also leave the field out when encoding if it is equal to its default, use
[`#[musli(skip_default)]`](#musliskip_default).

<br>

#### `#[musli(skip_default)]`

This is a shorthand for a field which is decoded as its default value when it
is absent, and which is left out when encoding if it is equal to that default
value. It implies [`#[musli(default)]`](#muslidefault--path), and replaces
pairing it with a matching [`#[musli(skip_encoding_if = <path>)]`][skip-if]
predicate.

If it is used alone, the default value is constructed using
[`Default::default`]. If it is combined with `#[musli(default = <path>)]`, the
default value is constructed by calling the function at `<path>` both when
decoding an absent field and when checking whether to skip encoding it, so the
two always agree.

The field type must implement [`PartialEq`], and [`Default`] unless a
`default = <path>` function is given. The default value is constructed every
time the field is encoded to compare against it, so the default function
should be cheap.

`#[musli(skip_default)]` cannot be combined with
[`#[musli(skip_encoding_if = <path>)]`][skip-if] or
[`#[musli(skip)]`](#musliskip), and it cannot be used in
[`#[musli(packed)]`](#muslipacked) or
[`#[musli(transparent)]`](#muslitransparent) containers since their fields are
identified by position or always present. Like other field attributes it can
be limited to one mode, such as `#[musli(Text, skip_default)]`.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Debug, PartialEq, Encode, Decode)]
struct Layout {
    name: String,
    // Left out if it is `0`, and decoded as `0` if absent.
    #[musli(skip_default)]
    offset: u32,
    // Left out if it is empty, and decoded as empty if absent.
    #[musli(skip_default)]
    tags: Vec<String>,
    // Left out if it is `3`, and decoded as `3` if absent. Note that `0` is
    // encoded, since it is not the default.
    #[musli(skip_default, default = default_columns)]
    columns: u32,
}

fn default_columns() -> u32 {
    3
}

let layout = Layout {
    name: String::from("main"),
    offset: 0,
    tags: Vec::new(),
    columns: 3,
};

let json = musli::json::to_string(&layout)?;
assert_eq!(json, r#"{"name":"main"}"#);
assert_eq!(musli::json::from_str::<Layout>(&json)?, layout);

let layout = Layout {
    columns: 0,
    ..layout
};

let json = musli::json::to_string(&layout)?;
assert_eq!(json, r#"{"name":"main","columns":0}"#);
assert_eq!(musli::json::from_str::<Layout>(&json)?, layout);
# Ok::<_, musli::json::Error>(())
```

<br>

#### `#[musli(flatten)]`

Inline the fields of a nested struct, map, `Option<T>`, or tagged/untagged enum
directly into the enclosing struct or enum variant.

When encoding, the flattened field's entries are written directly into the
enclosing map, and its `Encode::size_hint` is included in the enclosing map's
length hint. Formats which require a known map length (such as [`wire`],
[`descriptive`], and [`storage`]) work as long as every flattened field reports
a size hint; formats which do not require a length (such as JSON and SQLite
JSONB) also work with custom encoders that have no size hint.

When decoding, structs, `Option<T>`, smart pointers (`Box`, `Rc`, `Arc`),
maps (`BTreeMap`, `HashMap`), and `Value` implement [`DecodeFields`] so they
are decoded in a single pass without cloning the decoder or replaying entries.
This works across all map-capable formats, including [`storage`] when all
encoded fields belong to the struct or a flattened field.

Flattened enums and fields using custom decoders (`#[musli(with = ..)]`,
`#[musli(trace)]`) automatically fall back to replay decoding, skipping entries
already claimed by the enclosing struct or earlier flattened fields. Replay
decoding requires a format whose decoder supports [`Decoder::try_clone`] and
skipping unknown fields (such as JSON, SQLite JSONB, [`wire`], [`descriptive`],
`Value`, and CSV).

In [`Binary`] mode, fields default to integer indices starting at `0`, so a
flattened struct will collide with the enclosing struct's field indices unless
distinct names or `#[musli(name_all = "name")]` are used.

`#[musli(flatten)]` cannot be used in [`#[musli(packed)]`](#muslipacked) or
[`#[musli(transparent)]`](#muslitransparent) containers, and cannot be combined
with [`#[musli(skip)]`](#musliskip), [`#[musli(name = ..)]`](#musliname--value),
[`#[musli(pattern = ..)]`](#muslipattern--pat),
[`#[musli(default)]`](#muslidefault--path),
[`#[musli(skip_default)]`](#musliskip_default),
[`#[musli(bytes)]`](#muslibytes), or [`#[musli(packed)]`](#muslipacked-1).

<br>

##### Examples

```rust
use std::collections::BTreeMap;
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
struct Base {
    val: String,
}

#[derive(Debug, PartialEq, Encode, Decode)]
struct WithLanguage {
    language: String,
    #[musli(flatten)]
    base: Base,
    #[musli(flatten)]
    extra: BTreeMap<String, u32>,
}

let input = r#"{"extra_a":1,"val":"hello","language":"en","extra_b":2}"#;
let decoded: WithLanguage = musli::json::from_str(input)?;

assert_eq!(decoded.language, "en");
assert_eq!(decoded.base.val, "hello");
assert_eq!(decoded.extra.get("extra_a"), Some(&1));
assert_eq!(decoded.extra.get("extra_b"), Some(&2));
assert_eq!(decoded.extra.len(), 2);

let json = musli::json::to_string(&decoded)?;
assert_eq!(
    json,
    r#"{"language":"en","val":"hello","extra_a":1,"extra_b":2}"#
);
# Ok::<_, musli::json::Error>(())
```

<br>

#### `#[musli(name = ..)]`

This allows for renaming a field from its default value. It can take any value
(including complex ones) that can be serialized with the current encoding, such
as:

* `#[musli(name = 1)]`
* `#[musli(name = "Hello World")]`
* `#[musli(name = b"box\0")]`
* `#[musli(name = SomeStruct { field: 42 })]` (if `SomeStruct` implements
  [`Encode`] and [`Decode`] as appropriate).

If the type of the tag is ambiguous it can be explicitly specified through the
`#[musli(name(type = ..))]` variant or container attributes.

It is an error for two fields to have the same literal name. The exception is a
type which only implements [`Encode`], where fields can share a name if each of
them uses [`#[musli(skip_encoding_if = <path>)]`][skip-if]. This allows for
encoding one of several alternatives.

<br>

#### `#[musli(pattern = ..)]` or `#[musli(pattern = (<pat> | <pat2> | ..))]`

A pattern to match for decoding the given field.

This allows for more flexibility when decoding fields.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Struct {
    field1: u32,
    field2: u32,
    #[musli(Binary, pattern = 2..=4)]
    other: u32,
}
```

Multiple patterns are supported with parenthesis:

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Struct {
    field1: u32,
    field2: u32,
    #[musli(Binary, pattern = (2..=4 | 10..=20))]
    other: u32,
}
```

<br>

#### `#[musli(packed)]`

This specifies that encoding and decoding should happen through the
[`EncodePacked`] and [`DecodePacked`] traits, instead of the default [`Encode`]
and [`Decode`].

These traits contained implementations which are biased towards encoding the
field as a compact, non-future compatible pack. In essense, the fields are
encoded "one after another" without any metadata separating them. So for packed
fields, the order, types and number of the fields are important. Optional values
are subject to the same limitations as in a [packed container](#muslipacked).

<br>

##### Examples

```rust
use std::collections::VecDeque;

use musli::{Decode, Encode};

#[derive(Decode, Encode)]
struct Container {
    #[musli(packed)]
    tuple: (u32, u64),
    #[musli(packed)]
    array: [u32; 4],
}
```

<br>

#### `#[musli(bytes)]`

This specifies that encoding and decoding should happen through the
[`EncodeBytes`] and [`DecodeBytes`] traits, instead of the default [`Encode`]
and [`Decode`].

These traits contained implementations which are biased towards encoding the
field as an array of bytes.

A borrowed `&'de [u8]` is always decoded as bytes, but is only encoded as such
with this attribute. Formats which tell bytes from a sequence, such as
[`descriptive`] and [`wire`], can't decode the field without it:

```rust
use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Decode, Encode)]
struct Sequence<'de> {
    data: &'de [u8],
}

#[derive(Debug, PartialEq, Decode, Encode)]
struct Bytes<'de> {
    #[musli(bytes)]
    data: &'de [u8],
}

let out = musli::wire::to_vec(&Sequence { data: b"abc" })?;
let error = musli::wire::from_slice::<Sequence>(&out).unwrap_err();
assert!(error.to_string().contains("Expected length prefix for bytes, but got Sequence"));

let out = musli::wire::to_vec(&Bytes { data: b"abc" })?;
assert_eq!(musli::wire::from_slice::<Bytes>(&out)?, Bytes { data: b"abc" });
# Ok::<_, musli::wire::Error>(())
```

<br>

##### Examples

```rust
use std::collections::VecDeque;

use musli::{Decode, Encode};

#[derive(Decode, Encode)]
struct Container<'de> {
    #[musli(bytes)]
    vec: Vec<u8>,
    #[musli(bytes)]
    vec_deque: VecDeque<u8>,
    #[musli(bytes)]
    bytes: &'de [u8],
}
```

<br>

#### `#[musli(as = <path>)]`

Encode and decode the field in the mode `<path>`, instead of the mode of the
container.

This is needed in a [custom mode](#modes) when the type of the field does not
support it. Every type should support [`Binary`] and [`Text`], so using either
of them always works. Combine it with `#[musli(mode = <path>)]` to only change
the mode of the field in the custom mode.

To change the mode of every field, use
[`#[musli(as = <path>)]`](#muslias--path) on the container. This attribute
overrides it.

The mode also applies to everything inside of the field, and to the functions
used by `#[musli(with = <path>)]` and similar. If the field uses a type
parameter, the parameter has to support the mode which is specified instead of
the mode of the container. For generic types which contain each other, this might
have to be specified with `#[musli(bound = {..})]`.

The field has to be encoded and decoded in the same mode, so it is an error if
this is limited to one direction with `encode_only` or `decode_only`. This is
also the case if only one of [`Encode`] and [`Decode`] is derived.

<br>

##### Examples

```rust
use std::net::Ipv4Addr;

use musli::{Decode, Encode};

enum Packed {}

#[derive(Debug, PartialEq, Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Peer {
    #[musli(mode = Packed, as = Binary)]
    addr: Ipv4Addr,
    port: u16,
}

let encoding = musli::storage::Encoding::new().with_mode::<Packed>();

let peer = Peer {
    addr: Ipv4Addr::LOCALHOST,
    port: 8080,
};

let data = encoding.to_vec(&peer)?;
assert_eq!(encoding.from_slice::<Peer>(&data)?, peer);
# Ok::<_, musli::storage::Error>(())
```

<br>

#### `#[musli(with = <path>)]`

This specifies the path to a module to use instead of the fields default
[`Encode`] or [`Decode`] implementations.

It expects `encode` and `decode` function to be defined in the path being
specified.

This cannot be combined with `#[musli(packed)]`, `#[musli(bytes)]` or
`#[musli(trace)]` on the same field, unless one of them is limited to another
mode or to one of `encode_only` and `decode_only`.

<br>

##### Basic example

```rust
mod example {
    use musli::{Decode, Encode};

    #[derive(Decode, Encode)]
    struct Container {
        #[musli(with = self::module)]
        field: Field,
    }

    struct Field {
        /* internal */
    }

    mod module {
        use musli::{Decoder, Encoder};

        use super::Field;

        pub fn encode<E>(field: &Field, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder,
        {
            todo!()
        }

        pub fn decode<'de, D>(decoder: D) -> Result<Field, D::Error>
        where
            D: Decoder<'de>,
        {
            todo!()
        }
    }
}
```

<br>

##### Display and FromStr

[`musli::display`] encodes a field through its [`Display`] implementation and
decodes it through its [`FromStr`] implementation, which makes it a string on
the wire. This is useful for types defined in other crates, such as addresses
or timestamps. A string which does not parse is reported as a decoding error.

A `with` module applies to the type of the field as written, so an
`Option<T>` field uses [`musli::display::option`] instead. It encodes `None`
the same way as any other `Option<T>`, and can be combined with
`#[musli(default)]` and `#[musli(skip_encoding_if = Option::is_none)]`.

```rust
use std::net::Ipv4Addr;

use musli::{Decode, Encode};

#[derive(Debug, PartialEq, Encode, Decode)]
struct Host {
    #[musli(with = musli::display)]
    address: Ipv4Addr,
    #[musli(default, skip_encoding_if = Option::is_none, with = musli::display::option)]
    gateway: Option<Ipv4Addr>,
}

let host = Host { address: Ipv4Addr::new(10, 0, 0, 2), gateway: None };
let json = musli::json::to_string(&host)?;
assert_eq!(json, r#"{"address":"10.0.0.2"}"#);
assert_eq!(musli::json::from_str::<Host>(&json)?, host);

let gateway = Some(Ipv4Addr::new(10, 0, 0, 1));
let host = Host { address: Ipv4Addr::new(10, 0, 0, 2), gateway };
let json = musli::json::to_string(&host)?;
assert_eq!(json, r#"{"address":"10.0.0.2","gateway":"10.0.0.1"}"#);
assert_eq!(musli::json::from_str::<Host>(&json)?, host);

assert!(musli::json::from_str::<Host>(r#"{"address":"10.0.0"}"#).is_err());
Ok::<_, musli::json::Error>(())
```

For a type in your own crate which is always a string on the wire,
[`#[musli(display)]`](#muslidisplay) on the type does the same for every use
of it.

<br>

#### `#[musli(encode_with = <path>)]`

This specifies the path to a function to use instead of the fields default
[`Encode`] implementations.

<br>

##### Basic example

```rust
mod example {
    use musli::Encode;

    #[derive(Encode)]
    struct Container {
        #[musli(encode_with = self::module::encode)]
        field: Field,
    }

    struct Field {
        /* internal */
    }

    mod module {
        use musli::{Decoder, Encoder};

        use super::Field;

        pub fn encode<E>(field: &Field, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder,
        {
            todo!()
        }
    }
}
```

This can be very useful for types which have assymetric encoding options, like
for containers which are capable of projecting their data during encoding:


```rust
mod example {
    use musli::Encode;

    struct Person {
        name: String,
    }

    #[derive(Encode)]
    struct Container<'de> {
        #[musli(encode_with = self::module::encode)]
        field: &'de [Person],
    }

    mod module {
        use musli::{Decoder, Encoder};
        use musli::en::SequenceEncoder;

        use super::Person;

        pub fn encode<E>(people: &[Person], encoder: E) -> Result<(), E::Error>
        where
            E: Encoder,
        {
            encoder.encode_sequence_fn(people.len(), |seq| {
                for person in people {
                    seq.push(&person.name)?;
                }

                Ok(())
            })
        }
    }
}
```

<br>

#### `#[musli(decode_with = <path>)]`

This specifies the path to a function to use instead of the fields default
[`Decode`] implementations.

<br>

##### Basic example

```rust
mod example {
    use musli::Decode;

    #[derive(Decode)]
    struct Container {
        #[musli(decode_with = self::module::decode)]
        field: Field,
    }

    struct Field {
        /* internal */
    }

    mod module {
        use musli::Decoder;

        use super::Field;

        pub fn decode<'de, D>(decoder: D) -> Result<Field, D::Error>
        where
            D: Decoder<'de>,
        {
            todo!()
        }
    }
}
```

<br>

##### Generic implementation

```rust
mod example {
    use musli::{Decode, Encode};

    #[derive(Decode, Encode)]
    struct Container {
        #[musli(with = self::module)]
        field: Field<u32>,
    }

    struct Field<T> {
        value: T,
    }

    mod module {
        use musli::{Decoder, Encoder};

        use super::Field;

        pub fn encode<E, T>(field: &Field<T>, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder,
        {
            todo!()
        }

        pub fn decode<'de, D, T>(decoder: D) -> Result<Field<T>, D::Error>
        where
            D: Decoder<'de>,
        {
            todo!()
        }
    }
}
```

<br>

##### More complete example

```rust
mod example {
    use std::collections::HashSet;
    use musli::{Encode, Decode};

    pub struct CustomUuid(u128);

    #[derive(Encode, Decode)]
    struct Struct {
        #[musli(with = self::custom_uuid)]
        id: CustomUuid,
        #[musli(with = self::custom_set)]
        numbers: HashSet<u32>,
    }

    mod custom_uuid {
        use musli::{Context, Decode, Decoder, Encode, Encoder};

        use super::CustomUuid;

        pub fn encode<E>(uuid: &CustomUuid, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder,
        {
            uuid.0.encode(encoder)
        }

        pub fn decode<'de, D>(decoder: D) -> Result<CustomUuid, D::Error>
        where
            D: Decoder<'de>,
        {
            Ok(CustomUuid(decoder.decode()?))
        }
    }

    mod custom_set {
        use std::collections::HashSet;
        use std::hash::Hash;

        use musli::{Context, Decode, Decoder, Encode, Encoder};

        pub fn encode<E, T>(set: &HashSet<T>, encoder: E) -> Result<(), E::Error>
        where
            E: Encoder,
            T: Encode<E::Mode> + Eq + Hash,
        {
            encoder.encode(set)
        }

        pub fn decode<'de, D, T>(decoder: D) -> Result<HashSet<T>, D::Error>
        where
            D: Decoder<'de>,
            T: Decode<'de, D::Mode, D::Allocator> + Eq + Hash,
        {
            decoder.decode()
        }
    }
}
```

<br>

#### `#[musli(skip_encoding_if = <path>)]`

This adds a condition to skip encoding a field entirely if the condition is
true. This is very commonly used to skip over encoding `Option<T>` fields.

A skipped field is absent when decoding, so it is usually combined with
[`#[musli(default)]`](#muslidefault--path). If the condition is that the field
is equal to its default value, use
[`#[musli(skip_default)]`](#musliskip_default) instead, which does both.

This cannot be used in [`#[musli(packed)]`](#muslipacked) or
[`#[musli(transparent)]`](#muslitransparent) containers since their fields are
identified by position or always present.

<br>

##### Examples

```rust
use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Person {
    name: String,
    #[musli(skip_encoding_if = Option::is_none)]
    age: Option<u32>,
    #[musli(skip_encoding_if = Vec::is_empty)]
    numbers: Vec<u32>,
}
```

#### `#[musli(trace)]`

This causes the field to use the [`DecodeTrace`] / [`EncodeTrace`] when encoding
the field. This is left optional for types where enabling tracing for the field
requires extra traits to be implemented, such as `HashMap<K, V>` where we'd need
`K` to implement `fmt::Display`.

Without using the `trace` attribute below, the keys in the `values` field would
not be instrumented, so with a decoding error you'd see this:

```text
.values: not numeric (at bytes 15-16)
```

Instead of this (where `#[musli(trace)]` is enabled):

```text
.values[Hello]: not numeric (at bytes 15-16)
```

<br>

##### Examples

```rust
use std::collections::HashMap;

use musli::{Encode, Decode};

#[derive(Encode, Decode)]
struct Collection {
    #[musli(trace)]
    values: HashMap<String, u32>,
}
```

<br>

## Modes

If you've paid close attention to the [`Encode`] and [`Decode`] traits you might
notice that they have an extra parameter called `M`. This stands for "mode".

This parameter allows us to have different implementations of these traits for
the same type.

By default we implement two special modes, which each have subtly different
default behaviors:
* [`Binary`] and any other custom mode uses indexed fields, the equivalent of
  `#[musli(name(type = usize))]`.
* [`Text`] uses literal text fields by their name, the equivalent of
  `#[musli(name(type = str))]`.

When it comes to deriving these traits you can scope attributes to apply to any
mode including custom local ones. This is done using the `#[musli(mode = ..)]`
meta attribute like this:

```rust
use musli::{Encode, Decode};
use musli::mode::Binary;
use musli::json::Encoding;

#[derive(Encode, Decode)]
struct Person<'a> {
    #[musli(Text, name = "name")]
    not_name: &'a str,
    age: u32,
}

const TEXT: Encoding = Encoding::new();
const BINARY: Encoding<Binary> = Encoding::new().with_mode();

let named = TEXT.to_vec(&Person { not_name: "Aristotle", age: 61 })?;
assert_eq!(named.as_slice(), br#"{"name":"Aristotle","age":61}"#);

let indexed = BINARY.to_vec(&Person { not_name: "Plato", age: 84 })?;
assert_eq!(indexed.as_slice(), br#"{"0":"Plato","1":84}"#);
Ok::<_, musli::json::Error>(())
```

So the `#[musli(mode)]` attribute is supported in any position. And any of its
sibling attributes will be added to the given *alternative* mode, rather the
[default mode].

Every type should support [`Binary`] and [`Text`]. A custom mode is only
supported by types which mention it, and by containers like `Vec<T>` which pass
it on to what they contain. To use any other type in a custom mode, specify which
mode to use instead with [`#[musli(as = <path>)]`](#muslias--path-1):

```rust
use std::net::Ipv4Addr;

use musli::{Decode, Encode};

enum Packed {}

#[derive(Encode, Decode)]
#[musli(mode = Packed, packed)]
struct Peer {
    #[musli(mode = Packed, as = Binary)]
    addr: Ipv4Addr,
}
```

Apart from types defined in other crates, this is needed for network addresses,
paths, OS strings, `Result<T, U>`, and fields using `musli::serde`.

If this applies to most fields, specify the mode once with
[`#[musli(as = <path>)]`](#muslias--path) on the container instead.

<br>

### Generic modes

A custom mode can have parameters, such as one which changes a few details of
either default mode. Every mode which is used has to be specified, since a derive
only implements the modes which are mentioned:

```rust
use std::marker::PhantomData;

use musli::mode::{Binary, Text};
use musli::{Decode, Encode};

/// Used to communicate with peers which expect an older model.
struct OlderPeers<M>(PhantomData<M>);

#[derive(Encode, Decode)]
#[musli(mode = OlderPeers<Binary>, as = Binary)]
#[musli(mode = OlderPeers<Text>, name_all = "name", as = Text)]
struct Person {
    #[musli(mode = OlderPeers<Text>, name = "nick")]
    name: String,
    #[musli(mode = OlderPeers<Binary>, skip)]
    #[musli(mode = OlderPeers<Text>, skip)]
    age: u32,
}

let person = Person { name: String::from("Plato"), age: 84 };

let older = musli::json::Encoding::new().with_mode::<OlderPeers<Text>>();
assert_eq!(older.to_string(&person)?, r#"{"nick":"Plato"}"#);
assert_eq!(musli::json::to_string(&person)?, r#"{"name":"Plato","age":84}"#);

let older = musli::json::Encoding::new().with_mode::<OlderPeers<Binary>>();
assert_eq!(older.to_string(&person)?, r#"{"0":"Plato"}"#);
# Ok::<_, musli::json::Error>(())
```

`Binary` and `Text` do not have to be imported when they are the whole path, like
in `as = Binary`. As a parameter they are resolved like any other type, so
`as = OlderPeers<Binary>` needs `Binary` to be in scope.

<br>

## Enum representations

Müsli supports the following enum representations, which mimics the ones
supported by *serde*:

* Externally tagged (*default*).
* Internally tagged when `#[musli(tag = ..)]` is specified on the enum.
* Adjacently tagged when both `#[musli(tag = ..)]` and `#[musli(content)]` are
  specified.

<br>

### Externally tagged

```rust
# use musli::{Encode, Decode};
# #[derive(Encode, Decode)] struct Params;
# #[derive(Encode, Decode)] struct Value;
#[derive(Encode, Decode)]
enum Message {
    Request { id: String, method: String, params: Params },
    Response { id: String, result: Value },
}
```

When an enum is externally tagged it is represented by a single field indicating
the variant of the enum.

```json
{"Request": {"id": "...", "method": "...", "params": {...}}}
```

This is the most portable representation and is supported by most formats. It
has special support in the [`Encoder`] and [`Decoder`] traits through
[`Encoder::encode_variant`] and [`Decoder::decode_variant`].

Conceptually this can be considered as a "pair", where the variant tag can be
extracted from the format before the variant is decoded.

<br>

### Internally tagged

```rust
# use musli::{Encode, Decode};
# #[derive(Encode, Decode)] struct Params;
# #[derive(Encode, Decode)] struct Value;
#[derive(Encode, Decode)]
#[musli(tag = "type")]
enum Message {
    Request { id: String, method: String, params: Params },
    Response { id: String, result: Value },
}
```

In JSON, the `Message::Request` would be represented as:

```json
{"type": "Request", "id": "...", "method": "...", "params": {...}}
```

This is only supported by formats which are *self descriptive*, which is a
requirement for the format to be buffered through [`Decoder::decode_buffer`].

It is necessary to buffer the value, since we need to inspect the fields of a
map for the field corresponding to the `tag`, and then use this to determine
which decoder implementation to call.

<br>

### Adjacently tagged

```rust
# use musli::{Encode, Decode};
# #[derive(Encode, Decode)] struct Params;
# #[derive(Encode, Decode)] struct Value;
#[derive(Encode, Decode)]
#[musli(tag = "type", content = "data")]
enum Message {
    Request { id: String, method: String, params: Params },
    Response { id: String, result: Value },
}
```

In JSON, the `Message::Request` would be represented as:

```json
{"type": "Request", "data": {"id": "...", "method": "...", "params": {...}}}
```

This is only supported by formats which are *self descriptive*, which is a
requirement for the format to be buffered through [`Decoder::decode_buffer`].

It is necessary to buffer the value, since we need to inspect the fields of a
map for the field corresponding to the `tag`, and then use this to determine
which decoder implementation to call.

[`Binary`]: <https://docs.rs/musli/latest/musli/mode/enum.Binary.html>
[`Decode`]: <https://docs.rs/musli/latest/musli/trait.Decode.html>
[`Default`]: <https://doc.rust-lang.org/core/default/trait.Default.html>
[`DecodeBytes`]: <https://docs.rs/musli/latest/musli/de/trait.DecodeBytes.html>
[`DecodeFields`]: <https://docs.rs/musli/latest/musli/de/trait.DecodeFields.html>
[`DecodePacked`]: <https://docs.rs/musli/latest/musli/de/trait.DecodePacked.html>
[`Decoder::decode_buffer`]: <https://docs.rs/musli/latest/musli/trait.Decoder.html#method.decode_buffer>
[`Decoder::decode_variant`]: <https://docs.rs/musli/latest/musli/trait.Decoder.html#method.decode_variant>
[`Decoder::try_clone`]: <https://docs.rs/musli/latest/musli/trait.Decoder.html#method.try_clone>
[`Decoder`]: <https://docs.rs/musli/latest/musli/trait.Decoder.html>
[`DecodeTrace`]: <https://docs.rs/musli/latest/musli/trait.DecodeTrace.html>
[`descriptive`]: <https://docs.rs/musli/latest/musli/descriptive/index.html>
[`Display`]: <https://doc.rust-lang.org/core/fmt/trait.Display.html>
[`Drop`]: <https://doc.rust-lang.org/std/ops/trait.Drop.html>
[`Encode`]: <https://docs.rs/musli/latest/musli/trait.Encode.html>
[`Global`]: <https://docs.rs/musli/latest/musli/alloc/struct.Global.html>
[`EncodeBytes`]: <https://docs.rs/musli/latest/musli/en/trait.EncodeBytes.html>
[`EncodePacked`]: <https://docs.rs/musli/latest/musli/en/trait.EncodePacked.html>
[`Encoder::encode_variant`]: <https://docs.rs/musli/latest/musli/trait.Encoder.html#method.encode_variant>
[`Encoder`]: <https://docs.rs/musli/latest/musli/trait.Encoder.html>
[`EncodeTrace`]: <https://docs.rs/musli/latest/musli/en/trait.EncodeTrace.html>
[`FromStr`]: <https://doc.rust-lang.org/core/str/trait.FromStr.html>
[`packed`]: <https://docs.rs/musli/latest/musli/packed/index.html>
[`PartialEq`]: <https://doc.rust-lang.org/core/cmp/trait.PartialEq.html>
[`musli::display`]: <https://docs.rs/musli/latest/musli/display/index.html>
[`musli::display::option`]: <https://docs.rs/musli/latest/musli/display/option/index.html>
[`musli::is_bitwise_decode`]: https://docs.rs/musli/latest/musli/fn.is_bitwise_decode.html
[`musli::is_bitwise_encode`]: https://docs.rs/musli/latest/musli/fn.is_bitwise_encode.html
[`storage`]: <https://docs.rs/musli/latest/musli/storage/index.html>
[`String<Global>`]: <https://docs.rs/musli/latest/musli/alloc/struct.String.html>
[`Text`]: <https://docs.rs/musli/latest/musli/mode/enum.Text.html>
[`Value<Global>`]: <https://docs.rs/musli/latest/musli/value/struct.Value.html>
[`Vec<T, Global>`]: <https://docs.rs/musli/latest/musli/alloc/struct.Vec.html>
[`wire`]: <https://docs.rs/musli/latest/musli/wire/index.html>
[default mode]: <https://docs.rs/musli/latest/musli/mode/enum.Binary.html>
[skip-if]: #musliskip_encoding_if--path
[repr-rust]: <https://doc.rust-lang.org/nomicon/repr-rust.html>
