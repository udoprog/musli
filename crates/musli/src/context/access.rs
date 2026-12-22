use core::cell::Cell;

/// Guarded access to some underlying state.
pub(crate) struct Access {
    state: Cell<isize>,
}

impl Access {
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            state: Cell::new(0),
        }
    }

    #[inline]
    pub(crate) fn shared(&self) -> Shared<'_> {
        let state = self.state.get();

        if state > 0 {
            panic!("Context is exclusively held")
        }

        if state == isize::MIN {
            crate::no_std::abort("access state overflowed");
        }

        self.state.set(state - 1);
        Shared { access: self }
    }

    /// Acquire exclusive access, unless the state is already being accessed.
    #[inline]
    pub(crate) fn exclusive(&self) -> Option<Exclusive<'_>> {
        if self.state.get() != 0 {
            return None;
        }

        self.state.set(1);
        Some(Exclusive { access: self })
    }
}

/// A shared access to some underlying state.
pub(crate) struct Shared<'a> {
    access: &'a Access,
}

impl Drop for Shared<'_> {
    #[inline]
    fn drop(&mut self) {
        self.access.state.set(self.access.state.get() + 1);
    }
}

impl Clone for Shared<'_> {
    #[inline]
    fn clone(&self) -> Self {
        self.access.shared()
    }
}

/// An exclusive access to some underlying state.
pub(crate) struct Exclusive<'a> {
    access: &'a Access,
}

impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        self.access.state.set(0);
    }
}
