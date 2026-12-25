//! Which sample of a file counts, and what to say when that isn't clear.

use super::super::{filter::Filter, words::excerpt};
use super::people::place_of;
use super::people_fault::PeopleFault;
use super::{CastFault, Column, Header, SortOrder, TableColumn, TableColumns};

const LISTED_NAMES: usize = 20;

/// Said when the file has several samples and the filter reads none of them.
pub fn sample_note(header: &Header) -> Option<String> {
    let count = header.samples().len();
    (count > 1).then(|| {
        format!(
            "This file has {count} samples, and a match may belong to any of them. Add --sample NAME to pick one."
        )
    })
}

/// The places of the samples that the filter, the sort and the table read. See [`Cast`](super::Cast) for a file whose people are known.
pub fn samples(
    header: &Header,
    filter: Option<&Filter<Column>>,
    order: Option<&SortOrder>,
    columns: Option<&TableColumns>,
    chosen: Option<&str>,
) -> Result<Vec<usize>, CastFault> {
    let names = header.samples();
    let Some(chosen) = chosen else {
        let is_sample =
            |column| matches!(column, TableColumn::Field(field) if field.id.is_sample());
        let reader = if filter.is_some_and(|filter| filter.names(&Column::is_sample)) {
            Some("filter")
        } else if order.is_some_and(|order| order.names(&Column::is_sample)) {
            Some("sort")
        } else {
            columns
                .filter(|columns| columns.iter().any(|(_, column)| is_sample(column)))
                .map(|_| "table")
        };
        if names.len() > 1
            && let Some(reader) = reader
        {
            return Err(CastFault::People(PeopleFault::SeveralSamples {
                reader,
                samples: names.to_vec(),
            }));
        }
        return Ok(if names.len() == 1 {
            vec![0]
        } else {
            Vec::new()
        });
    };
    let place = place_of(names, chosen).map_err(CastFault::People)?;
    Ok(vec![place])
}

/// The first of the names, and how many more there are.
pub(super) fn listed(names: &[String]) -> String {
    let mut shown: Vec<String> = names
        .iter()
        .take(LISTED_NAMES)
        .map(|name| excerpt(name))
        .collect();
    if names.len() > LISTED_NAMES {
        shown.push(format!("and {} more", names.len() - LISTED_NAMES));
    }
    shown.join(", ")
}
