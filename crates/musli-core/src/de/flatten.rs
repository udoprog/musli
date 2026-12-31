use core::cell::Cell;
use core::fmt;

use crate::alloc::{AllocError, Vec};
use crate::hint::{MapHint, SequenceHint};
use crate::{Allocator, Context};

use super::{
    Decode, DecodeSliceBuilder, Decoder, EntriesDecoder, EntryDecoder, MapDecoder, SizeHint, Skip,
    TryFastDecode, UnsizedVisitor, Visitor,
};

const INLINE_WORDS: usize = 2;

/// Tracks which map entries (by 0-based index) have been claimed.
pub struct Claimed<A>
where
    A: Allocator,
{
    inline: [Cell<u64>; INLINE_WORDS],
    overflow: Cell<Vec<u64, A>>,
    alloc: A,
}

impl<A> Claimed<A>
where
    A: Allocator,
{
    /// Create a new empty claim set using the given allocator.
    #[inline]
    pub fn new_in(alloc: A) -> Self {
        Self {
            inline: [Cell::new(0), Cell::new(0)],
            overflow: Cell::new(Vec::new_in(alloc)),
            alloc,
        }
    }

    /// Mark `index` as claimed.
    #[inline]
    pub fn claim(&self, index: usize) -> Result<(), AllocError> {
        let word = index / 64;
        let bit = 1u64 << (index % 64);

        if let Some(cell) = self.inline.get(word) {
            cell.set(cell.get() | bit);
            return Ok(());
        }

        let overflow_word = word.saturating_sub(INLINE_WORDS);
        let mut overflow = self.overflow.replace(Vec::new_in(self.alloc));

        while overflow.len() <= overflow_word {
            if let Err(err) = overflow.push(0) {
                self.overflow.set(overflow);
                return Err(err);
            }
        }

        if let Some(slot) = overflow.as_mut_slice().get_mut(overflow_word) {
            *slot |= bit;
        }

        self.overflow.set(overflow);
        Ok(())
    }

    /// Capture an immutable snapshot of the currently claimed indices.
    #[inline]
    pub fn snapshot(&self) -> Result<ClaimedSnapshot<A>, AllocError> {
        let mut words = Vec::new_in(self.alloc);
        let overflow = self.overflow.replace(Vec::new_in(self.alloc));
        let res = words.extend_from_slice(overflow.as_slice());
        self.overflow.set(overflow);
        res?;

        let [w0, w1] = &self.inline;

        Ok(ClaimedSnapshot {
            inline: [w0.get(), w1.get()],
            overflow: words,
        })
    }

    /// Merge all claims from `other` into `self`.
    #[inline]
    pub fn merge(&self, other: &Self) -> Result<(), AllocError> {
        for (dst, src) in self.inline.iter().zip(other.inline.iter()) {
            dst.set(dst.get() | src.get());
        }

        let other_overflow = other.overflow.replace(Vec::new_in(other.alloc));
        let mut self_overflow = self.overflow.replace(Vec::new_in(self.alloc));

        let res = (|| {
            while self_overflow.len() < other_overflow.len() {
                self_overflow.push(0)?;
            }

            for (dst, &src) in self_overflow
                .as_mut_slice()
                .iter_mut()
                .zip(other_overflow.as_slice().iter())
            {
                *dst |= src;
            }

            Ok(())
        })();

        self.overflow.set(self_overflow);
        other.overflow.set(other_overflow);
        res
    }
}

/// An immutable snapshot of claimed map entry indices.
pub struct ClaimedSnapshot<A>
where
    A: Allocator,
{
    inline: [u64; INLINE_WORDS],
    overflow: Vec<u64, A>,
}

