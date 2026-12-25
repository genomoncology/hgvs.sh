//! Columns of numbers that take little room.

use std::collections::BTreeMap;

/// How many values are remembered with their place, so that most need no search.
const REMEMBERED: usize = 1 << 10;

/// One number for each allele of a block.
#[derive(Debug)]
pub(super) enum Numbers {
    /// As they came, while the block still grows, or because nearly all differ.
    Each(Vec<u64>),
    /// The same, when none is large.
    Small(Box<[u32]>),
    /// All are the same.
    Same(u64),
    /// Each distinct value once, and which of them each allele has.
    Byte(Box<[u64]>, Box<[u8]>),
    /// The same with room for more distinct values.
    Short(Box<[u64]>, Box<[u16]>),
}

impl Default for Numbers {
    fn default() -> Self {
        Self::Each(Vec::new())
    }
}

impl Numbers {
    pub(super) fn push(&mut self, value: u64) {
        if let Self::Each(values) = self {
            values.push(value);
        }
    }

    /// The value in this place. Zero if there is none.
    pub(super) fn get(&self, index: usize) -> u64 {
        let value = match self {
            Self::Each(values) => values.get(index).copied(),
            Self::Small(values) => values.get(index).copied().map(u64::from),
            Self::Same(value) => Some(*value),
            Self::Byte(distinct, places) => places
                .get(index)
                .and_then(|place| distinct.get(usize::from(*place)).copied()),
            Self::Short(distinct, places) => places
                .get(index)
                .and_then(|place| distinct.get(usize::from(*place)).copied()),
        };
        value.unwrap_or_default()
    }

    /// Take as little room as the values allow. No more can be added afterwards.
    pub(super) fn pack(&mut self) {
        let Self::Each(values) = self else { return };
        let small = values.iter().all(|value| u32::try_from(*value).is_ok());
        // More distinct values than this take more room than leaving each in its place.
        let most = values.len() * if small { 2 } else { 6 } / 8;
        if let Some((distinct, places)) = distinct(values, most.clamp(1, 1 << 16)) {
            *self = match (distinct.as_slice(), narrow(&places)) {
                ([value], _) => Self::Same(*value),
                (_, Some(places)) => Self::Byte(distinct.into(), places),
                _ => Self::Short(distinct.into(), narrow(&places).unwrap_or_default()),
            };
        } else if small {
            let small = values.iter().filter_map(|value| u32::try_from(*value).ok());
            *self = Self::Small(small.collect());
        } else {
            values.shrink_to_fit();
        }
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Each(values) => values.capacity() * 8,
            Self::Small(values) => values.len() * 4,
            Self::Same(_) => 0,
            Self::Byte(distinct, places) => distinct.len() * 8 + places.len(),
            Self::Short(distinct, places) => distinct.len() * 8 + places.len() * 2,
        }
    }
}

/// Each value once, in the order they first appear, and which of them is in each place. None if
/// there are more than `most`.
fn distinct(values: &[u64], most: usize) -> Option<(Vec<u64>, Vec<u32>)> {
    let mut known = BTreeMap::new();
    let mut found = Vec::new();
    let mut remembered = vec![None; REMEMBERED];
    let mut places = Vec::with_capacity(values.len());
    for value in values {
        let slot = remembered.get_mut(slot(*value))?;
        if let Some((seen, place)) = slot
            && seen == value
        {
            places.push(*place);
            continue;
        }
        let next = u32::try_from(found.len()).ok()?;
        let place = *known.entry(*value).or_insert(next);
        if place == next {
            if found.len() == most {
                return None;
            }
            found.push(*value);
        }
        *slot = Some((*value, place));
        places.push(place);
    }
    Some((found, places))
}

/// Spreads the values over the places to remember them in. The bits of a decimal number differ
/// mostly at the upper end.
fn slot(value: u64) -> usize {
    let mixed = value.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 54;
    usize::try_from(mixed).unwrap_or_default() % REMEMBERED
}

/// None if one of the places needs more room.
fn narrow<T: TryFrom<u32>>(places: &[u32]) -> Option<Box<[T]>> {
    places
        .iter()
        .map(|place| T::try_from(*place).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Numbers;

    /// What is packed must be what was there, in every shape, and the shape must save room.
    #[test]
    fn packing_changes_no_value() {
        let count = 70_000;
        let cases: [(&str, Vec<u64>, usize); 6] = [
            ("the same", vec![u64::MAX; count], 0),
            (
                "few",
                (0..count)
                    .map(|i| (i % 200) as u64 * u64::from(u32::MAX))
                    .collect(),
                2,
            ),
            (
                "many",
                (0..count)
                    .map(|i| (i % 5_000) as u64 * u64::from(u32::MAX))
                    .collect(),
                3,
            ),
            ("small", (0..count).map(|i| i as u64).collect(), 4),
            (
                "large",
                (0..count).map(|i| i as u64 * u64::from(u32::MAX)).collect(),
                8,
            ),
            (
                "mixed",
                (0..count)
                    .map(|i| if i % 9 == 0 { u64::MAX } else { i as u64 })
                    .collect(),
                8,
            ),
        ];
        for (name, values, most) in cases {
            let mut numbers = Numbers::default();
            values.iter().for_each(|value| numbers.push(*value));
            numbers.pack();
            let read: Vec<_> = (0..count).map(|i| numbers.get(i)).collect();
            assert_eq!(read, values, "{name}");
            assert!(
                numbers.bytes() <= most * count,
                "{name}: {}",
                numbers.bytes()
            );
        }
    }
}
