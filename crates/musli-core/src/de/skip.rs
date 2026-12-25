/// Indicates if skipping was performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Skip {
    /// Indicates that skipping was not supported.
    Unsupported,
    /// Indicates that skipping was successfully performed.
    Skipped,
}

impl Skip {
    /// Indicates if a skip was not supported.
    #[inline(always)]
    pub const fn is_unsupported(self) -> bool {
        matches!(self, Skip::Unsupported)
    }

    /// Indicates if a skip was performed.
    #[inline(always)]
    pub const fn is_skipped(self) -> bool {
        matches!(self, Skip::Skipped)
    }
}
