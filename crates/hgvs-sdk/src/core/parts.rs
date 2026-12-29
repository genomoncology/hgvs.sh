//! The fields of an answer that this version doesn't know, collected from the `more` of its parts.

use super::{ClinVar, ValidationIssue};
use serde_json::{Map, Value};

/// A part of an answer, or several.
pub(super) trait Part {
    /// The unknown fields in it, each inside the part that it came in, if there are any.
    fn rest(&self) -> Option<Value>;

    /// The same, taking each `more` out so that only the known fields remain.
    fn take_rest(&mut self) -> Option<Value>;
}

impl<T: Part> Part for Option<T> {
    fn rest(&self) -> Option<Value> {
        self.as_ref()?.rest()
    }

    fn take_rest(&mut self) -> Option<Value> {
        self.as_mut()?.take_rest()
    }
}

impl<T: Part + ?Sized> Part for Box<T> {
    fn rest(&self) -> Option<Value> {
        T::rest(self)
    }

    fn take_rest(&mut self) -> Option<Value> {
        T::take_rest(self)
    }
}

fn collect_vec(all: Vec<Option<Value>>) -> Option<Value> {
    all.iter().any(Option::is_some).then(|| {
        all.into_iter()
            .map(|one| one.unwrap_or_else(|| Map::new().into()))
            .collect()
    })
}

impl<T: Part> Part for Vec<T> {
    fn rest(&self) -> Option<Value> {
        self.as_slice().rest()
    }

    fn take_rest(&mut self) -> Option<Value> {
        self.as_mut_slice().take_rest()
    }
}

impl<T: Part> Part for [T] {
    fn rest(&self) -> Option<Value> {
        collect_vec(self.iter().map(T::rest).collect())
    }

    fn take_rest(&mut self) -> Option<Value> {
        collect_vec(self.iter_mut().map(T::take_rest).collect())
    }
}

pub(super) fn with_parts<const N: usize>(
    mut all: Map<String, Value>,
    parts: [(&str, Option<Value>); N],
) -> Option<Value> {
    all.extend(
        parts
            .into_iter()
            .filter_map(|(name, part)| Some((name.to_owned(), part?))),
    );
    (!all.is_empty()).then(|| all.into())
}

/// Each type, and which of its fields hold parts.
macro_rules! parts {
    ($($name:ident $($field:ident)*;)*) => {$(
        impl parts::Part for $name {
            fn rest(&self) -> Option<Value> {
                parts::with_parts(self.more.clone(), [$((stringify!($field), self.$field.rest())),*])
            }

            fn take_rest(&mut self) -> Option<Value> {
                parts::with_parts(
                    std::mem::take(&mut self.more),
                    [$((stringify!($field), self.$field.take_rest())),*],
                )
            }
        }

        impl $name {
            /// Every field that this version doesn't know, each inside the part that it came in. A list
            /// keeps the place of each entry, with `{}` for one that has no such field.
            pub fn unknown(&self) -> Map<String, Value> {
                match parts::Part::rest(self) {
                    Some(Value::Object(fields)) => fields,
                    _ => Map::new(),
                }
            }

            /// The same, taking each `more` out so that serializing writes only the known fields.
            #[doc(hidden)]
            pub fn take_unknown(&mut self) -> Map<String, Value> {
                match parts::Part::take_rest(self) {
                    Some(Value::Object(fields)) => fields,
                    _ => Map::new(),
                }
            }
        }
    )*};
}

impl Part for ClinVar {
    fn rest(&self) -> Option<Value> {
        let (records, at_place) = match self {
            Self::Records { records, .. } => (records.rest(), None),
            Self::Empty { at_place, .. } => (None, at_place.rest()),
        };
        let (only_together, as_haplotype, listed_by_name, more) = self.beside();
        let parts = [
            ("records", records),
            ("at_place", at_place),
            ("only_together", only_together.rest()),
            ("as_haplotype", as_haplotype.rest()),
            ("listed_by_name", listed_by_name.rest()),
        ];
        with_parts(more.clone(), parts)
    }

    fn take_rest(&mut self) -> Option<Value> {
        let (records, at_place, only_together, as_haplotype, listed_by_name, more) = match self {
            Self::Records {
                records,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            } => (
                records.take_rest(),
                None,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            ),
            Self::Empty {
                at_place,
                only_together,
                as_haplotype,
                listed_by_name,
                more,
                ..
            } => (
                None,
                at_place.take_rest(),
                only_together,
                as_haplotype,
                listed_by_name,
                more,
            ),
        };
        let parts = [
            ("records", records),
            ("at_place", at_place),
            ("only_together", only_together.take_rest()),
            ("as_haplotype", as_haplotype.take_rest()),
            ("listed_by_name", listed_by_name.take_rest()),
        ];
        with_parts(std::mem::take(more), parts)
    }
}

impl Part for ValidationIssue {
    fn rest(&self) -> Option<Value> {
        let (Self::InvalidInput { more, .. } | Self::ReferenceMismatch { more, .. }) = self;
        with_parts(more.clone(), [])
    }

    fn take_rest(&mut self) -> Option<Value> {
        let (Self::InvalidInput { more, .. } | Self::ReferenceMismatch { more, .. }) = self;
        with_parts(std::mem::take(more), [])
    }
}
