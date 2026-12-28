//! What can come next in a line that somebody still types. The reader of whole lines says it, so that
//! the two never differ.

use super::{Field, Owner, read};

/// Where the word that is being typed starts, in bytes, and what can stand there.
#[derive(Debug)]
pub(crate) struct Next<F: 'static> {
    pub(crate) from: usize,
    pub(crate) wants: Wants<F>,
}

/// What a line can go on with.
#[derive(Debug)]
pub(crate) enum Wants<F: 'static> {
    /// A field, `not` or a bracket.
    Field,
    /// How to compare this field, of this owner if a name stands before it.
    Test(&'static Field<F>, Option<&'static Owner<F>>),
    /// A value to compare it with.
    Value(&'static Field<F>, Option<&'static Owner<F>>),
    /// The bracket of a list.
    List,
    /// Another value in a list, or the end of the list.
    More,
    /// `and`, `or`, or the bracket that closes a group.
    Join { closes: bool },
}

pub(crate) fn next<F: Copy>(line: &str, fields: &'static [Field<F>]) -> Option<Next<F>> {
    read::next(line, fields)
}

/// A value as a line needs it: in quotes, unless it reads as one word.
pub(crate) fn written(value: &str) -> String {
    read::quoted(value)
}