impl<A> ClaimedSnapshot<A>
where
    A: Allocator,
{
    #[inline]
    fn is_claimed(&self, index: usize) -> bool {
        let word = index / 64;
        let bit = 1u64 << (index % 64);

        if let Some(&w) = self.inline.get(word) {
            return (w & bit) != 0;
        }

        let overflow_word = word.saturating_sub(INLINE_WORDS);

        self.overflow
            .as_slice()
            .get(overflow_word)
            .is_some_and(|w| (*w & bit) != 0)
    }

    /// Count how many claimed entries have index >= `start`.
    #[inline]
    fn count_from(&self, start: usize) -> usize {
        let start_word = start / 64;
        let start_bit = start % 64;
        let first_mask = !0u64 << start_bit;

        let mut total = 0usize;

        for (i, &w) in self.inline.iter().enumerate() {
            if i < start_word {
                continue;
            }

            let masked = if i == start_word { w & first_mask } else { w };
            total = total.saturating_add(masked.count_ones() as usize);
        }

        for (i, &w) in self.overflow.as_slice().iter().enumerate() {
            let word = i.saturating_add(INLINE_WORDS);

            if word < start_word {
                continue;
            }

            let masked = if word == start_word {
                w & first_mask
            } else {
                w
            };
            total = total.saturating_add(masked.count_ones() as usize);
        }

        total
    }
}

/// Decoder adapter used when decoding a `#[musli(flatten)]` field.
///
/// Entries already recorded in `skip` are skipped transparently, while any
/// entry whose value is decoded (rather than skipped) is recorded in `claimed`
/// once the map decode completes successfully.
pub struct FlatDecoder<'a, D, A>
where
    A: Allocator,
{
    decoder: D,
    skip: &'a ClaimedSnapshot<A>,
    claimed: &'a Claimed<A>,
}

impl<'a, D, A> FlatDecoder<'a, D, A>
where
    A: Allocator,
{
    /// Construct a new flattened decoder over `decoder`.
    #[inline]
    pub fn new(decoder: D, skip: &'a ClaimedSnapshot<A>, claimed: &'a Claimed<A>) -> Self {
        Self {
            decoder,
            skip,
            claimed,
        }
    }
}

#[crate::trait_defaults(crate)]
impl<'de, 'a, D, A> Decoder<'de> for FlatDecoder<'a, D, A>
where
    D: Decoder<'de, Allocator = A>,
    A: Allocator,
{
    type Cx = D::Cx;
    type Error = D::Error;
    type Allocator = D::Allocator;
    type Mode = D::Mode;
    type WithMode<N>
        = FlatDecoder<'a, D::WithMode<N>, A>
    where
        N: 'static;
    type TryClone = FlatDecoder<'a, D::TryClone, A>;
    type DecodeSome = Self;
    type DecodeMap = FlatMapDecoder<'a, D::DecodeMap, A>;
    type DecodeMapEntries = FlatOwnedEntriesDecoder<'a, D::DecodeMapEntries, A>;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        FlatDecoder {
            decoder: self.decoder.with_mode::<N>(),
            skip: self.skip,
            claimed: self.claimed,
        }
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.decoder.cx()
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a map")
    }

    #[inline]
    fn try_clone(&self) -> Option<Self::TryClone> {
        Some(FlatDecoder {
            decoder: self.decoder.try_clone()?,
            skip: self.skip,
            claimed: self.claimed,
        })
    }

    #[inline]
    fn skip(self) -> Result<(), Self::Error> {
        self.decoder.skip()
    }

    #[inline]
    fn try_skip(self) -> Result<Skip, Self::Error> {
        self.decoder.try_skip()
    }

    #[inline]
    fn decode_option(self) -> Result<Option<Self::DecodeSome>, Self::Error> {
        let Some(probe) = self.decoder.try_clone() else {
            return Ok(Some(self));
        };

        let cx = self.decoder.cx();
        let mark = cx.mark();

        let has_remaining = probe.decode_map(|map| {
            let mut index = 0usize;

            while let Some(mut entry) = map.decode_entry()? {
                let current = index;
                index = index.wrapping_add(1);

                entry.decode_key()?.skip()?;
                entry.decode_value()?.skip()?;

                if !self.skip.is_claimed(current) {
                    return Ok(true);
                }
            }

            Ok(false)
        })?;

        cx.restore(&mark);

        if has_remaining {
            Ok(Some(self))
        } else {
            Ok(None)
        }
    }

    #[inline]
    fn decode_map_begin(self) -> Result<Self::DecodeMap, Self::Error> {
        let cx = self.decoder.cx();
        let map = self.decoder.decode_map_begin()?;

        Ok(FlatMapDecoder {
            map,
            skip: self.skip,
            outer_claimed: self.claimed,
            newly_claimed: Claimed::new_in(cx.alloc()),
            index: 0,
        })
    }

    #[inline]
    fn decode_map<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        let cx = self.decoder.cx();
        let mut map = self.decode_map_begin()?;
        cx.enter_nesting()?;
        let output = f(&mut map);
        cx.leave_nesting();
        let output = output?;
        map.finish_map()?;
        Ok(output)
    }

    #[inline]
    fn decode_map_hint<F, O>(self, _: impl MapHint, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        self.decode_map(f)
    }

    #[inline]
    fn decode_map_entries_begin(self) -> Result<Self::DecodeMapEntries, Self::Error> {
        let cx = self.decoder.cx();
        let entries = self.decoder.decode_map_entries_begin()?;

        Ok(FlatOwnedEntriesDecoder {
            entries,
            skip: self.skip,
            outer_claimed: self.claimed,
            newly_claimed: Claimed::new_in(cx.alloc()),
            index: 0,
            current_index: None,
        })
    }

    #[inline]
    fn decode_map_entries<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMapEntries) -> Result<O, Self::Error>,
    {
        let cx = self.decoder.cx();
        let mut entries = self.decode_map_entries_begin()?;
        cx.enter_nesting()?;
        let output = f(&mut entries);
        cx.leave_nesting();
        let output = output?;
        entries.end_entries()?;
        Ok(output)
    }

    #[inline]
    fn decode_any<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, Self::Cx, Error = Self::Error, Allocator = Self::Allocator>,
    {
        self.decode_map(|map| visitor.visit_map(map))
    }
}

