use core::marker::PhantomData;

use crate::alloc::{Box as AllocBox, FromAllocator};
use crate::{Allocator, Context};

use super::{Decode, EntryDecoder, SizeHint};

/// Trait for types whose map entries can be decoded incrementally into a
/// builder, enabling single-pass decoding of `#[musli(flatten)]` fields.
///
/// Types with [`IS_INCREMENTAL`][Self::IS_INCREMENTAL] set to `true` can be
/// decoded in a single pass alongside sibling fields without cloning the
/// decoder or replaying entries. Types where incremental decoding is not
/// applicable (such as enums) set `IS_INCREMENTAL` to `false` and fall back to
/// replay decoding via [`Decode::decode`].
pub trait DecodeFields<'de, M, A>: Decode<'de, M, A>
where
    M: 'static,
    A: Allocator,
{
    /// Whether this type supports single-pass incremental field decoding.
    const IS_INCREMENTAL: bool = true;

    /// Whether this type is a catch-all container (such as a map or dynamic
    /// value) that accepts arbitrary keys.
    ///
    /// When `true`, key decoding errors during incremental matching are
    /// propagated rather than treated as non-matching keys.
    const IS_CATCH_ALL: bool = false;

    /// Whether [`FieldsBuilder::match_str`] handles all keys accepted by this
    /// type.
    const MATCHES_STR: bool = false;

    /// Whether [`FieldsBuilder::match_usize`] handles all keys accepted by this
    /// type.
    const MATCHES_USIZE: bool = false;

    /// Builder that accumulates decoded fields before constructing `Self`.
    type Builder: FieldsBuilder<'de, M, A, Output = Self>;

    /// Construct a new empty builder for `Self`.
    fn build_fields<C>(cx: C, hint: SizeHint) -> Result<Self::Builder, C::Error>
    where
        C: Context<Allocator = A>;
}

/// Incremental field builder produced by [`DecodeFields::build_fields`].
pub trait FieldsBuilder<'de, M, A>
where
    M: 'static,
    A: Allocator,
{
    /// The completed value produced by [`finish`][Self::finish].
    type Output;

    /// Token identifying a matched field, passed to
    /// [`decode_field`][Self::decode_field].
    type Field;

    /// Match a string key without re-decoding from the underlying entry.
    #[inline]
    fn match_str<C>(&mut self, _: C, _: &str) -> Result<Option<Self::Field>, C::Error>
    where
        C: Context<Allocator = A>,
    {
        Ok(None)
    }

    /// Match a `usize` key without re-decoding from the underlying entry.
    #[inline]
    fn match_usize<C>(&mut self, _: C, _: usize) -> Result<Option<Self::Field>, C::Error>
    where
        C: Context<Allocator = A>,
    {
        Ok(None)
    }

    /// Match a key directly from `entry`.
    ///
    /// When `Ok(Some(field))` is returned, `entry`'s key has been consumed and
    /// `entry` is ready for [`EntryDecoder::decode_value`]. When `Ok(None)` is
    /// returned, `entry` may have been advanced and should be restored to a
    /// checkpoint before attempting another builder.
    fn match_key<E>(&mut self, entry: &mut E) -> Result<Option<Self::Field>, E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>;

    /// Decode the value for a previously matched `field` from `entry`.
    fn decode_field<E>(&mut self, field: Self::Field, entry: E) -> Result<(), E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>;

    /// Finalize the builder and construct the decoded value.
    fn finish<C>(self, cx: C) -> Result<Self::Output, C::Error>
    where
        C: Context<Allocator = A>;
}

/// Uninhabited field token used by [`ReplayFieldsBuilder`].
pub enum NeverField {}

/// Placeholder [`FieldsBuilder`] for types with
/// [`DecodeFields::IS_INCREMENTAL`] set to `false`.
pub struct ReplayFieldsBuilder<T> {
    _marker: PhantomData<T>,
}

