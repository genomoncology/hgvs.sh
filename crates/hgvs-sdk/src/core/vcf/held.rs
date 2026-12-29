//! What a field holds for one allele, so that a page can count the values to choose from.

use super::super::{AnnotationResult, filter::Value};
use super::{Column, reply::Reply};

/// Every value of a field for one allele, as a filter sees them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    /// Each text once. A flag has `yes` or `no`.
    pub texts: Vec<String>,
    /// Each number.
    pub numbers: Vec<f64>,
    /// Nobody can find out, so even whether there is a value is unknown.
    pub is_unknown: bool,
    /// The word that says why there is no value, for a field that has such words.
    pub without: Option<String>,
}

impl Held {
    /// From the value of a field that needs no lookup.
    pub fn in_file(value: Value<'_>) -> Self {
        let mut held = Self::default();
        held.add(value, usize::MAX);
        held
    }

    /// From an allele's reply, for a field that needs one.
    /// `has_names` as for [`RowFilter::with_names`](super::RowFilter::with_names).
    pub fn in_reply(column: Column, reply: &AnnotationResult, has_names: bool) -> Self {
        // Count only the main effect and the first spelling of a transcript or protein.
        let most = match column {
            Column::Transcript | Column::Protein | Column::Consequence => 1,
            _ => usize::MAX,
        };
        let mut held = Self::default();
        for value in Reply::new(reply, has_names).values(column) {
            held.add(value, most);
        }
        if !held.texts.is_empty() || !held.numbers.is_empty() {
            held.is_unknown = false;
        }
        held
    }

    /// Whether there is no value, which a filter finds with `missing`.
    pub fn is_missing(&self) -> bool {
        !self.is_unknown && self.texts.is_empty() && self.numbers.is_empty()
    }

    fn add(&mut self, value: Value<'_>, most: usize) {
        let mut add = |text: &str| {
            if !self.texts.iter().any(|known| known == text) {
                self.texts.push(text.to_owned());
            }
        };
        match value {
            Value::Missing => {}
            Value::Unknown => self.is_unknown = true,
            Value::Without { word, .. } => self.without = Some(word.to_owned()),
            Value::Flag(met) => add(if met { "yes" } else { "no" }),
            Value::Number(number) => self.numbers.push(number),
            Value::Text(text) => add(text),
            Value::Texts(texts) => texts.into_iter().take(most).for_each(add),
        }
    }
}
