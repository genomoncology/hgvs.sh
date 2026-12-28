//! One variant as the file alone has it, in the words that every viewer shows.

use super::super::filter::{Value, number};
use super::columns::Allele;
use super::looked_up::{FIRST, Looked, OTHERS, is_offered};
use super::present::{Variant, label};
use super::session::Capabilities;
use super::{COLUMNS, Column, Header, People, Role, Roles, Row};
use serde::Serialize;

/// In place of a value that the file doesn't have.
pub(super) const NOTHING: &str = "–";

/// What stands in a column of a viewer's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
    /// The chromosome and the position.
    Place,
    Field(Column),
    /// What the person in this place among those with a role has.
    Has(usize),
    /// In how many reads.
    Reads(usize),
    /// What a lookup says.
    Looked(&'static str),
}

/// A column of a viewer's table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewColumn {
    /// The name that a filter knows it by, or the person's role, or `reads`.
    pub name: &'static str,
    /// What stands above it.
    pub label: String,
    /// For a person's column, the name of the sample.
    pub sample: Option<String>,
    holds: Holds,
    /// The fields that put the rows in the order of this column. Empty if none does.
    order: Vec<Column>,
}

impl ViewColumn {
    /// Whether only a lookup knows what stands in it.
    pub fn looks_up(&self) -> bool {
        matches!(self.holds, Holds::Looked(_))
    }

    /// The line that sorts by it, if anything does.
    pub fn sort_line(&self, is_down: bool) -> Option<String> {
        let way = if is_down { " desc" } else { "" };
        let fields = self.order.iter();
        let fields: Vec<_> = fields
            .map(|field| format!("{}{way}", field.name()))
            .collect();
        (!fields.is_empty()).then(|| fields.join(", "))
    }
}

/// What one person has, by the file alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PersonInFile {
    /// The name of the sample.
    pub sample: String,
    /// What the person is, if the header says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// The copies of the allele, its share of the reads in a tumor and its normal sample, or the
    /// genotype of somebody without a role.
    pub has: String,
    /// The reads that show it, such as "12 of 30".
    pub reads: String,
    /// The share of the reads.
    pub share: String,
    /// The same as the caller states it.
    pub caller_share: String,
    /// The genotype's quality.
    pub quality: String,
}

/// One alternate allele with everything that the file has about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InFile {
    /// The number of its row, counting from 1.
    pub row: usize,
    /// CHROM and POS, such as "chr7:140,753,336".
    pub place: String,
    /// REF.
    pub reference: String,
    /// The allele itself.
    pub alternate: String,
    /// ID.
    pub id: String,
    /// QUAL.
    pub quality: String,
    /// Whether FILTER is PASS.
    pub passed: String,
    /// The names in FILTER, and what the header says about each.
    pub filters: Vec<(String, Option<String>)>,
    /// Everybody with a role, and then all others in the file's order.
    pub people: Vec<PersonInFile>,
    /// Why one of the parents doesn't matter here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
    /// The row as it stands in the file.
    pub line: String,
}

/// A number with a comma for each thousand and at most three digits behind the point.
pub(super) fn grouped(text: &str) -> String {
    let Some(value) = number(text) else {
        return text.to_owned();
    };
    let plain = rounded(&value.abs().to_string(), 3);
    let (whole, rest) = plain.split_once('.').unwrap_or((&plain, ""));
    let mut said = String::from(if value < 0.0 { "-" } else { "" });
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    let rest = rest.trim_end_matches('0');
    if !rest.is_empty() {
        said.push('.');
        said.push_str(rest);
    }
    said
}

/// A number's digits with this many behind the point. A half goes up.
fn rounded(digits: &str, places: usize) -> String {
    let (whole, rest) = digits.split_once('.').unwrap_or((digits, ""));
    let kept = rest.chars().chain(std::iter::repeat('0')).take(places);
    let mut all: Vec<char> = whole.chars().chain(kept).collect();
    if rest.chars().nth(places).is_some_and(|next| next >= '5') {
        let nines = all.iter().rev().take_while(|digit| **digit == '9').count();
        let end = all.len() - nines;
        all.truncate(end);
        let last = all.pop().and_then(|digit| digit.to_digit(10)).unwrap_or(0);
        all.extend(char::from_digit(last + 1, 10));
        all.extend(std::iter::repeat_n('0', nines));
    }
    let (whole, rest) = all.split_at(all.len() - places);
    [whole.iter().collect(), rest.iter().collect::<String>()].join(".")
}

pub(super) fn capital(text: &str) -> String {
    let mut signs = text.chars();
    let first = signs.next().map(|sign| sign.to_ascii_uppercase());
    first.into_iter().chain(signs).collect()
}

/// The text of a table's cell in the words of a viewer.
fn in_words(column: Column, text: &str) -> String {
    match column {
        _ if text.is_empty() => NOTHING.to_owned(),
        Column::Position | Column::Depth | Column::GenotypeQuality | Column::Quality => {
            grouped(text)
        }
        Column::Genotype | Column::Pass => capital(text),
        // Every digit of the binary number, as a browser rounds it.
        Column::AlleleFraction | Column::CallerFraction => number(text).map_or_else(
            || text.to_owned(),
            |share| rounded(&format!("{share:.60}"), 2),
        ),
        _ => text.to_owned(),
    }
}