/// Map decoder returned by [`FlatDecoder`].
pub struct FlatMapDecoder<'a, M, A>
where
    A: Allocator,
{
    map: M,
    skip: &'a ClaimedSnapshot<A>,
    outer_claimed: &'a Claimed<A>,
    newly_claimed: Claimed<A>,
    index: usize,
}

#[crate::trait_defaults(crate)]
impl<'de, 'a, M, A> MapDecoder<'de> for FlatMapDecoder<'a, M, A>
where
    M: MapDecoder<'de, Allocator = A>,
    A: Allocator,
{
    type Cx = M::Cx;
    type Error = M::Error;
    type Allocator = M::Allocator;
    type Mode = M::Mode;
    type DecodeEntry<'this>
        = FlatEntryDecoder<'this, M::DecodeEntry<'this>, A>
    where
        Self: 'this;
    type DecodeRemainingEntries<'this>
        = FlatEntriesDecoder<'this, 'a, M::DecodeRemainingEntries<'this>, A>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.map.cx()
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        match self.map.size_hint().into_option() {
            Some(n) => SizeHint::exact(n.saturating_sub(self.skip.count_from(self.index))),
            None => SizeHint::any(),
        }
    }

    #[inline]
    fn decode_entry(&mut self) -> Result<Option<Self::DecodeEntry<'_>>, Self::Error> {
        loop {
            let index = self.index;

            if self.skip.is_claimed(index) {
                let Some(mut entry) = self.map.decode_entry()? else {
                    return Ok(None);
                };

                self.index = index.wrapping_add(1);
                entry.decode_key()?.skip()?;
                entry.decode_value()?.skip()?;
                continue;
            }

            let Some(entry) = self.map.decode_entry()? else {
                return Ok(None);
            };

            self.index = index.wrapping_add(1);

            return Ok(Some(FlatEntryDecoder {
                entry,
                index,
                claimed: &self.newly_claimed,
            }));
        }
    }

    #[inline]
    fn decode_remaining_entries(
        &mut self,
    ) -> Result<Self::DecodeRemainingEntries<'_>, Self::Error> {
        let entries = self.map.decode_remaining_entries()?;

        Ok(FlatEntriesDecoder {
            entries,
            skip: self.skip,
            newly_claimed: &self.newly_claimed,
            index: &mut self.index,
            current_index: None,
        })
    }

    #[inline]
    fn finish_map(self) -> Result<(), Self::Error> {
        let cx = self.map.cx();
        self.map.finish_map()?;
        self.outer_claimed
            .merge(&self.newly_claimed)
            .map_err(cx.map())?;
        Ok(())
    }
}

