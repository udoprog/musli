//! Helper macros for use with Musli.

use core::fmt;

/// Helper used to format bytes for error messages.
#[cfg_attr(doc_cfg, doc(cfg(feature = "test")))]
#[repr(transparent)]
pub struct FormatBytes([u8]);

impl FormatBytes {
    /// Construct a new `FormatBytes` wrapper.
    pub fn new(bytes: &[u8]) -> &Self {
        // SAFETY: This is safe as we are just wrapping a byte slice.
        unsafe { &*(bytes as *const [u8] as *const FormatBytes) }
    }
}

impl fmt::Display for FormatBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "b\"")?;

        for chunk in self.0.utf8_chunks() {
            f.write_str(chunk.valid())?;

            for &b in chunk.invalid() {
                write!(f, "\\x{b:02x}")?;
            }
        }

        write!(f, "\" (0-{})", self.0.len())?;
        Ok(())
    }
}

#[cfg(feature = "alloc")]
macro_rules! test_include_if {
    (#[musli_value] => $($rest:tt)*) => { $($rest)* };
    (#[json] => $($_:tt)*) => {};
    (=> $($_:tt)*) => {};
}

#[cfg(feature = "alloc")]
pub(crate) use test_include_if;

#[cfg(feature = "alloc")]
macro_rules! test_include_if_json {
    (#[json] => $($rest:tt)*) => { $($rest)* };
    (#[musli_value] => $($_:tt)*) => {};
    (=> $($_:tt)*) => {};
}

#[cfg(feature = "alloc")]
pub(crate) use test_include_if_json;

#[doc(hidden)]
#[macro_export]
macro_rules! __test_include_if_json_format {
    (json => $($rest:tt)*) => { $($rest)* };
    ($_:ident => $($_rest:tt)*) => {};
}

/// Generate test functions which provides rich diagnostics when they fail.
macro_rules! test_fns {
    ($mode:ident, $what:expr $(, $(#[$option:ident])*)?) => {
        /// Roundtrip encode the given value.
        #[doc(hidden)]
        #[track_caller]
        #[cfg(feature = "alloc")]
        pub fn rt<T, M>(value: T) -> T
        where
            T: $crate::en::Encode<M> + $crate::de::DecodeOwned<M, $crate::alloc::Global>,
            T: ::core::fmt::Debug + ::core::cmp::PartialEq,
            M: 'static,
        {
            use ::core::any::type_name;
            use $crate::macros::support;

            let encoding = super::Encoding::new().with_mode::<M>();
            let mode = type_name::<M>();
            let ty = type_name::<T>();
            let cx = $crate::context::new().with_trace().with_type();

            let out = match encoding.to_vec_with(&cx, &value) {
                Ok(out) => out,
                Err(..) => support::fail_encode($what, mode, ty, &cx.report()),
            };

            let immutable_decoded: T = match encoding.from_slice_with(&cx, out.as_slice()) {
                Ok(decoded) => decoded,
                Err(..) => support::fail_decode($what, mode, ty, "decode", &value, &out, &cx.report()),
            };

            if immutable_decoded != value {
                support::fail_mismatch($what, mode, ty, "roundtrip", &immutable_decoded, &value, None);
            }

            let mut cursor = out.as_slice();

            // NB: the mutable reference is load-bearing: `&[u8]` is `Copy`,
            // so passing the cursor by value would not test its advancement.
            #[allow(clippy::needless_borrows_for_generic_args)]
            let decoded: T = match encoding.decode_with(&cx, &mut cursor) {
                Ok(decoded) => decoded,
                Err(..) => support::fail_decode_cursor(
                    $what,
                    mode,
                    ty,
                    &value,
                    &out,
                    cursor,
                    &cx.report(),
                ),
            };

            if decoded != value {
                support::fail_mismatch(
                    $what,
                    mode,
                    ty,
                    "mutable byte cursor roundtrip",
                    &decoded,
                    &value,
                    Some(&out),
                );
            }

            if !cursor.is_empty() {
                support::fail_not_exhausted($what, mode, ty, &value, &out, cursor);
            }

            $crate::macros::test_include_if_json! {
                $($(#[$option])*)* =>
                let string = match ::core::str::from_utf8(&out) {
                    Ok(string) => string,
                    Err(error) => support::fail_invalid_utf8($what, mode, ty, &value, &out, &error),
                };

                let mut cursor = string;

                // NB: the mutable reference is load-bearing: `&str` is `Copy`,
                // so passing the cursor by value would not test its advancement.
                #[allow(clippy::needless_borrows_for_generic_args)]
                let decoded: T = match encoding.decode_with(&cx, &mut cursor) {
                    Ok(decoded) => decoded,
                    Err(..) => support::fail_decode_str_cursor(
                        $what,
                        mode,
                        ty,
                        &value,
                        &out,
                        cursor,
                        &cx.report(),
                    ),
                };

                if decoded != value {
                    support::fail_mismatch(
                        $what,
                        mode,
                        ty,
                        "mutable string cursor roundtrip",
                        &decoded,
                        &value,
                        Some(&out),
                    );
                }

                if !cursor.is_empty() {
                    support::fail_str_not_exhausted($what, mode, ty, &value, &out, cursor);
                }
            }

            $crate::macros::test_include_if! {
                $($(#[$option])*)* =>
                let value_encoding = crate::value::Encoding::new().with_mode::<M>();

                let value_decode: $crate::value::Value<$crate::alloc::Global> = match encoding.from_slice_with(&cx, out.as_slice()) {
                    Ok(decoded) => decoded,
                    Err(..) => support::fail_decode(
                        $what,
                        mode,
                        ty,
                        "decode to value type",
                        &value,
                        &out,
                        &cx.report(),
                    ),
                };

                let value_decoded: T = match value_encoding.decode_with(&cx, &value_decode) {
                    Ok(decoded) => decoded,
                    Err(..) => support::fail_value_decode(
                        $what,
                        mode,
                        ty,
                        &value,
                        &out,
                        &value_decode,
                        &cx.report(),
                    ),
                };

                if value_decoded != value {
                    support::fail_mismatch(
                        $what,
                        mode,
                        ty,
                        "musli-value roundtrip",
                        &value_decoded,
                        &value,
                        None,
                    );
                }
            }

            immutable_decoded
        }

        /// Encode and then decode the given value once.
        #[doc(hidden)]
        #[track_caller]
        #[cfg(feature = "alloc")]
        pub fn decode<'de, T, U, M>(value: T, out: &'de mut rust_alloc::vec::Vec<u8>, expected: &U) -> U
        where
            T: $crate::en::Encode<M>,
            T: ::core::fmt::Debug + ::core::cmp::PartialEq,
            U: $crate::de::Decode<'de, M, $crate::alloc::Global>,
            U: ::core::fmt::Debug + ::core::cmp::PartialEq,
            M: 'static,
        {
            use ::core::any::type_name;
            use $crate::macros::support;

            let encoding = super::Encoding::new().with_mode::<M>();
            let mode = type_name::<M>();
            let cx = $crate::context::new().with_trace().with_type();

            out.clear();

            if encoding.to_writer_with(&cx, &mut *out, &value).is_err() {
                support::fail_encode($what, mode, type_name::<T>(), &cx.report());
            }

            let ty = type_name::<U>();

            let immutable_actual: U = match encoding.from_slice_with(&cx, &*out) {
                Ok(decoded) => decoded,
                Err(..) => support::fail_decode($what, mode, ty, "decode", &value, &*out, &cx.report()),
            };

            if immutable_actual != *expected {
                support::fail_mismatch(
                    $what,
                    mode,
                    ty,
                    "decoded value",
                    &immutable_actual,
                    expected,
                    Some(&*out),
                );
            }

            let mut cursor = out.as_slice();

            // NB: the mutable reference is load-bearing: `&[u8]` is `Copy`,
            // so passing the cursor by value would not test its advancement.
            #[allow(clippy::needless_borrows_for_generic_args)]
            let actual: U = match encoding.decode_with(&cx, &mut cursor) {
                Ok(decoded) => decoded,
                Err(..) => support::fail_decode_cursor(
                    $what,
                    mode,
                    ty,
                    &value,
                    &*out,
                    cursor,
                    &cx.report(),
                ),
            };

            if actual != *expected {
                support::fail_mismatch(
                    $what,
                    mode,
                    ty,
                    "mutable byte cursor decoded value",
                    &actual,
                    expected,
                    Some(&*out),
                );
            }

            if !cursor.is_empty() {
                support::fail_not_exhausted($what, mode, ty, &value, &*out, cursor);
            }

            $crate::macros::test_include_if_json! {
                $($(#[$option])*)* =>
                let string = match ::core::str::from_utf8(&*out) {
                    Ok(string) => string,
                    Err(error) => support::fail_invalid_utf8($what, mode, ty, &value, &*out, &error),
                };

                let mut cursor = string;

                // NB: the mutable reference is load-bearing: `&str` is `Copy`,
                // so passing the cursor by value would not test its advancement.
                #[allow(clippy::needless_borrows_for_generic_args)]
                let actual: U = match encoding.decode_with(&cx, &mut cursor) {
                    Ok(decoded) => decoded,
                    Err(..) => support::fail_decode_str_cursor(
                        $what,
                        mode,
                        ty,
                        &value,
                        &*out,
                        cursor,
                        &cx.report(),
                    ),
                };

                if actual != *expected {
                    support::fail_mismatch(
                        $what,
                        mode,
                        ty,
                        "mutable string cursor decoded value",
                        &actual,
                        expected,
                        Some(&*out),
                    );
                }

                if !cursor.is_empty() {
                    support::fail_str_not_exhausted($what, mode, ty, &value, &*out, cursor);
                }
            }

            immutable_actual
        }

        /// Encode a value to bytes.
        #[doc(hidden)]
        #[track_caller]
        #[cfg(feature = "alloc")]
        pub fn to_vec<T, M>(value: T) -> rust_alloc::vec::Vec<u8>
        where
            T: $crate::en::Encode<M>,
            M: 'static,
        {
            use ::core::any::type_name;

            let encoding = super::Encoding::new().with_mode::<M>();

            $crate::alloc::default(|alloc| {
                let cx = $crate::context::new_in(alloc).with_trace().with_type();

                match encoding.to_vec_with(&cx, &value) {
                    Ok(out) => out,
                    Err(..) => $crate::macros::support::fail_encode(
                        $what,
                        type_name::<M>(),
                        type_name::<T>(),
                        &cx.report(),
                    ),
                }
            })
        }
    }
}

pub(crate) use test_fns;

/// Assert that expression `$expr` can be roundtrip encoded using the encodings
/// specified by `$support`.
///
/// This demands that encoding and subsequently decoding `$expr` through any
/// formats results in a value that can be compared using [`PartialEq`] to
/// `$expr`.
///
/// This can be used to test upgrade stable formats.
///
/// The `$support` parameter is one of:
/// * `full` - All formats are tested.
/// * `no_json` - All formats except JSON and JSONB are tested.
/// * `descriptive` - All fully self-descriptive formats are tested.
/// * `json` - Only JSON is tested.
/// * `sqlite_jsonb` - Only SQLite JSONB is tested.
/// * `upgrade_stable` - Only upgrade-stable formats are tested.
///
/// Extra tests can be specified using the `$extra` parameter:
/// * `json = <expected>` - Assert that the JSON encoding of `$expr` matched
///   exactly `$expected`.
///
/// # Examples
///
/// ```
/// use musli::{Decode, Encode};
///
/// #[derive(Debug, PartialEq, Encode, Decode)]
/// struct Version1 {
///     name: String,
/// }
///
/// #[derive(Debug, PartialEq, Encode, Decode)]
/// struct Person {
///     name: String,
///     #[musli(default)]
///     age: Option<u32>,
/// }
///
/// musli::macros::assert_roundtrip_eq! {
///     full,
///     Person {
///         name: String::from("Aristotle"),
///         age: Some(61),
///     },
///     json = r#"{"name":"Aristotle","age":61}"#,
/// };
/// ```
#[cfg_attr(doc_cfg, doc(cfg(feature = "test")))]
#[macro_export]
macro_rules! assert_roundtrip_eq {
    ($support:ident, $expr:expr $(, $($extra:tt)*)?) => {{
        let expected = $expr;

        macro_rules! inner {
            ($name:ident, $mode:ident) => {{
                let actual = $crate::$name::test::rt::<_, $crate::mode::$mode>($expr);
                if actual != expected {
                    $crate::macros::support::fail_roundtrip(
                        stringify!($name),
                        &actual,
                        &expected,
                    );
                }
            }}
        }

        $crate::macros::__test_matrix!($support, inner);
        $crate::macros::support::musli_value_rt($expr);
        $crate::macros::__test_extra!($expr $(, $($extra)*)*);
        expected
    }};
}

pub use assert_roundtrip_eq;

/// Assert that expression `$expr` can be roundtrip borrowed encoded using the
/// encodings specified by `$support`.
///
/// This demands that encoding and subsequently decoding `$expr` through any
/// formats results in a value that can be compared using [`PartialEq`] to
/// `$expr`.
///
/// This can be used to test upgrade stable formats.
///
/// The `$support` parameter is one of:
/// * `full` - All formats are tested.
/// * `no_json` - All formats except JSON and JSONB are tested.
/// * `descriptive` - All fully self-descriptive formats are tested.
/// * `json` - Only JSON is tested.
/// * `sqlite_jsonb` - Only SQLite JSONB is tested.
/// * `upgrade_stable` - Only upgrade-stable formats are tested.
///
/// Extra tests can be specified using the `$extra` parameter:
/// * `json = <expected>` - Assert that the JSON encoding of `$expr` matched
///   exactly `$expected`.
///
/// # Examples
///
/// ```
/// use musli::{Decode, Encode};
///
/// #[derive(Debug, PartialEq, Encode, Decode)]
/// struct Version1 {
///     name: String,
/// }
///
/// #[derive(Debug, PartialEq, Encode, Decode)]
/// struct Person<'de> {
///     name: &'de str,
///     #[musli(default)]
///     age: Option<u32>,
/// }
///
/// musli::macros::assert_roundtrip_borrowed_eq! {
///     full,
///     Person {
///         name: "Aristotle",
///         age: Some(61),
///     }
/// };
/// ```
#[cfg_attr(doc_cfg, doc(cfg(feature = "test")))]
#[macro_export]
macro_rules! assert_roundtrip_borrowed_eq {
    ($support:ident, $name:ident $(::$variant:ident)? { $($body:tt)* } $(, $($extra:tt)*)?) => {{
        macro_rules! inner {
            ($framework:ident, $mode:ident) => {{
                let framework = stringify!($framework);
                let mode = stringify!($mode);
                let ty = stringify!($name $(::$variant)*);
                let encoding = musli::$framework::Encoding::new().with_mode::<musli::mode::$mode>();

                let value = $name $(::$variant)* { $($body)* };
                let cx = $crate::context::new().with_trace().with_type();

                let bytes = match encoding.to_vec_with(&cx, &value) {
                    Ok(out) => out,
                    Err(..) => $crate::macros::support::fail_encode(framework, mode, ty, &cx.report()),
                };

                let immutable_decoded: $name<'_> = match encoding.from_slice_with(&cx, &bytes) {
                    Ok(out) => out,
                    Err(..) => $crate::macros::support::fail_decode(framework, mode, ty, "decode", &value, &bytes, &cx.report()),
                };

                if value != immutable_decoded {
                    $crate::macros::support::fail_mismatch(framework, mode, ty, "roundtrip", &immutable_decoded, &value, None);
                }

                let mut cursor = bytes.as_slice();

                // NB: the mutable reference is load-bearing: `&[u8]` is `Copy`,
                // so passing the cursor by value would not test its advancement.
                #[allow(clippy::needless_borrows_for_generic_args)]
                let decoded: $name<'_> = match encoding.decode_with(&cx, &mut cursor) {
                    Ok(out) => out,
                    Err(..) => $crate::macros::support::fail_decode_cursor(framework, mode, ty, &value, &bytes, cursor, &cx.report()),
                };

                if value != decoded {
                    $crate::macros::support::fail_mismatch(framework, mode, ty, "mutable byte cursor roundtrip", &decoded, &value, Some(&bytes));
                }

                if !cursor.is_empty() {
                    $crate::macros::support::fail_not_exhausted(framework, mode, ty, &value, &bytes, cursor);
                }

                $crate::__test_include_if_json_format! {
                    $framework =>
                    let string = match ::core::str::from_utf8(&bytes) {
                        Ok(string) => string,
                        Err(error) => $crate::macros::support::fail_invalid_utf8(framework, mode, ty, &value, &bytes, &error),
                    };

                    let mut cursor = string;

                    // NB: the mutable reference is load-bearing: `&str` is `Copy`,
                    // so passing the cursor by value would not test its advancement.
                    #[allow(clippy::needless_borrows_for_generic_args)]
                    let decoded: $name<'_> = match encoding.decode_with(&cx, &mut cursor) {
                        Ok(out) => out,
                        Err(..) => $crate::macros::support::fail_decode_str_cursor(framework, mode, ty, &value, &bytes, cursor, &cx.report()),
                    };

                    if value != decoded {
                        $crate::macros::support::fail_mismatch(framework, mode, ty, "mutable string cursor roundtrip", &decoded, &value, Some(&bytes));
                    }

                    if !cursor.is_empty() {
                        $crate::macros::support::fail_str_not_exhausted(framework, mode, ty, &value, &bytes, cursor);
                    }
                }
            }}
        }

        $crate::macros::__test_matrix!($support, inner);
    }};
}

pub use assert_roundtrip_borrowed_eq;

/// Assert that expression `$expr` can decode to expression `$expected` using
/// the encodings specified by `$support`.
///
/// This can be used to test upgrade stable formats.
///
/// The `$support` parameter is one of:
/// * `full` - All formats are tested.
/// * `no_json` - All formats except JSON and JSONB are tested.
/// * `descriptive` - All fully self-descriptive formats are tested.
/// * `json` - Only JSON is tested.
/// * `sqlite_jsonb` - Only SQLite JSONB is tested.
/// * `upgrade_stable` - Only upgrade-stable formats are tested.
///
/// Extra tests can be specified using the `$extra` parameter:
/// * `json = <expected>` - Assert that the JSON encoding of `$expr` matched
///   exactly `$expected`.
///
/// # Examples
///
/// ```
/// use musli::{Decode, Encode};
///
/// #[derive(Debug, PartialEq, Encode, Decode)]
/// struct Version1 {
///     name: String,
/// }
///
/// #[derive(Debug, PartialEq, Encode, Decode)]
/// struct Version2 {
///     name: String,
///     #[musli(default)]
///     age: Option<u32>,
/// }
///
/// // Only upgrade stable formats can remove an existing field since they need
/// // to know how to skip it over.
/// musli::macros::assert_decode_eq! {
///     upgrade_stable,
///     Version2 {
///         name: String::from("Aristotle"),
///         age: Some(61),
///     },
///     Version1 {
///         name: String::from("Aristotle"),
///     },
///     json = r#"{"name":"Aristotle","age":61}"#,
/// };
///
/// // Every supported format can add a new field which has a default value.
/// musli::macros::assert_decode_eq! {
///     full,
///     Version1 {
///         name: String::from("Aristotle"),
///     },
///     Version2 {
///         name: String::from("Aristotle"),
///         age: None,
///     },
///     json = r#"{"name":"Aristotle"}"#,
/// };
/// ```
#[cfg_attr(doc_cfg, doc(cfg(feature = "test")))]
#[macro_export]
macro_rules! assert_decode_eq {
    ($support:ident, $expr:expr, $expected:expr $(, $($extra:tt)*)?) => {{
        let mut bytes = $crate::macros::support::Vec::<u8>::new();

        macro_rules! decode {
            ($name:ident, $mode:ident) => {{
                $crate::$name::test::decode::<_, _, $crate::mode::$mode>($expr, &mut bytes, &$expected);
            }}
        }

        $crate::macros::__test_matrix!($support, decode);
        $crate::macros::__test_extra!($expr $(, $($extra)*)*);
    }};
}

pub use assert_decode_eq;

#[doc(hidden)]
#[macro_export]
macro_rules! __test_extra {
    ($expr:expr $(,)?) => {};

    ($expr:expr, json = $json_expected:expr $(, $($extra:tt)*)?) => {{
        let json = $crate::json::test::to_vec::<_, $crate::mode::Text>($expr);
        $crate::macros::support::assert_json_eq(json, &$json_expected);

        $crate::macros::__test_extra!($expr $(, $($extra)*)*);
    }};

    ($expr:expr, json_binary = $json_expected:expr $(, $($extra:tt)*)?) => {{
        let json = $crate::json::test::to_vec::<_, $crate::mode::Binary>($expr);
        $crate::macros::support::assert_json_eq(json, &$json_expected);

        $crate::macros::__test_extra!($expr $(, $($extra)*)*);
    }};
}

pub use __test_extra;

#[doc(hidden)]
#[macro_export]
macro_rules! __test_matrix {
    (full, $call:path) => {
        $call!(storage, Binary);
        $call!(storage, Text);
        $call!(packed, Binary);
        $call!(wire, Binary);
        $call!(wire, Text);
        $call!(descriptive, Binary);
        $call!(descriptive, Text);
        $call!(json, Text);
        $call!(sqlite_jsonb, Text);
    };

    (not_packed, $call:path) => {
        $call!(storage, Binary);
        $call!(wire, Binary);
        $call!(descriptive, Binary);
        $call!(json, Text);
        $call!(sqlite_jsonb, Text);
    };

    (text_mode, $call:path) => {
        $call!(storage, Text);
        $call!(wire, Text);
        $call!(descriptive, Text);
        $call!(json, Text);
        $call!(sqlite_jsonb, Text);
    };

    (storage, $call:path) => {
        $call!(storage, Binary);
    };

    (wire, $call:path) => {
        $call!(wire, Binary);
    };

    (binary_mode, $call:path) => {
        $call!(storage, Binary);
        $call!(packed, Binary);
        $call!(wire, Binary);
        $call!(descriptive, Binary);
        $call!(json, Binary);
        $call!(sqlite_jsonb, Binary);
    };

    (no_json, $call:path) => {
        $call!(storage, Binary);
        $call!(packed, Binary);
        $call!(wire, Binary);
        $call!(descriptive, Binary);
    };

    (descriptive, $call:path) => {
        $call!(descriptive, Binary);
        $call!(json, Text);
        $call!(sqlite_jsonb, Text);
    };

    (json, $call:path) => {
        $call!(json, Text);
    };

    (sqlite_jsonb, $call:path) => {
        $call!(sqlite_jsonb, Text);
    };

    (packed, $call:path) => {
        $call!(packed, Binary);
    };

    (upgrade_stable, $call:path) => {
        $call!(wire, Binary);
        $call!(descriptive, Binary);
        $call!(json, Text);
        $call!(sqlite_jsonb, Text);
    };
}

pub use __test_matrix;

#[doc(hidden)]
#[cfg(feature = "alloc")]
pub mod support {
    use core::fmt;

    pub use rust_alloc::vec::Vec;

    use crate::alloc::Global;
    use crate::macros::FormatBytes;
    use crate::mode::Binary;
    use crate::value::{self, Value};
    use crate::{Decode, Encode};

    #[track_caller]
    pub fn musli_value_rt<T>(expected: T)
    where
        T: Encode<Binary> + for<'de> Decode<'de, Binary, Global>,
        T: PartialEq + fmt::Debug,
    {
        let value: Value<_> = match value::encode(&expected) {
            Ok(value) => value,
            Err(error) => fail_encode("value", "Binary", core::any::type_name::<T>(), &error),
        };
        let actual: T = match value::decode(&value) {
            Ok(actual) => actual,
            Err(error) => fail_value_decode(
                "value",
                "Binary",
                core::any::type_name::<T>(),
                &expected,
                &[],
                &value,
                &error,
            ),
        };
        if actual != expected {
            fail_roundtrip("value", &actual, &expected);
        }
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn assert_json_eq(json: Vec<u8>, expected: &str) {
        let string =
            rust_alloc::string::String::from_utf8(json).expect("Encoded JSON is not valid utf-8");

        assert_eq!(
            string, expected,
            "json: encoded json does not match expected value"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_roundtrip(name: &str, actual: &dyn fmt::Debug, expected: &dyn fmt::Debug) -> ! {
        panic!(
            "{name}: roundtripped value does not match expected\n  left: {actual:?}\n right: {expected:?}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_encode(what: &str, mode: &str, ty: &str, error: &dyn fmt::Display) -> ! {
        panic!("{what} ({mode}): {ty}: failed to encode:\n{error}");
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_decode(
        what: &str,
        mode: &str,
        ty: &str,
        stage: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        error: &dyn fmt::Display,
    ) -> ! {
        let out = FormatBytes::new(bytes);
        panic!(
            "{what} ({mode}): {ty}: failed to {stage}:\nValue: {value:?}\nBytes: {out}\n{error}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_decode_cursor(
        what: &str,
        mode: &str,
        ty: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        remainder: &[u8],
        error: &dyn fmt::Display,
    ) -> ! {
        let out = FormatBytes::new(bytes);
        let remainder = FormatBytes::new(remainder);
        panic!(
            "{what} ({mode}): {ty}: failed to decode mutable byte cursor:\nValue: {value:?}\nBytes: {out}\nRemainder: {remainder}\n{error}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_decode_str_cursor(
        what: &str,
        mode: &str,
        ty: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        remainder: &str,
        error: &dyn fmt::Display,
    ) -> ! {
        let out = FormatBytes::new(bytes);
        panic!(
            "{what} ({mode}): {ty}: failed to decode mutable string cursor:\nValue: {value:?}\nBytes: {out}\nRemainder: {remainder:?}\n{error}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_value_decode(
        what: &str,
        mode: &str,
        ty: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        buffered: &dyn fmt::Debug,
        error: &dyn fmt::Display,
    ) -> ! {
        let out = FormatBytes::new(bytes);
        panic!(
            "{what} ({mode}): {ty}: failed to decode from value type:\nValue: {value:?}\nBytes: {out}\nBuffered value: {buffered:?}\n{error}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_mismatch(
        what: &str,
        mode: &str,
        ty: &str,
        kind: &str,
        actual: &dyn fmt::Debug,
        expected: &dyn fmt::Debug,
        bytes: Option<&[u8]>,
    ) -> ! {
        match bytes {
            Some(bytes) => {
                let out = FormatBytes::new(bytes);
                panic!(
                    "{what} ({mode}): {ty}: {kind} does not match\n  left: {actual:?}\n right: {expected:?}\nBytes: {out}"
                );
            }
            None => {
                panic!(
                    "{what} ({mode}): {ty}: {kind} does not match\n  left: {actual:?}\n right: {expected:?}"
                );
            }
        }
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_not_exhausted(
        what: &str,
        mode: &str,
        ty: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        remainder: &[u8],
    ) -> ! {
        let out = FormatBytes::new(bytes);
        let remainder = FormatBytes::new(remainder);
        panic!(
            "{what} ({mode}): {ty}: mutable byte cursor was not exhausted\nValue: {value:?}\nBytes: {out}\nRemainder: {remainder}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_str_not_exhausted(
        what: &str,
        mode: &str,
        ty: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        remainder: &str,
    ) -> ! {
        let out = FormatBytes::new(bytes);
        panic!(
            "{what} ({mode}): {ty}: mutable string cursor was not exhausted\nValue: {value:?}\nBytes: {out}\nRemainder: {remainder:?}"
        );
    }

    #[cold]
    #[inline(never)]
    #[track_caller]
    pub fn fail_invalid_utf8(
        what: &str,
        mode: &str,
        ty: &str,
        value: &dyn fmt::Debug,
        bytes: &[u8],
        error: &dyn fmt::Display,
    ) -> ! {
        let out = FormatBytes::new(bytes);
        panic!(
            "{what} ({mode}): {ty}: encoded JSON is not valid utf-8:\nValue: {value:?}\nBytes: {out}\n{error}"
        );
    }
}