impl<'de, M, A, T> FieldsBuilder<'de, M, A> for ReplayFieldsBuilder<T>
where
    M: 'static,
    A: Allocator,
{
    type Output = T;
    type Field = NeverField;

    #[inline]
    fn match_key<E>(&mut self, _: &mut E) -> Result<Option<Self::Field>, E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        Ok(None)
    }

    #[inline]
    fn decode_field<E>(&mut self, field: Self::Field, _: E) -> Result<(), E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        match field {}
    }

    #[inline]
    fn finish<C>(self, cx: C) -> Result<Self::Output, C::Error>
    where
        C: Context<Allocator = A>,
    {
        Err(cx.message("Type does not support incremental field decoding"))
    }
}

/// [`FieldsBuilder`] for [`Option<T>`].
///
/// Tracks whether any field belonging to `T` was observed; if none were seen,
/// [`finish`][FieldsBuilder::finish] returns `Ok(None)` without running `T`'s
/// required-field checks.
pub struct OptionFieldsBuilder<B> {
    inner: B,
    seen: bool,
}

impl<'de, M, A, B> FieldsBuilder<'de, M, A> for OptionFieldsBuilder<B>
where
    M: 'static,
    A: Allocator,
    B: FieldsBuilder<'de, M, A>,
{
    type Output = Option<B::Output>;
    type Field = B::Field;

    #[inline]
    fn match_str<C>(&mut self, cx: C, key: &str) -> Result<Option<Self::Field>, C::Error>
    where
        C: Context<Allocator = A>,
    {
        <B as FieldsBuilder<'de, M, A>>::match_str(&mut self.inner, cx, key)
    }

    #[inline]
    fn match_usize<C>(&mut self, cx: C, key: usize) -> Result<Option<Self::Field>, C::Error>
    where
        C: Context<Allocator = A>,
    {
        <B as FieldsBuilder<'de, M, A>>::match_usize(&mut self.inner, cx, key)
    }

    #[inline]
    fn match_key<E>(&mut self, entry: &mut E) -> Result<Option<Self::Field>, E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        <B as FieldsBuilder<'de, M, A>>::match_key(&mut self.inner, entry)
    }

    #[inline]
    fn decode_field<E>(&mut self, field: Self::Field, entry: E) -> Result<(), E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        self.seen = true;
        <B as FieldsBuilder<'de, M, A>>::decode_field(&mut self.inner, field, entry)
    }

    #[inline]
    fn finish<C>(self, cx: C) -> Result<Self::Output, C::Error>
    where
        C: Context<Allocator = A>,
    {
        if self.seen {
            Ok(Some(<B as FieldsBuilder<'de, M, A>>::finish(
                self.inner, cx,
            )?))
        } else {
            Ok(None)
        }
    }
}

impl<'de, M, A, T> DecodeFields<'de, M, A> for Option<T>
where
    M: 'static,
    A: Allocator,
    T: DecodeFields<'de, M, A>,
{
    const IS_INCREMENTAL: bool = T::IS_INCREMENTAL;
    const IS_CATCH_ALL: bool = T::IS_CATCH_ALL;
    const MATCHES_STR: bool = T::MATCHES_STR;
    const MATCHES_USIZE: bool = T::MATCHES_USIZE;

    type Builder = OptionFieldsBuilder<T::Builder>;

    #[inline]
    fn build_fields<C>(cx: C, hint: SizeHint) -> Result<Self::Builder, C::Error>
    where
        C: Context<Allocator = A>,
    {
        Ok(OptionFieldsBuilder {
            inner: T::build_fields(cx, hint)?,
            seen: false,
        })
    }
}

/// [`FieldsBuilder`] for [`crate::alloc::Box<T, B>`].
pub struct AllocBoxFieldsBuilder<I, B> {
    inner: I,
    alloc: B,
}