/// Entry decoder returned by [`FlatMapDecoder`].
pub struct FlatEntryDecoder<'m, E, A>
where
    A: Allocator,
{
    entry: E,
    index: usize,
    claimed: &'m Claimed<A>,
}

#[crate::trait_defaults(crate)]
impl<'de, 'm, E, A> EntryDecoder<'de> for FlatEntryDecoder<'m, E, A>
where
    E: EntryDecoder<'de, Allocator = A>,
    A: Allocator,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Allocator = E::Allocator;
    type Mode = E::Mode;
    type DecodeKey<'this>
        = E::DecodeKey<'this>
    where
        Self: 'this;
    type DecodeValue = FlatValueDecoder<'m, E::DecodeValue, A>;
    type Checkpoint = E::Checkpoint;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.entry.cx()
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        self.entry.size_hint()
    }

    #[inline]
    fn checkpoint(&self) -> Option<Self::Checkpoint> {
        self.entry.checkpoint()
    }

    #[inline]
    fn restore(&mut self, checkpoint: Self::Checkpoint) {
        self.entry.restore(checkpoint);
    }

    #[inline]
    fn decode_key(&mut self) -> Result<Self::DecodeKey<'_>, Self::Error> {
        self.entry.decode_key()
    }

    #[inline]
    fn decode_value(self) -> Result<Self::DecodeValue, Self::Error> {
        Ok(FlatValueDecoder {
            decoder: self.entry.decode_value()?,
            index: Some(self.index),
            claimed: self.claimed,
        })
    }
}

/// Entries decoder returned by [`FlatMapDecoder::decode_remaining_entries`].
pub struct FlatEntriesDecoder<'m, 'a, E, A>
where
    A: Allocator,
{
    entries: E,
    skip: &'a ClaimedSnapshot<A>,
    newly_claimed: &'m Claimed<A>,
    index: &'m mut usize,
    current_index: Option<usize>,
}

#[crate::trait_defaults(crate)]
impl<'de, 'm, 'a, E, A> EntriesDecoder<'de> for FlatEntriesDecoder<'m, 'a, E, A>
where
    E: EntriesDecoder<'de, Allocator = A>,
    A: Allocator,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Allocator = E::Allocator;
    type Mode = E::Mode;
    type DecodeEntryKey<'this>
        = E::DecodeEntryKey<'this>
    where
        Self: 'this;
    type DecodeEntryValue<'this>
        = FlatValueDecoder<'this, E::DecodeEntryValue<'this>, A>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.entries.cx()
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        match self.entries.size_hint().into_option() {
            Some(n) => SizeHint::exact(n.saturating_sub(self.skip.count_from(*self.index))),
            None => SizeHint::any(),
        }
    }

    #[inline]
    fn decode_entry_key(&mut self) -> Result<Option<Self::DecodeEntryKey<'_>>, Self::Error> {
        loop {
            let index = *self.index;

            if self.skip.is_claimed(index) {
                let Some(key) = self.entries.decode_entry_key()? else {
                    return Ok(None);
                };

                *self.index = index.wrapping_add(1);
                key.skip()?;
                self.entries.decode_entry_value()?.skip()?;
                continue;
            }

            let Some(key) = self.entries.decode_entry_key()? else {
                return Ok(None);
            };

            *self.index = index.wrapping_add(1);
            self.current_index = Some(index);
            return Ok(Some(key));
        }
    }

    #[inline]
    fn decode_entry_value(&mut self) -> Result<Self::DecodeEntryValue<'_>, Self::Error> {
        Ok(FlatValueDecoder {
            decoder: self.entries.decode_entry_value()?,
            index: self.current_index.take(),
            claimed: self.newly_claimed,
        })
    }

    #[inline]
    fn end_entries(self) -> Result<(), Self::Error> {
        self.entries.end_entries()
    }
}

