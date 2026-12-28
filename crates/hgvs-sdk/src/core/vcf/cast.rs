//! Whose values a question reads in one file.

use super::super::filter::Filter;
use super::people::{People, Person, Role, Source};
use super::people_fault::PeopleFault;
use super::samples::samples;
use super::share::Share;
use super::{
    Caller, Column, FamilyTally, FamilyWord, Header, SortOrder, TableColumn, TableColumns, Trio,
};

/// The lines of a question that may name a person's values.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reads<'a> {
    /// The filter.
    pub filter: Option<&'a Filter<Column>>,
    /// The sort.
    pub order: Option<&'a SortOrder>,
    /// The columns of the table.
    pub columns: Option<&'a TableColumns>,
}

/// Why it isn't clear whose values to read, in a sentence or two for the person who asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CastFault {
    /// Nobody has a role that the question names.
    Role {
        /// The role.
        role: Role,
        /// Why nobody has it.
        why: PeopleFault,
        /// Both, and what to add.
        message: String,
    },
    /// The name that a person gave is none, or several could be meant.
    People(PeopleFault),
}

impl CastFault {
    /// What to tell the person.
    pub fn message(&self) -> String {
        match self {
            Self::Role { message, .. } => message.clone(),
            Self::People(why) => why.to_string(),
        }
    }
}

/// The samples that a question reads.
#[derive(Clone, Debug, Default)]
pub struct Cast {
    samples: Vec<usize>,
    places: Vec<(Role, usize)>,
    people: Vec<Person>,
    notes: Vec<String>,
    trio: Option<Trio>,
    family: Option<FamilyTally>,
    shares: Vec<String>,
    pub(super) caller: Option<Caller>,
    pub(super) caller_note: Option<&'static str>,
}

impl Cast {
    /// Find them in this file. `chosen` is the sample that a person named for the fields without a
    /// name in front. Without it they are the child's or the tumor's. A role that only the header
    /// gives counts if the question reads a person's value, and changes nothing otherwise.
    /// `assembly` is the build that a person named, for the ends that X and Y share.
    pub fn new(
        header: &Header,
        people: &People,
        reads: Reads<'_>,
        chosen: Option<&str>,
        assembly: Option<&str>,
    ) -> Result<Self, CastFault> {
        let mut named = Vec::new();
        let words = reads.words();
        for role in reads.roles(people, &words) {
            let found = people.need(role).map_err(|why| CastFault::Role {
                message: people.how_to_fill(role, &why),
                role,
                why,
            });
            named.push(found?);
        }
        let plain = reads.plain();
        let own = match chosen {
            Some(_) => None,
            None => {
                let has_choice = header.samples().len() > 1 && !plain.is_empty();
                own(people, has_choice || !named.is_empty(), &plain)?
            }
        };
        let samples = match own {
            Some(person) => vec![person.place],
            None => samples(header, reads.filter, reads.order, reads.columns, chosen)?,
        };
        let mut used = named;
        if let Some(own) = own
            && !used.iter().any(|person| person.role == own.role)
        {
            used.push(own);
        }
        used.sort_by_key(|person| person.role);
        let notes = used
            .iter()
            .map(|person| {
                let is_own = own.is_some_and(|own| own.role == person.role);
                person.note(if is_own { &plain } else { &[] })
            })
            .collect();
        let trio = (!words.is_empty()).then(|| {
            let place = |role| {
                let mut found = used.iter().filter(|person| person.role == role);
                let place = found.next().map(|person| person.place);
                place.filter(|place| samples.first() != Some(place))
            };
            Trio {
                absent: [Role::Father, Role::Mother].map(|role| people.get(role).is_none()),
                child: place(Role::Child),
                father: place(Role::Father),
                mother: place(Role::Mother),
                sex: people.get(Role::Child).and_then(|child| child.sex),
                build: header.build(assembly),
            }
        });
        let family = trio.map(|trio| {
            let parents = used.iter().filter(|person| person.role != Role::Child);
            let affected = parents.filter(|person| person.affected);
            FamilyTally::new(
                trio,
                affected.map(|person| person.role).collect(),
                words.contains(&FamilyWord::WellRead),
                reads.lacks_well_read(),
            )
        });
        let caller = header.caller();
        let mut cast = Self {
            caller: caller.ok(),
            caller_note: reads.caller_note(caller),
            trio,
            family,
            shares: Vec::new(),
            samples,
            places: used
                .iter()
                .map(|person| (person.role, person.place))
                .collect(),
            people: used.into_iter().cloned().collect(),
            notes,
        };
        cast.shares = reads
            .filter
            .map_or_else(Vec::new, |filter| cast.sharers(header, filter));
        Ok(cast)
    }

    /// The sample of each share of the reads that the filter names.
    fn sharers(&self, header: &Header, filter: &Filter<Column>) -> Vec<String> {
        let own = self.samples.first().copied();
        let shares = Share::all(&self.filter(filter.clone())).into_iter();
        let places = shares.map(|share| share.place().or(own));
        let names = places.map(|place| header.samples().get(place?).cloned());
        names.map(Option::unwrap_or_default).collect()
    }

    /// The places of the samples whose values a field without a name in front has.
    pub fn samples(&self) -> &[usize] {
        &self.samples
    }

    /// The places of the others that the question names.
    pub fn others(&self) -> Vec<usize> {
        let places = self.places.iter().map(|(_, place)| *place);
        places
            .filter(|place| self.samples.first() != Some(place))
            .collect()
    }