fn place(row: &Row<'_>) -> String {
    format!("{}:{}", row.chrom, grouped(&row.pos.to_string()))
}

/// What a viewer needs to know of the header to put a row in words.
#[derive(Clone, Debug, Default)]
pub struct Words {
    /// None unless at least two have a role.
    people: People,
    /// The sample whose values stand in the table if nobody has a role there.
    own: Option<usize>,
    roles: Roles,
    /// Empty if the header doesn't say it.
    build: String,
    samples: Vec<String>,
}

impl Words {
    /// `build` is the genome build of the file, if it is known.
    pub fn new(header: &Header, people: People, build: Option<&str>) -> Self {
        // The header can name the tumor or the child alone.
        let main = people.persons().first().map(|person| person.place);
        let own = main.or_else(|| header.first_sample().map(|(place, _)| place));
        let people = if people.persons().len() > 1 {
            people
        } else {
            People::default()
        };
        Self {
            own,
            roles: people.roles(),
            people,
            build: build.unwrap_or_default().to_owned(),
            samples: header.samples().to_vec(),
        }
    }

    /// Everybody whose role is known.
    pub fn people(&self) -> &People {
        &self.people
    }

    /// The sample whose values stand in the table, unless people with a role have columns there.
    pub fn sample(&self) -> Option<&str> {
        let own = self.own.filter(|_| self.people.persons().is_empty())?;
        self.samples.get(own).map(String::as_str)
    }

    /// The columns of the table, in the website's order. People with a role have their own. Those
    /// that need a lookup are there if a service has them.
    pub fn columns(&self, service: Option<&Capabilities>) -> Vec<ViewColumn> {
        let field = |column: Column| ViewColumn {
            name: column.name(),
            label: label(column.name()),
            sample: None,
            holds: if column == Column::Position {
                Holds::Place
            } else {
                Holds::Field(column)
            },
            order: match column {
                Column::Position => vec![Column::Chromosome, Column::Position],
                _ if column.sorts() => vec![column],
                _ => Vec::new(),
            },
        };
        // A sort knows no names in front of its fields, so it reads one person: the child, or else
        // the tumor.
        let [child, tumor] = [Role::Child, Role::Tumor].map(|role| self.people.get(role));
        let sorted = child.xor(tumor).map(|person| person.place);
        let looked_up = |names: &'static [&'static str]| {
            let names = names.iter().copied();
            let names = names.filter(|name| service.is_some_and(|has| is_offered(name, has)));
            names.map(|name| {
                let field = COLUMNS.iter().find(|field| field.name == name);
                let order = field.map(|field| field.id).filter(|id| id.sorts());
                ViewColumn {
                    name,
                    label: label(name),
                    sample: None,
                    holds: Holds::Looked(name),
                    order: order.into_iter().collect(),
                }
            })
        };
        let mut all = vec![field(Column::Position)];
        all.extend(looked_up(FIRST));
        all.extend([Column::Ref, Column::Alt].map(field));
        let people = self.people.persons();
        for (at, person) in people.iter().enumerate() {
            let order = |column| {
                let is_read = sorted == Some(person.place);
                is_read.then_some(column).into_iter().collect()
            };
            let has_share = |role| matches!(role, Role::Tumor | Role::Normal);
            all.push(ViewColumn {
                name: person.role.name(),
                label: capital(person.role.name()),
                sample: Some(person.sample.clone()),
                holds: Holds::Has(at),
                order: if has_share(person.role) {
                    order(Column::AlleleFraction)
                } else {
                    Vec::new()
                },
            });
            all.push(ViewColumn {
                name: "reads",
                label: "Reads".to_owned(),
                sample: None,
                holds: Holds::Reads(at),
                order: order(Column::AltReads),
            });
        }
        if self.sample().is_some() {
            let own = [
                Column::Genotype,
                Column::Depth,
                Column::GenotypeQuality,
                Column::AlleleFraction,
            ];
            all.extend(own.map(field));
        }
        all.extend(looked_up(OTHERS));
        all.extend([Column::Pass, Column::Quality, Column::Id, Column::Filter].map(field));
        all
    }

    /// The cells of one allele of a row, for these columns, with its lookup if there is one.
    pub fn cells(
        &self,
        row: &Row<'_>,
        allele: usize,
        columns: &[ViewColumn],
        looked: Option<Looked<'_>>,
    ) -> Vec<String> {
        let own = Allele::at(row, allele, self.own);
        let person = |at: usize| {
            let person = self.people.persons().get(at)?;
            let allele = Allele::at(row, allele, Some(person.place));
            Some(self.person(&allele, Some(person.role), &person.sample))
        };
        let cell = |column: &ViewColumn| match column.holds {
            Holds::Place => place(row),
            Holds::Field(Column::Alt) => own.alt.to_owned(),
            Holds::Field(field) => in_words(field, &own.text(field)),
            Holds::Has(at) => person(at).map_or_else(String::new, |person| person.has),
            Holds::Reads(at) => person(at).map_or_else(String::new, |person| person.reads),
            Holds::Looked(column) => looked.map_or_else(
                || NOTHING.to_owned(),
                |looked| looked.says(column, &format!("{}>{}", row.ref_allele, own.alt)),
            ),
        };
        columns.iter().map(cell).collect()
    }

    fn present(&self, allele: &Allele<'_, '_>, role: Option<Role>) -> super::present::Presented {
        let number = |column| match allele.value(column) {
            Value::Number(number) => Some(number),
            _ => None,
        };
        Variant {
            chromosome: allele.row.chrom.to_owned(),
            position: u32::try_from(allele.row.pos).unwrap_or(u32::MAX),
            assembly: self.build.clone(),
            people: self.roles.clone(),
            role,
            genotype: Some(allele.text(Column::Genotype)),
            depth: number(Column::Depth).map(|depth| depth as u64),
            allele_fraction: number(Column::AlleleFraction),
            ..Variant::default()
        }
        .present()
    }

    fn person(&self, allele: &Allele<'_, '_>, role: Option<Role>, sample: &str) -> PersonInFile {
        let says = |column| in_words(column, &allele.text(column));
        let has = role.and_then(|role| self.present(allele, Some(role)).reading);
        PersonInFile {
            sample: sample.to_owned(),
            role,
            has: has.unwrap_or_else(|| says(Column::Genotype)),
            reads: reads(allele),
            share: says(Column::AlleleFraction),
            caller_share: says(Column::CallerFraction),
            quality: says(Column::GenotypeQuality),
        }
    }

    /// Everything about one allele of a row. `meaning` is what the header says about a filter.
    pub fn whole(
        &self,
        row: &Row<'_>,
        allele: usize,
        meaning: impl Fn(&str) -> Option<String>,
    ) -> InFile {
        let own = Allele::at(row, allele, None);
        let says = |column| in_words(column, &own.text(column));
        let filters = own.text(Column::Filter);
        let names = filters.split(';').filter(|name| !name.is_empty());
        let person = |(place, sample): (usize, _)| {
            let mut known = self.people.persons().iter();
            let role = known.find(|person| person.place == place);
            let allele = Allele {
                sample: Some(sample),
                ..Allele::at(row, allele, None)
            };
            let name = self.samples.get(place)?;
            Some(self.person(&allele, role.map(|person| person.role), name))
        };
        let mut people: Vec<_> = row.samples().enumerate().filter_map(person).collect();
        people.sort_by_key(|person| person.role.map_or(usize::MAX, |role| role as usize));
        InFile {
            row: row.number,
            place: place(row),
            reference: says(Column::Ref),
            // A dot says that the row has none.
            alternate: own.alt.to_owned(),
            id: says(Column::Id),
            quality: says(Column::Quality),
            passed: says(Column::Pass),
            filters: names.map(|name| (name.to_owned(), meaning(name))).collect(),
            people,
            note: self.present(&own, None).note,
            line: [Some(row.prefix), Some(row.info), row.tail]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\t"),
        }
    }
}

