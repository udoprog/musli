use core::fmt;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SizeHintKind {
    /// The length isn't known.
    #[default]
    Any,
    /// The length is exactly known.
    Exact(usize),
}

/// The number of elements in something being decoded, if it is known.
///
/// Decoders return this to let a collection reserve space for its elements. The
/// size usually comes from the input, so it can't be trusted. Put a limit on
/// how much memory is reserved because of it.
///
/// # Examples
///
/// ```
/// use musli::de::SizeHint;
///
/// fn with_capacity(hint: SizeHint) -> Vec<u32> {
///     Vec::with_capacity(hint.or_default().min(1024))
/// }
///
/// assert_eq!(with_capacity(SizeHint::any()).capacity(), 0);
/// assert!(with_capacity(SizeHint::exact(16)).capacity() >= 16);
/// assert!(with_capacity(SizeHint::exact(usize::MAX)).capacity() >= 1024);
/// ```
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct SizeHint {
    kind: SizeHintKind,
}

impl SizeHint {
    /// Construct a size hint of unknown size.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::de::SizeHint;
    ///
    /// let hint = SizeHint::any();
    /// assert_eq!(hint.or_default(), 0);
    /// ```
    #[inline]
    pub const fn any() -> Self {
        SizeHint {
            kind: SizeHintKind::Any,
        }
    }

    /// Construct an exactly sized hint.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::de::SizeHint;
    ///
    /// let hint = SizeHint::exact(16);
    /// assert_eq!(hint.or_default(), 16);
    /// ```
    #[inline]
    pub const fn exact(length: usize) -> Self {
        SizeHint {
            kind: SizeHintKind::Exact(length),
        }
    }

    /// Get the size, or `0` if it is unknown.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::de::SizeHint;
    ///
    /// assert_eq!(SizeHint::any().or_default(), 0);
    /// assert_eq!(SizeHint::exact(16).or_default(), 16);
    /// ```
    #[inline]
    pub const fn or_default(self) -> usize {
        match self.kind {
            SizeHintKind::Any => 0,
            SizeHintKind::Exact(n) => n,
        }
    }

    /// Get the size, or `None` if it is unknown.
    ///
    /// # Examples
    ///
    /// ```
    /// use musli::de::SizeHint;
    ///
    /// assert_eq!(SizeHint::any().into_option(), None);
    /// assert_eq!(SizeHint::exact(16).into_option(), Some(16));
    /// ```
    #[inline]
    pub const fn into_option(self) -> Option<usize> {
        match self.kind {
            SizeHintKind::Any => None,
            SizeHintKind::Exact(n) => Some(n),
        }
    }
}

impl From<Option<usize>> for SizeHint {
    #[inline]
    fn from(value: Option<usize>) -> Self {
        let kind = match value {
            Some(n) => SizeHintKind::Exact(n),
            None => SizeHintKind::Any,
        };

        SizeHint { kind }
    }
}

impl fmt::Display for SizeHint {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            SizeHintKind::Any => write!(f, "unknown length"),
            SizeHintKind::Exact(length) => write!(f, "size {length}"),
        }
    }
}
