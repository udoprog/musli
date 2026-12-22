use core::mem::size_of;
use core::slice;

use crate::endian::{ByteOrder, Native};
use crate::error::{CoerceError, CoerceErrorKind, ErrorKind};
use crate::slice::{BinarySearch, Slice, binary_search_by, load_element};
use crate::stack::Stack;
use crate::{Buf, Error, Ref, ZeroCopy};

use super::{Flavor, LinksRef, NodeRef, StackEntry, find_parent};

pub(super) struct Walk<'a, 'buf, T, E, F, S>
where
    T: ZeroCopy,
    E: ByteOrder,
    F: Flavor,
    S: Stack<StackEntry<'buf, T, E, F>>,
{
    // Buffer being walked.
    buf: &'buf Buf,
    // State of the current walker.
    state: WalkState<'a, 'buf, T, E, F>,
    // A stack which indicates the links who's children we should visit next,
    // and an index corresponding to the child to visit.
    stack: S,
    // The number of nodes which can still be visited. A trie never refers to
    // the same node twice, so visiting more nodes than fit in the buffer means
    // that it's malformed. Without this, visiting nodes which share children
    // could take exponential time.
    remaining: usize,
}

impl<'a, 'buf, T, E, F, S> Walk<'a, 'buf, T, E, F, S>
where
    T: ZeroCopy,
    E: ByteOrder,
    F: Flavor,
    S: Stack<StackEntry<'buf, T, E, F>>,
{
    pub(super) fn find(buf: &'buf Buf, links: LinksRef<T, E, F>, prefix: &'a [u8]) -> Self {
        Self {
            buf,
            state: WalkState::Find(links, prefix),
            stack: S::new(),
            remaining: Self::max_nodes(buf),
        }
    }

    fn max_nodes(buf: &Buf) -> usize {
        buf.len()
            .checked_div(size_of::<NodeRef<T, E, F>>())
            .unwrap_or_default()
    }

    pub(super) fn poll(&mut self) -> Result<Option<(&'buf [u8], &'buf T)>, Error> {
        'outer: loop {
            // NB: If nothing is found or there is an error while finding it, the
            // state is left with an empty stack. This causes the iterator to
            // continuously return `None`.
            match self.state {
                WalkState::Find(this, &[]) => {
                    self.state = WalkState::Stack;
                    let iter = self.buf.load(this.values)?.iter();

                    if !self.stack.try_push((this, 0, &[])) {
                        return Err(Error::new(ErrorKind::StackOverflow {
                            capacity: S::CAPACITY,
                        }));
                    }

                    self.state = WalkState::Values(&[], iter);
                    continue;
                }
                WalkState::Find(this, string) => {
                    self.state = WalkState::Stack;

                    let mut this = this;
                    let mut string = string;
                    let mut len = 0usize;
                    let mut root = true;

                    let node = loop {
                        let search = binary_search_by(self.buf, this.children, |c| {
                            Ok(self.buf.load(c.string)?.cmp(string))
                        })?;

                        let n = match search {
                            BinarySearch::Found(n) => {
                                break load_element(self.buf, this.children, n)?;
                            }
                            BinarySearch::Missing(n) => n,
                        };

                        if let Some((child, rest)) = find_parent(self.buf, this, root, n, string)? {
                            len = len.saturating_add(child.string.len());
                            string = rest;
                            this = child.links;
                            root = false;
                            continue;
                        }

                        // The string might end inside of the string of a child,
                        // which comes after it. Since siblings do not share a
                        // prefix there is only one.
                        if n >= this.children.len() {
                            continue 'outer;
                        }

                        let child = load_element(self.buf, this.children, n)?;

                        if !self.buf.load(child.string)?.starts_with(string) {
                            continue 'outer;
                        }

                        break child;
                    };

                    let prefix = prefix_string(node.string, len)?;
                    let prefix = self.buf.load(prefix)?;

                    if !self.stack.try_push((node.links, 0, prefix)) {
                        return Err(Error::new(ErrorKind::StackOverflow {
                            capacity: S::CAPACITY,
                        }));
                    }

                    self.state =
                        WalkState::Values(prefix, self.buf.load(node.links.values)?.iter());
                }
                WalkState::Values(prefix, ref mut values) => {
                    let Some(value) = values.next() else {
                        self.state = WalkState::Stack;
                        continue;
                    };

                    return Ok(Some((prefix, value)));
                }
                WalkState::Stack => loop {
                    let Some((links, index, prefix)) = self.stack.pop() else {
                        break 'outer;
                    };

                    if index >= links.children.len() {
                        continue;
                    }

                    let Some(remaining) = self.remaining.checked_sub(1) else {
                        return Err(Error::new(ErrorKind::TrieNodeOverflow {
                            max: Self::max_nodes(self.buf),
                        }));
                    };

                    self.remaining = remaining;

                    let node = load_element(self.buf, links.children, index)?;
                    // NB: Only the root has an empty prefix and children.
                    node.check_string(prefix.is_empty() && index == 0)?;

                    let new_prefix = prefix_string(node.string, prefix.len())?;
                    let new_prefix = self.buf.load(new_prefix)?;

                    self.state =
                        WalkState::Values(new_prefix, self.buf.load(node.links.values)?.iter());

                    if !self.stack.try_push((links, index + 1, prefix)) {
                        return Err(Error::new(ErrorKind::StackOverflow {
                            capacity: S::CAPACITY,
                        }));
                    }

                    if !self.stack.try_push((node.links, 0, new_prefix)) {
                        return Err(Error::new(ErrorKind::StackOverflow {
                            capacity: S::CAPACITY,
                        }));
                    }

                    continue 'outer;
                },
            }
        }

        Ok(None)
    }
}

/// Calculate a prefix string based on an existing string in the trie.
///
/// We use the fact that during construction the trie must have been provided a
/// complete string reference, so any substring that we constructed must be
/// prefixed with its complete counterpart.
fn prefix_string<S>(string: S, prefix_len: usize) -> Result<Ref<[u8], Native, usize>, CoerceError>
where
    S: Slice<u8>,
{
    // NB: All of these operations have to be checked, since they are preformed
    // over untrusted data and we'd like to avoid a panic.

    let string_offset = string.offset();
    let string_len = string.len();

    let Some(real_start) = string_offset.checked_sub(prefix_len) else {
        return Err(CoerceError::new(CoerceErrorKind::Underflow {
            at: string_offset,
            len: prefix_len,
        }));
    };

    let Some(real_end) = string_offset.checked_add(string_len) else {
        return Err(CoerceError::new(CoerceErrorKind::Overflow {
            at: string_offset,
            len: string_len,
        }));
    };

    Ref::try_with_metadata(real_start, real_end - real_start)
}

enum WalkState<'a, 'buf, T, E, F>
where
    T: ZeroCopy,
    E: ByteOrder,
    F: Flavor,
{
    // Initial state where we need to lookup the specified prefix in the trie.
    Find(LinksRef<T, E, F>, &'a [u8]),
    // Values are being yielded.
    Values(&'buf [u8], slice::Iter<'buf, T>),
    // Stack traversal.
    Stack,
}
