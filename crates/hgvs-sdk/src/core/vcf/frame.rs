//! Nullable columns for data frames. A null's cause travels beside its value.
use super::{Cell, Column, State, TableColumn};
use crate::filter::Kind;

/// One homogeneous column. Integers never travel through floating point.
#[derive(Debug)]
pub enum Values {
    /// Positions and counts.
    Integer(Vec<Option<u64>>),
    /// Quality scores and fractions.
    Number(Vec<Option<f64>>),
    /// Filter flags.
    Boolean(Vec<Option<bool>>),
    /// Labels and identifiers.
    Text(Vec<Option<String>>),
    /// Partners for each displayed line of a two_hits result.
    Partners(Vec<Vec<super::Partner>>),
}

impl Values {
    /// JSON Schema name, shared by the column reference and frame readers.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Integer(_) => "integer",
            Self::Number(_) => "number",
            Self::Boolean(_) => "boolean",
            Self::Text(_) => "string",
            Self::Partners(_) => "array",
        }
    }
}

impl TableColumn {
    /// The representation of this column in a data frame.
    pub fn values(self) -> Values {
        match self {
            Self::Field(f) | Self::Of(f, _) => match f.id {
                Column::Position
                | Column::AltReads
                | Column::GnomadHom
                | Column::GnomadHemi
                | Column::GnomadMaxAn => Values::Integer(Vec::new()),
                // There can be several records, with separate star counts.
                Column::ClinVarId | Column::ClinVarStars | Column::ClinVarTumorStars => {
                    Values::Text(Vec::new())
                }
                _ => match f.kind {
                    Kind::Flag => Values::Boolean(Vec::new()),
                    Kind::Number => Values::Number(Vec::new()),
                    _ => Values::Text(Vec::new()),
                },
            },
            Self::Only(_) if self.numeric() => Values::Integer(Vec::new()),
            Self::Only(_) => Values::Text(Vec::new()),
        }
    }
}

/// A named column of a VCF question, one value for each displayed line.
#[derive(Debug)]
pub struct FrameColumn {
    /// Name as requested.
    pub name: String,
    /// The typed values.
    pub values: Values,
    /// For each null, the reason it is null. Empty when there are no nulls.
    pub states: Vec<Option<&'static str>>,
}

impl FrameColumn {
    /// Name of the companion column explaining absent values.
    pub fn state_name(&self) -> String {
        format!("{}_state", self.name)
    }

    /// Append a single result cell. Reject invalid data instead of silently losing it.
    pub fn push(&mut self, cell: Cell) -> Result<(), String> {
        let (value, state) = match cell {
            Cell::Text(text)
                if (text.is_empty() && !self.name.eq_ignore_ascii_case(super::table::WARNINGS))
                    || (self.name.eq_ignore_ascii_case("id") && text == ".") =>
            {
                (None, Some("missing"))
            }
            Cell::Text(text) => (Some(text), None),
            Cell::Without { state, .. } => (
                None,
                Some(match state {
                    State::None => "missing",
                    State::Unknown => "unknown",
                    State::Refused => "refused",
                    State::Failed => "failed",
                    State::Skipped => "skipped",
                    State::Waiting => "waiting",
                }),
            ),
        };
        fn append<T: std::str::FromStr>(
            column: &mut Vec<Option<T>>,
            value: Option<String>,
            name: &str,
        ) -> Result<usize, String> {
            let parsed = value
                .map(|s| s.parse())
                .transpose()
                .map_err(|_| format!("Invalid value in column '{name}'."))?;
            column.push(parsed);
            Ok(column.len())
        }
        let len = match &mut self.values {
            Values::Partners(_) => return Err("Partners need a row and a change.".into()),
            Values::Text(c) => {
                c.push(value);
                c.len()
            }
            Values::Boolean(c) => append(c, value, &self.name)?,
            Values::Integer(c) => append(c, value, &self.name)?,
            Values::Number(c) => append(c, value, &self.name)?,
        };
        if state.is_some() || !self.states.is_empty() {
            self.states.resize(len - 1, None);
            self.states.push(state);
        }
        Ok(())
    }
}