/// Owned entries decoder returned by [`FlatDecoder::decode_map_entries`].
pub struct FlatOwnedEntriesDecoder<'a, E, A>
where
    A: Allocator,
{
    entries: E,
    skip: &'a ClaimedSnapshot<A>,
    outer_claimed: &'a Claimed<A>,
    newly_claimed: Claimed<A>,
    index: usize,
    current_index: Option<usize>,
}

#[crate::trait_defaults(crate)]
impl<'de, 'a, E, A> EntriesDecoder<'de> for FlatOwnedEntriesDecoder<'a, E, A>
where
    E: EntriesDecoder<'de, Allocator = A>,
    A: Allocator,
{
    type Cx = E::Cx;
    type Error = E::Error;
    type Allocator = E::Allocator;
    type Mode = E::Mode;
    type DecodeEntryKey<'this>
        = E::DecodeEntryKey<'this>
    where
        Self: 'this;
    type DecodeEntryValue<'this>
        = FlatValueDecoder<'this, E::DecodeEntryValue<'this>, A>
    where
        Self: 'this;

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.entries.cx()
    }

    #[inline]
    fn size_hint(&self) -> SizeHint {
        match self.entries.size_hint().into_option() {
            Some(n) => SizeHint::exact(n.saturating_sub(self.skip.count_from(self.index))),
            None => SizeHint::any(),
        }
    }

    #[inline]
    fn decode_entry_key(&mut self) -> Result<Option<Self::DecodeEntryKey<'_>>, Self::Error> {
        loop {
            let index = self.index;

            if self.skip.is_claimed(index) {
                let Some(key) = self.entries.decode_entry_key()? else {
                    return Ok(None);
                };

                self.index = index.wrapping_add(1);
                key.skip()?;
                self.entries.decode_entry_value()?.skip()?;
                continue;
            }

            let Some(key) = self.entries.decode_entry_key()? else {
                return Ok(None);
            };

            self.index = index.wrapping_add(1);
            self.current_index = Some(index);
            return Ok(Some(key));
        }
    }

    #[inline]
    fn decode_entry_value(&mut self) -> Result<Self::DecodeEntryValue<'_>, Self::Error> {
        Ok(FlatValueDecoder {
            decoder: self.entries.decode_entry_value()?,
            index: self.current_index.take(),
            claimed: &self.newly_claimed,
        })
    }

    #[inline]
    fn end_entries(self) -> Result<(), Self::Error> {
        let cx = self.entries.cx();
        self.entries.end_entries()?;
        self.outer_claimed
            .merge(&self.newly_claimed)
            .map_err(cx.map())?;
        Ok(())
    }
}

/// Value decoder that records its entry index as claimed when decoded, but not
/// when skipped via `skip` or `try_skip`.
pub struct FlatValueDecoder<'m, D, A>
where
    A: Allocator,
{
    decoder: D,
    index: Option<usize>,
    claimed: &'m Claimed<A>,
}

impl<'de, 'm, D, A> FlatValueDecoder<'m, D, A>
where
    D: Decoder<'de, Allocator = A>,
    A: Allocator,
{
    #[inline]
    fn claim(&self) -> Result<(), D::Error> {
        if let Some(index) = self.index {
            self.claimed.claim(index).map_err(self.decoder.cx().map())?;
        }

        Ok(())
    }
}

