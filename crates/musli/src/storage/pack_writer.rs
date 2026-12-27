use core::cell::Cell;

use crate::alloc::Vec;
use crate::{Context, Writer};

/// The last optional value in a pack for which it is not yet known that something
/// has been written after it.
#[derive(Clone, Copy)]
enum State {
    /// There is no such value.
    Open,
    /// The value is present, but nothing had been written for it when the writer
    /// was at the given position.
    Some(usize),
    /// The value is absent, and the writer was at the given position.
    None(usize),
}

/// Keeps track of optional values in packs.
///
/// Optional values in a pack are written without a marker, so one is decoded as
/// absent only if the input ends where it would be. This ensures that every
/// value which is written can be told apart from the others in that way.
///
/// What is written is not checked as it's written. Instead the position of the
/// writer is compared to where the last optional value was, once there is another
/// one or the output ends.
pub(crate) struct PackState {
    state: Cell<State>,
    /// Used as the position of writers which do not have one.
    written: Cell<usize>,
}

impl PackState {
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            state: Cell::new(State::Open),
            written: Cell::new(0),
        }
    }

    /// Check that the output can end here.
    #[inline]
    pub(crate) fn finish<C, W>(&self, cx: C, writer: &W) -> Result<(), C::Error>
    where
        C: Context,
        W: Writer,
    {
        match self.settle(cx, writer)? {
            State::Some(..) => Err(empty_some(cx)),
            _ => Ok(()),
        }
    }

    #[inline]
    fn position<W>(&self, writer: &W) -> usize
    where
        W: Writer,
    {
        match writer.position() {
            Some(position) => position,
            None => self.written.get(),
        }
    }

    /// Account for what has been written since the last optional value.
    #[cfg_attr(debug_assertions, inline)]
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn settle<C, W>(&self, cx: C, writer: &W) -> Result<State, C::Error>
    where
        C: Context,
        W: Writer,
    {
        let state = self.state.get();

        match state {
            State::Some(at) if at != self.position(writer) => {
                self.state.set(State::Open);
                Ok(State::Open)
            }
            State::None(at) if at != self.position(writer) => Err(after_none(cx)),
            state => Ok(state),
        }
    }
}

/// A writer which keeps track of optional values in packs.
pub struct PackWriter<'a, W> {
    writer: W,
    state: &'a PackState,
}

impl<'a, W> PackWriter<'a, W>
where
    W: Writer,
{
    #[inline]
    pub(crate) fn new(writer: W, state: &'a PackState) -> Self {
        Self { writer, state }
    }

    /// Indicate that an optional value in a pack is present.
    #[inline]
    pub(super) fn pack_some<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        if let State::None(..) = self.state.settle(cx, &self.writer)? {
            return Err(after_none(cx));
        }

        let at = self.state.position(&self.writer);
        self.state.state.set(State::Some(at));
        Ok(())
    }

    /// Indicate that an optional value in a pack is absent.
    #[inline]
    pub(super) fn pack_none<C>(&mut self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        if let State::Some(..) = self.state.settle(cx, &self.writer)? {
            return Err(empty_some(cx));
        }

        let at = self.state.position(&self.writer);
        self.state.state.set(State::None(at));
        Ok(())
    }

    /// Check what the pack which ends here has written, so that an error is
    /// reported where it belongs.
    #[cfg_attr(debug_assertions, inline)]
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(super) fn finish_pack<C>(&self, cx: C) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.state.settle(cx, &self.writer)?;
        Ok(())
    }

    #[inline]
    fn advance(&self, len: usize) {
        if self.writer.position().is_none() {
            let written = self.state.written.get();
            self.state.written.set(written.wrapping_add(len));
        }
    }
}

impl<'a, W> Writer for PackWriter<'a, W>
where
    W: Writer,
{
    type Ok = W::Ok;
    type Mut<'this>
        = PackWriter<'a, W::Mut<'this>>
    where
        Self: 'this;

    #[inline]
    fn finish<C>(&mut self, cx: C) -> Result<Self::Ok, C::Error>
    where
        C: Context,
    {
        self.writer.finish(cx)
    }

    #[inline]
    fn borrow_mut(&mut self) -> Self::Mut<'_> {
        PackWriter {
            writer: self.writer.borrow_mut(),
            state: self.state,
        }
    }

    #[inline]
    fn position(&self) -> Option<usize> {
        Some(self.state.position(&self.writer))
    }

    #[inline]
    fn extend<C>(&mut self, cx: C, buffer: Vec<u8, C::Allocator>) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.advance(buffer.len());
        self.writer.extend(cx, buffer)
    }

    #[inline]
    fn write_bytes<C>(&mut self, cx: C, bytes: &[u8]) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.advance(bytes.len());
        self.writer.write_bytes(cx, bytes)
    }

    #[inline]
    fn write_byte<C>(&mut self, cx: C, b: u8) -> Result<(), C::Error>
    where
        C: Context,
    {
        self.advance(1);
        self.writer.write_byte(cx, b)
    }
}

#[cold]
fn after_none<C>(cx: C) -> C::Error
where
    C: Context,
{
    cx.message(
        "Nothing can be encoded after an optional value which is `None` in a packed container, \
        since it would be decoded as that value",
    )
}

#[cold]
fn empty_some<C>(cx: C) -> C::Error
where
    C: Context,
{
    cx.message(
        "An optional value which is `Some` of something empty at the end of a packed container \
        would be decoded as `None`",
    )
}