impl<'de, M, A, I, B> FieldsBuilder<'de, M, A> for AllocBoxFieldsBuilder<I, B>
where
    M: 'static,
    A: Allocator,
    B: Allocator,
    I: FieldsBuilder<'de, M, A>,
{
    type Output = AllocBox<I::Output, B>;
    type Field = I::Field;

    #[inline]
    fn match_str<C>(&mut self, cx: C, key: &str) -> Result<Option<Self::Field>, C::Error>
    where
        C: Context<Allocator = A>,
    {
        <I as FieldsBuilder<'de, M, A>>::match_str(&mut self.inner, cx, key)
    }

    #[inline]
    fn match_usize<C>(&mut self, cx: C, key: usize) -> Result<Option<Self::Field>, C::Error>
    where
        C: Context<Allocator = A>,
    {
        <I as FieldsBuilder<'de, M, A>>::match_usize(&mut self.inner, cx, key)
    }

    #[inline]
    fn match_key<E>(&mut self, entry: &mut E) -> Result<Option<Self::Field>, E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        <I as FieldsBuilder<'de, M, A>>::match_key(&mut self.inner, entry)
    }

    #[inline]
    fn decode_field<E>(&mut self, field: Self::Field, entry: E) -> Result<(), E::Error>
    where
        E: EntryDecoder<'de, Allocator = A>,
    {
        <I as FieldsBuilder<'de, M, A>>::decode_field(&mut self.inner, field, entry)
    }

    #[inline]
    fn finish<C>(self, cx: C) -> Result<Self::Output, C::Error>
    where
        C: Context<Allocator = A>,
    {
        let value = <I as FieldsBuilder<'de, M, A>>::finish(self.inner, cx)?;
        AllocBox::new_in(value, self.alloc).map_err(cx.map())
    }
}

impl<'de, M, A, B, T> DecodeFields<'de, M, A> for AllocBox<T, B>
where
    M: 'static,
    A: Allocator,
    B: Allocator + FromAllocator<A>,
    T: DecodeFields<'de, M, A>,
{
    const IS_INCREMENTAL: bool = T::IS_INCREMENTAL;
    const IS_CATCH_ALL: bool = T::IS_CATCH_ALL;
    const MATCHES_STR: bool = T::MATCHES_STR;
    const MATCHES_USIZE: bool = T::MATCHES_USIZE;

    type Builder = AllocBoxFieldsBuilder<T::Builder, B>;

    #[inline]
    fn build_fields<C>(cx: C, hint: SizeHint) -> Result<Self::Builder, C::Error>
    where
        C: Context<Allocator = A>,
    {
        let alloc = B::from_allocator(cx.alloc());
        Ok(AllocBoxFieldsBuilder {
            inner: T::build_fields(cx, hint)?,
            alloc,
        })
    }
}

#[cfg(feature = "alloc")]
mod alloc_impls {
    use rust_alloc::boxed::Box;
    use rust_alloc::collections::BTreeMap;
    use rust_alloc::rc::Rc;
    use rust_alloc::sync::Arc;

    #[cfg(feature = "std")]
    use core::hash::{BuildHasher, Hash};
    #[cfg(feature = "std")]
    use std::collections::HashMap;

    #[cfg(feature = "std")]
    use crate::internal::size_hint;
    use crate::{Allocator, Context};

    use super::super::Decoder;
    use super::{Decode, DecodeFields, EntryDecoder, FieldsBuilder, SizeHint};

