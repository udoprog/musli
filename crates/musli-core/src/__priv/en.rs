use core::fmt;
use core::marker::PhantomData;

use crate::Context;
use crate::en::{Encode, EntryEncoder, MapEncoder};
use crate::hint::MapHint;

/// Begin encoding a named struct field into a map encoder without a per-field closure.
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub fn begin_named_field<'a, E, K>(
    map: &'a mut E,
    field: &'static str,
    key: &K,
) -> Result<E::EncodeEntry<'a>, E::Error>
where
    E: MapEncoder,
    K: ?Sized + Encode<E::Mode> + fmt::Display,
{
    map.cx().enter_named_field(field, key);
    let mut entry = map.encode_entry()?;
    key.encode(entry.encode_key()?)?;
    Ok(entry)
}

/// Begin encoding an unnamed struct field into a map encoder without a per-field closure.
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub fn begin_unnamed_field<'a, E, K>(
    map: &'a mut E,
    index: u32,
    key: &K,
) -> Result<E::EncodeEntry<'a>, E::Error>
where
    E: MapEncoder,
    K: ?Sized + Encode<E::Mode> + fmt::Display,
{
    map.cx().enter_unnamed_field(index, key);
    let mut entry = map.encode_entry()?;
    key.encode(entry.encode_key()?)?;
    Ok(entry)
}

/// Finish encoding a struct field entry and leave its tracing scope.
#[cfg_attr(debug_assertions, inline)]
#[cfg_attr(not(debug_assertions), inline(always))]
pub fn end_field<E>(entry: E) -> Result<(), E::Error>
where
    E: EntryEncoder,
{
    let cx = entry.cx();
    entry.finish_entry()?;
    cx.leave_field();
    Ok(())
}

/// Construct a map hint from an `Encode` implementation.
#[inline]
pub fn map_hint<M>(encode: &(impl Encode<M> + ?Sized)) -> impl MapHint + '_
where
    M: 'static,
{
    EncodeMapHint {
        encode,
        _marker: PhantomData,
    }
}

pub(crate) struct EncodeMapHint<'a, T, M>
where
    T: ?Sized,
{
    encode: &'a T,
    _marker: PhantomData<M>,
}

impl<T, M> MapHint for EncodeMapHint<'_, T, M>
where
    T: ?Sized + Encode<M>,
{
    #[inline]
    fn get(self) -> Option<usize> {
        self.encode.size_hint()
    }
}