/// How many reads show the allele, of those for the reference and the row's alleles. That can be
/// fewer than the depth. Where nobody counted them, only the depth.
fn reads(allele: &Allele<'_, '_>) -> String {
    let number = |column| match allele.value(column) {
        Value::Number(number) => Some(number),
        _ => None,
    };
    let depth = number(Column::Depth).filter(|depth| *depth > 0.0);
    let count = |number: f64| grouped(&number.to_string());
    match (number(Column::AltReads), number(Column::AlleleFraction)) {
        (Some(alt), Some(share)) => {
            #[expect(
                clippy::float_arithmetic,
                reason = "The share is this count out of a whole number, which rounding gives back"
            )]
            let all = if alt > 0.0 && share > 0.0 {
                Some((alt / share).round())
            } else {
                depth
            };
            all.map(|all| format!("{} of {}", count(alt), count(all)))
        }
        _ => depth.map(|depth| {
            let word = if depth == 1.0 { "read" } else { "reads" };
            format!("{} {word}", count(depth))
        }),
    }
    .unwrap_or_else(|| NOTHING.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Column, grouped, in_words};

    #[test]
    fn numbers_are_written_as_the_website_writes_them() {
        // Worked out with toLocaleString("en-US") and toFixed(2) in a browser.
        for (text, says) in [
            ("0", "0"),
            ("999", "999"),
            ("1000", "1,000"),
            ("1.5999e+06", "1,599,900"),
            ("99.9999", "100"),
            ("50.12345", "50.123"),
            ("-1234.5", "-1,234.5"),
            ("much", "much"),
        ] {
            assert_eq!(grouped(text), says, "{text}");
        }
        for (text, says) in [
            ("0.125", "0.13"),
            ("0.285", "0.28"),
            ("0.5", "0.50"),
            ("0.999", "1.00"),
            ("1", "1.00"),
            ("0", "0.00"),
        ] {
            assert_eq!(in_words(Column::AlleleFraction, text), says, "{text}");
        }
    }
}