    /// Everybody whose values the question reads because of a role.
    pub fn people(&self) -> &[Person] {
        &self.people
    }

    /// Whose values they are, and who says so: a sentence for each of the people.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// The child and parents with sex and build, if the question has a word about them.
    pub fn trio(&self) -> Option<Trio> {
        self.trio
    }

    /// What to count about the child and its parents, if the question has a word about them.
    pub fn family(&self) -> Option<&FamilyTally> {
        self.family.as_ref()
    }

    /// The samples whose share of the reads the filter names, each once. A file without samples has
    /// one with no name.
    pub fn shares(&self) -> &[String] {
        &self.shares
    }

    /// The filter with each role's sample in place of the role.
    #[must_use]
    pub fn filter(&self, filter: Filter<Column>) -> Filter<Column> {
        filter.map(&|column| self.column(column))
    }

    /// The same for the columns of a table.
    #[must_use]
    pub fn columns(&self, columns: TableColumns) -> TableColumns {
        columns.map(&|column| self.column(column))
    }

    pub(super) fn column(&self, column: Column) -> Column {
        let (role, reading) = match (column, self.trio) {
            (Column::CallerSomatic, _) => return self.caller.map_or(column, Column::Somatic),
            (Column::Family(word), Some(trio)) => return Column::Trio(word, trio),
            (Column::Of(role, reading), _) => (role, reading),
            _ => return column,
        };
        match self.places.iter().find(|(known, _)| *known == role) {
            Some((_, place)) if self.samples.first() == Some(place) => reading.column(),
            Some((_, place)) => Column::At(role, *place, reading),
            // The checks before this leave none.
            None => column,
        }
    }
}

/// Whose value a field without a name in front has, if a role says so.
pub(super) fn own<'a>(
    people: &'a People,
    by_header: bool,
    plain: &[&'static str],
) -> Result<Option<&'a Person>, CastFault> {
    let of = |is_told: bool| {
        let found = [Role::Child, Role::Tumor].map(|role| people.get(role));
        found.map(|person| person.filter(|person| (person.source == Source::Header) == is_told))
    };
    let found = match of(false) {
        [None, None] if by_header => of(true),
        found => found,
    };
    match found {
        [Some(_), Some(_)] if plain.is_empty() => Ok(None),
        [Some(_), Some(_)] => {
            let field = plain.first().copied().unwrap_or_default().to_owned();
            Err(CastFault::People(PeopleFault::ChildOrTumor { field }))
        }
        [child, tumor] => Ok(child.or(tumor)),
    }
}

impl Reads<'_> {
    /// The roles that stand in front of a field, in order.
    fn roles(self, people: &People, words: &[FamilyWord]) -> Vec<Role> {
        let filter = self.filter.into_iter().flat_map(Filter::fields);
        let columns = self.columns.into_iter().flat_map(TableColumns::iter);
        let columns = columns.filter_map(|(_, column)| match column {
            TableColumn::Of(_, id) => Some(id),
            _ => None,
        });
        let mut roles: Vec<_> = filter
            .chain(columns)
            .filter_map(|column| match column {
                Column::Of(role, _) => Some(role),
                _ => None,
            })
            .collect();
        if !words.is_empty() {
            roles.push(Role::Child);
            let required = words.iter().any(|word| *word != FamilyWord::TwoHits);
            roles.extend(
                [Role::Father, Role::Mother]
                    .into_iter()
                    .filter(|parent| required || people.get(*parent).is_some()),
            );
        }
        roles.sort_unstable();
        roles.dedup();
        roles
    }

    fn caller_note(self, caller: Result<Caller, &'static str>) -> Option<&'static str> {
        self.fields()
            .any(|c| c == Column::CallerSomatic)
            .then(|| caller.map_or_else(|why| why, Caller::note))
    }

    fn fields(self) -> impl Iterator<Item = Column> {
        let filter = self.filter.into_iter().flat_map(Filter::fields);
        let columns = self.columns.into_iter().flat_map(TableColumns::iter);
        let columns = columns.filter_map(|(_, column)| match column {
            TableColumn::Field(field) => Some(field.id),
            _ => None,
        });
        filter.chain(columns)
    }

    /// The words about a child and its parents, in the filter or in the table.
    fn words(self) -> Vec<FamilyWord> {
        let words = self.fields().filter_map(|column| match column {
            Column::Family(word) => Some(word),
            _ => None,
        });
        words.collect()
    }

    /// Some if the filter has another of the words and not `well_read`: whether it is a choice of
    /// conditions.
    fn lacks_well_read(self) -> Option<bool> {
        let filter = self.filter?;
        let well_read = Column::Family(FamilyWord::WellRead);
        let has_word = filter.names(&|column| matches!(column, Column::Family(_)));
        (has_word && !filter.names(&|column| column == well_read)).then(|| filter.is_choice())
    }

    /// The fields without a name in front that belong to a sample, in order.
    fn plain(self) -> Vec<&'static str> {
        let filter = self.filter.into_iter().flat_map(Filter::read_fields);
        let order = self.order.into_iter().flat_map(SortOrder::fields);
        let columns = self.columns.into_iter().flat_map(TableColumns::iter);
        let columns = columns.filter_map(|(_, column)| match column {
            TableColumn::Field(field) => Some(field.id),
            _ => None,
        });
        let mut names = Vec::new();
        for column in filter.chain(order).chain(columns) {
            if column.is_sample() && !names.contains(&column.name()) {
                names.push(column.name());
            }
        }
        names
    }
}
