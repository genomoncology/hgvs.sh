//! The conditions of a line, so that a page can show them without a reader of its own.

use super::{Field, Filter, FilterError, MISSING, read};
use serde::{Deserialize, Serialize};

/// A part that `and` joins outside any brackets, or else the whole line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    /// As it was typed.
    pub text: String,
    /// Where the text starts, counting characters from 1.
    pub position: usize,
    /// What it says. None if it is about more than one condition, or has brackets around it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simple: Option<Simple>,
}

/// One condition on one field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Simple {
    /// The field's own name.
    pub field: String,
    /// Whether it must not hold. `!=` is a comparison of its own.
    pub not: bool,
    /// How the field is compared.
    pub test: Comparison,
    /// What it is compared with, without quotes. A word that the field lists has its spelling.
    pub values: Vec<String>,
    /// For [`Comparison::In`] and [`Comparison::Has`]: the list holds `missing` too.
    #[serde(default, skip_serializing_if = "is_false")]
    pub or_missing: bool,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "Serde passes a reference"
)]
fn is_false(flag: &bool) -> bool {
    !flag
}

/// How a condition compares its field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Comparison {
    /// A flag that stands alone.
    #[serde(rename = "is")]
    Is,
    /// One of a list.
    #[serde(rename = "in")]
    In,
    /// One of a list is among its terms.
    #[serde(rename = "has")]
    Has,
    /// Between two numbers, or one of them.
    #[serde(rename = "range")]
    Range,
    /// There is no value.
    #[serde(rename = "missing")]
    Missing,
    /// The same.
    #[serde(rename = "=")]
    Equal,
    /// Not the same.
    #[serde(rename = "!=")]
    NotEqual,
    /// Less.
    #[serde(rename = "<")]
    Less,
    /// Less or the same.
    #[serde(rename = "<=")]
    AtMost,
    /// More.
    #[serde(rename = ">")]
    More,
    /// More or the same.
    #[serde(rename = ">=")]
    AtLeast,
}

impl Comparison {
    pub(super) fn of(sign: &str) -> Self {
        match sign {
            "!=" => Self::NotEqual,
            "<" => Self::Less,
            "<=" => Self::AtMost,
            ">" => Self::More,
            ">=" => Self::AtLeast,
            _ => Self::Equal,
        }
    }

    fn sign(self) -> &'static str {
        match self {
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::AtMost => "<=",
            Self::More => ">",
            Self::AtLeast => ">=",
            Self::In => "in",
            Self::Has => "has",
            Self::Equal | Self::Is | Self::Range | Self::Missing => "=",
        }
    }
}

impl Simple {
    /// The condition as a line, with the quotes that its values need. It fails as
    /// [`Filter::parse`] does if a line can't say it.
    ///
    /// ```
    /// # use hgvs_sh::{filter::{Comparison, Filter, Simple}, vcf::COLUMNS};
    /// let condition = Simple {
    ///     field: "clinvar".into(),
    ///     not: true,
    ///     test: Comparison::In,
    ///     values: vec!["Benign".into(), "Likely benign".into()],
    ///     or_missing: true,
    /// };
    /// let line = condition.line(COLUMNS)?;
    /// assert_eq!(line, r#"not clinvar in (Benign, "Likely benign", missing)"#);
    /// let filter = Filter::parse(&line, COLUMNS)?;
    /// assert_eq!(filter.steps()[0].simple, Some(condition));
    /// # Ok::<(), hgvs_sh::filter::FilterError>(())
    /// ```
    pub fn line<F: Copy>(&self, fields: &'static [Field<F>]) -> Result<String, FilterError> {
        let field = read::quoted(&self.field);
        let mut values: Vec<_> = self
            .values
            .iter()
            .map(|value| read::quoted(value))
            .collect();
        let condition = match self.test {
            Comparison::Is => field,
            Comparison::Missing => format!("{field} = {MISSING}"),
            Comparison::Has if values.len() == 1 && !self.or_missing => {
                format!("{field} has {}", values.concat())
            }
            Comparison::In | Comparison::Has => {
                values.extend(self.or_missing.then(|| MISSING.to_owned()));
                format!("{field} {} ({})", self.test.sign(), values.join(", "))
            }
            Comparison::Range => format!("{field} in {}", values.join("..")),
            test => format!("{field} {} {}", test.sign(), values.join(" ")),
        };
        let line = if self.not {
            format!("not {condition}")
        } else {
            condition
        };
        Filter::parse(&line, fields).map(|_| line)
    }
}