#[crate::trait_defaults(crate)]
impl<'de, 'm, D, A> Decoder<'de> for FlatValueDecoder<'m, D, A>
where
    D: Decoder<'de, Allocator = A>,
    A: Allocator,
{
    type Cx = D::Cx;
    type Error = D::Error;
    type Allocator = D::Allocator;
    type Mode = D::Mode;
    type WithMode<N>
        = FlatValueDecoder<'m, D::WithMode<N>, A>
    where
        N: 'static;
    type TryClone = D::TryClone;
    type DecodeBuffer = D::DecodeBuffer;
    type DecodeSome = D::DecodeSome;
    type DecodePack = D::DecodePack;
    type DecodeSequence = D::DecodeSequence;
    type DecodeMap = D::DecodeMap;
    type DecodeMapEntries = D::DecodeMapEntries;
    type DecodeVariant = D::DecodeVariant;

    #[inline]
    fn with_mode<N>(self) -> Self::WithMode<N>
    where
        N: 'static,
    {
        FlatValueDecoder {
            decoder: self.decoder.with_mode::<N>(),
            index: self.index,
            claimed: self.claimed,
        }
    }

    #[inline]
    fn cx(&self) -> Self::Cx {
        self.decoder.cx()
    }

    #[inline]
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.decoder.expecting(f)
    }

    #[inline]
    fn try_clone(&self) -> Option<Self::TryClone> {
        self.decoder.try_clone()
    }

    #[inline]
    fn try_fast_decode<T>(self) -> Result<TryFastDecode<T, Self>, Self::Error>
    where
        T: Decode<'de, Self::Mode, Self::Allocator>,
    {
        let cx = self.decoder.cx();

        match self.decoder.try_fast_decode()? {
            TryFastDecode::Ok(value) => {
                if let Some(index) = self.index {
                    self.claimed.claim(index).map_err(cx.map())?;
                }

                Ok(TryFastDecode::Ok(value))
            }
            TryFastDecode::Unsupported(decoder) => Ok(TryFastDecode::Unsupported(Self {
                decoder,
                index: self.index,
                claimed: self.claimed,
            })),
        }
    }

    #[inline]
    fn is_bitwise(&self) -> bool {
        self.decoder.is_bitwise()
    }

    #[inline]
    fn skip(self) -> Result<(), Self::Error> {
        self.decoder.skip()
    }

    #[inline]
    fn try_skip(self) -> Result<Skip, Self::Error> {
        self.decoder.try_skip()
    }

    #[inline]
    fn decode_buffer(self) -> Result<Self::DecodeBuffer, Self::Error> {
        self.claim()?;
        self.decoder.decode_buffer()
    }

    #[inline]
    fn decode_empty(self) -> Result<(), Self::Error> {
        self.claim()?;
        self.decoder.decode_empty()
    }

    #[inline]
    fn decode_bool(self) -> Result<bool, Self::Error> {
        self.claim()?;
        self.decoder.decode_bool()
    }

    #[inline]
    fn decode_char(self) -> Result<char, Self::Error> {
        self.claim()?;
        self.decoder.decode_char()
    }

    #[inline]
    fn decode_u8(self) -> Result<u8, Self::Error> {
        self.claim()?;
        self.decoder.decode_u8()
    }

    #[inline]
    fn decode_u16(self) -> Result<u16, Self::Error> {
        self.claim()?;
        self.decoder.decode_u16()
    }

    #[inline]
    fn decode_u32(self) -> Result<u32, Self::Error> {
        self.claim()?;
        self.decoder.decode_u32()
    }

    #[inline]
    fn decode_u64(self) -> Result<u64, Self::Error> {
        self.claim()?;
        self.decoder.decode_u64()
    }

    #[inline]
    fn decode_u128(self) -> Result<u128, Self::Error> {
        self.claim()?;
        self.decoder.decode_u128()
    }

    #[inline]
    fn decode_i8(self) -> Result<i8, Self::Error> {
        self.claim()?;
        self.decoder.decode_i8()
    }

    #[inline]
    fn decode_i16(self) -> Result<i16, Self::Error> {
        self.claim()?;
        self.decoder.decode_i16()
    }

    #[inline]
    fn decode_i32(self) -> Result<i32, Self::Error> {
        self.claim()?;
        self.decoder.decode_i32()
    }

    #[inline]
    fn decode_i64(self) -> Result<i64, Self::Error> {
        self.claim()?;
        self.decoder.decode_i64()
    }

    #[inline]
    fn decode_i128(self) -> Result<i128, Self::Error> {
        self.claim()?;
        self.decoder.decode_i128()
    }

    #[inline]
    fn decode_usize(self) -> Result<usize, Self::Error> {
        self.claim()?;
        self.decoder.decode_usize()
    }

    #[inline]
    fn decode_isize(self) -> Result<isize, Self::Error> {
        self.claim()?;
        self.decoder.decode_isize()
    }

    #[inline]
    fn decode_f32(self) -> Result<f32, Self::Error> {
        self.claim()?;
        self.decoder.decode_f32()
    }

    #[inline]
    fn decode_f64(self) -> Result<f64, Self::Error> {
        self.claim()?;
        self.decoder.decode_f64()
    }

    #[inline]
    fn decode_array<const N: usize>(self) -> Result<[u8; N], Self::Error> {
        self.claim()?;
        self.decoder.decode_array()
    }

    #[inline]
    fn decode_bytes<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, Self::Cx, [u8], Error = Self::Error, Allocator = Self::Allocator>,
    {
        self.claim()?;
        self.decoder.decode_bytes(visitor)
    }

    #[inline]
    fn decode_string<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: UnsizedVisitor<'de, Self::Cx, str, Error = Self::Error, Allocator = Self::Allocator>,
    {
        self.claim()?;
        self.decoder.decode_string(visitor)
    }

    #[inline]
    fn decode_option(self) -> Result<Option<Self::DecodeSome>, Self::Error> {
        self.claim()?;
        self.decoder.decode_option()
    }

    #[inline]
    fn decode_pack<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodePack) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_pack(f)
    }

    #[inline]
    fn decode_slice<V, T>(self) -> Result<V, Self::Error>
    where
        V: DecodeSliceBuilder<T, Self::Allocator>,
        T: Decode<'de, Self::Mode, Self::Allocator>,
    {
        self.claim()?;
        self.decoder.decode_slice()
    }

    #[inline]
    fn decode_sequence<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeSequence) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_sequence(f)
    }

    #[inline]
    fn decode_sequence_hint<F, O>(self, hint: impl SequenceHint, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeSequence) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_sequence_hint(hint, f)
    }

    #[inline]
    fn decode_map<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_map(f)
    }

    #[inline]
    fn decode_map_hint<F, O>(self, hint: impl MapHint, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMap) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_map_hint(hint, f)
    }

    #[inline]
    fn decode_map_begin(self) -> Result<Self::DecodeMap, Self::Error> {
        self.claim()?;
        self.decoder.decode_map_begin()
    }

    #[inline]
    fn decode_map_entries<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeMapEntries) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_map_entries(f)
    }

    #[inline]
    fn decode_map_entries_begin(self) -> Result<Self::DecodeMapEntries, Self::Error> {
        self.claim()?;
        self.decoder.decode_map_entries_begin()
    }

    #[inline]
    fn decode_variant<F, O>(self, f: F) -> Result<O, Self::Error>
    where
        F: FnOnce(&mut Self::DecodeVariant) -> Result<O, Self::Error>,
    {
        self.claim()?;
        self.decoder.decode_variant(f)
    }

    #[inline]
    fn decode_number<V>(self, visitor: V) -> Result<V::Ok, Self::Error>
    where
        V: Visitor<'de, Self::Cx, Error = Self::Error, Allocator = Self::Allocator>,
    {
        self.claim()?;
        self.decoder.decode_number(visitor)
    }

    #[inline]
    fn decode_any<V>(self, visitor: V) -> Result<V::Ok, V::Error>
    where
        V: Visitor<'de, Self::Cx, Error = Self::Error, Allocator = Self::Allocator>,
    {
        self.claim()?;
        self.decoder.decode_any(visitor)
    }
}