    macro_rules! smart_pointer_fields {
        ($($ty:ident => $builder:ident),* $(,)?) => {
            $(
                /// [`FieldsBuilder`] for a smart pointer wrapper.
                pub struct $builder<I> {
                    inner: I,
                }

                impl<'de, M, A, I> FieldsBuilder<'de, M, A> for $builder<I>
                where
                    M: 'static,
                    A: Allocator,
                    I: FieldsBuilder<'de, M, A>,
                {
                    type Output = $ty<I::Output>;
                    type Field = I::Field;

                    #[inline]
                    fn match_str<C>(
                        &mut self,
                        cx: C,
                        key: &str,
                    ) -> Result<Option<Self::Field>, C::Error>
                    where
                        C: Context<Allocator = A>,
                    {
                        <I as FieldsBuilder<'de, M, A>>::match_str(&mut self.inner, cx, key)
                    }

                    #[inline]
                    fn match_usize<C>(
                        &mut self,
                        cx: C,
                        key: usize,
                    ) -> Result<Option<Self::Field>, C::Error>
                    where
                        C: Context<Allocator = A>,
                    {
                        <I as FieldsBuilder<'de, M, A>>::match_usize(&mut self.inner, cx, key)
                    }

                    #[inline]
                    fn match_key<E>(
                        &mut self,
                        entry: &mut E,
                    ) -> Result<Option<Self::Field>, E::Error>
                    where
                        E: EntryDecoder<'de, Allocator = A>,
                    {
                        <I as FieldsBuilder<'de, M, A>>::match_key(&mut self.inner, entry)
                    }

                    #[inline]
                    fn decode_field<E>(
                        &mut self,
                        field: Self::Field,
                        entry: E,
                    ) -> Result<(), E::Error>
                    where
                        E: EntryDecoder<'de, Allocator = A>,
                    {
                        <I as FieldsBuilder<'de, M, A>>::decode_field(&mut self.inner, field, entry)
                    }

                    #[inline]
                    fn finish<C>(self, cx: C) -> Result<Self::Output, C::Error>
                    where
                        C: Context<Allocator = A>,
                    {
                        Ok($ty::new(<I as FieldsBuilder<'de, M, A>>::finish(
                            self.inner, cx,
                        )?))
                    }
                }

                impl<'de, M, A, T> DecodeFields<'de, M, A> for $ty<T>
                where
                    M: 'static,
                    A: Allocator,
                    T: DecodeFields<'de, M, A>,
                {
                    const IS_INCREMENTAL: bool = T::IS_INCREMENTAL;
                    const IS_CATCH_ALL: bool = T::IS_CATCH_ALL;
                    const MATCHES_STR: bool = T::MATCHES_STR;
                    const MATCHES_USIZE: bool = T::MATCHES_USIZE;

                    type Builder = $builder<T::Builder>;

                    #[inline]
                    fn build_fields<C>(cx: C, hint: SizeHint) -> Result<Self::Builder, C::Error>
                    where
                        C: Context<Allocator = A>,
                    {
                        Ok($builder {
                            inner: T::build_fields(cx, hint)?,
                        })
                    }
                }
            )*
        };
    }

    smart_pointer_fields! {
        Box => BoxFieldsBuilder,
        Rc => RcFieldsBuilder,
        Arc => ArcFieldsBuilder,
    }

    /// [`FieldsBuilder`] for [`BTreeMap`].
    pub struct BTreeMapFieldsBuilder<K, V> {
        map: BTreeMap<K, V>,
    }

    impl<'de, M, A, K, V> FieldsBuilder<'de, M, A> for BTreeMapFieldsBuilder<K, V>
    where
        M: 'static,
        A: Allocator,
        K: Ord + Decode<'de, M, A>,
        V: Decode<'de, M, A>,
    {
        type Output = BTreeMap<K, V>;
        type Field = K;

        #[inline]
        fn match_key<E>(&mut self, entry: &mut E) -> Result<Option<Self::Field>, E::Error>
        where
            E: EntryDecoder<'de, Allocator = A>,
        {
            let key = K::decode(entry.decode_key()?.with_mode::<M>())?;
            Ok(Some(key))
        }

        #[inline]
        fn decode_field<E>(&mut self, key: Self::Field, entry: E) -> Result<(), E::Error>
        where
            E: EntryDecoder<'de, Allocator = A>,
        {
            let value = V::decode(entry.decode_value()?.with_mode::<M>())?;
            self.map.insert(key, value);
            Ok(())
        }

        #[inline]
        fn finish<C>(self, _: C) -> Result<Self::Output, C::Error>
        where
            C: Context<Allocator = A>,
        {
            Ok(self.map)
        }
    }

    impl<'de, M, A, K, V> DecodeFields<'de, M, A> for BTreeMap<K, V>
    where
        M: 'static,
        A: Allocator,
        K: Ord + Decode<'de, M, A>,
        V: Decode<'de, M, A>,
    {
        const IS_INCREMENTAL: bool = true;
        const IS_CATCH_ALL: bool = true;
        const MATCHES_STR: bool = false;
        const MATCHES_USIZE: bool = false;

        type Builder = BTreeMapFieldsBuilder<K, V>;

        #[inline]
        fn build_fields<C>(_: C, _: SizeHint) -> Result<Self::Builder, C::Error>
        where
            C: Context<Allocator = A>,
        {
            Ok(BTreeMapFieldsBuilder {
                map: BTreeMap::new(),
            })
        }
    }

    /// [`FieldsBuilder`] for [`HashMap`].
    #[cfg(feature = "std")]
    #[cfg_attr(doc_cfg, doc(cfg(feature = "std")))]
    pub struct HashMapFieldsBuilder<K, V, S> {
        map: HashMap<K, V, S>,
    }

    #[cfg(feature = "std")]
    #[cfg_attr(doc_cfg, doc(cfg(feature = "std")))]
    impl<'de, M, A, K, V, S> FieldsBuilder<'de, M, A> for HashMapFieldsBuilder<K, V, S>
    where
        M: 'static,
        A: Allocator,
        K: Eq + Hash + Decode<'de, M, A>,
        V: Decode<'de, M, A>,
        S: BuildHasher,
    {
        type Output = HashMap<K, V, S>;
        type Field = K;

        #[inline]
        fn match_key<E>(&mut self, entry: &mut E) -> Result<Option<Self::Field>, E::Error>
        where
            E: EntryDecoder<'de, Allocator = A>,
        {
            let key = K::decode(entry.decode_key()?.with_mode::<M>())?;
            Ok(Some(key))
        }

        #[inline]
        fn decode_field<E>(&mut self, key: Self::Field, entry: E) -> Result<(), E::Error>
        where
            E: EntryDecoder<'de, Allocator = A>,
        {
            let value = V::decode(entry.decode_value()?.with_mode::<M>())?;
            self.map.insert(key, value);
            Ok(())
        }

        #[inline]
        fn finish<C>(self, _: C) -> Result<Self::Output, C::Error>
        where
            C: Context<Allocator = A>,
        {
            Ok(self.map)
        }
    }

    #[cfg(feature = "std")]
    #[cfg_attr(doc_cfg, doc(cfg(feature = "std")))]
    impl<'de, M, A, K, V, S> DecodeFields<'de, M, A> for HashMap<K, V, S>
    where
        M: 'static,
        A: Allocator,
        K: Eq + Hash + Decode<'de, M, A>,
        V: Decode<'de, M, A>,
        S: BuildHasher + Default,
    {
        const IS_INCREMENTAL: bool = true;
        const IS_CATCH_ALL: bool = true;
        const MATCHES_STR: bool = false;
        const MATCHES_USIZE: bool = false;

        type Builder = HashMapFieldsBuilder<K, V, S>;

        #[inline]
        fn build_fields<C>(_: C, hint: SizeHint) -> Result<Self::Builder, C::Error>
        where
            C: Context<Allocator = A>,
        {
            Ok(HashMapFieldsBuilder {
                map: HashMap::with_capacity_and_hasher(
                    size_hint::cautious::<(K, V)>(hint),
                    S::default(),
                ),
            })
        }
    }
}
