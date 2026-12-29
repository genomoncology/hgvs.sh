//! What a person asks, from the texts that a page passes on.

use super::super::super::filter::{Filter, FilterError, Simple, Step};
use super::super::super::{Transcripts, cells::without_update};
use super::super::{
    COLUMNS, Cast, CastFault, Child, Column, Header, NOTHING_MATCHED, Ped, People, PeopleFault,
    Person, Question, Reads, Role, Roles, Selection, SortOrder, TableColumns, Unclear,
};
use super::kept::Keep;
use super::run::Plan;
use serde::{Deserialize, Serialize};

/// The genome builds that the service knows, the usual one first.
const BUILDS: [&str; 2] = ["GRCh38", "GRCh37"];
/// What a table shows when nobody chooses its columns.
const FIELDS: [&str; 2] = ["names", "clinvar"];

/// Each part means what the option of `hgvs vcf` with its name means.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Ask {
    capabilities: Option<Capabilities>,
    #[serde(skip)]
    pub(crate) combinations: bool,
    pub(crate) filter: Option<String>,
    left_out_by_share: bool,
    pub(crate) sort: Option<String>,
    pub(crate) sample: Option<String>,
    first_sample: bool,
    /// The text of a PED file.
    pub(crate) ped: Option<String>,
    pub(crate) roles: Roles,
    pub(crate) keep_unknown: bool,
    transcripts: Option<Scope>,
    pub(crate) columns: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(super) enum Scope {
    Word(String),
    List(Vec<String>),
}

/// Why something can't be done, in the words of the command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fault {
    pub code: String,
    pub message: String,
    #[serde(flatten)]
    place: Option<FilterError>,
    #[serde(flatten)]
    people: Option<Box<AboutPeople>>,
}

/// What a message about people says, as data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct AboutPeople {
    /// The file's samples, if one has to be chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    samples: Option<Vec<String>>,
    /// The role that nobody has.
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<Role>,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<PeopleFault>,
}

impl Fault {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
            place: None,
            people: None,
        }
    }

    fn about(code: &str, message: &str, people: AboutPeople) -> Self {
        Self {
            people: Some(Box::new(people)),
            ..Self::new(code, message)
        }
    }

    fn about_people(code: &str, why: PeopleFault) -> Self {
        let people = AboutPeople {
            why: Some(why.clone()),
            ..AboutPeople::default()
        };
        Self::about(code, &why.to_string(), people)
    }

    fn at(code: &str, mut error: FilterError) -> Self {
        error.message = without_update(&error.message).to_owned();
        Self {
            place: Some(error.clone()),
            ..Self::new(code, &error.message)
        }
    }
}

pub(super) fn read_filter(line: &str) -> Result<Filter<Column>, Fault> {
    super::super::read_filter(line).map_err(|error| Fault::at("invalid_filter", error))
}

/// The conditions of a filter. A blank one has none.
pub fn conditions(line: &str) -> Result<Vec<Step>, Fault> {
    if line.trim().is_empty() {
        return Ok(Vec::new());
    }
    read_filter(line).map(|filter| filter.steps().to_vec())
}

/// One condition as a line.
pub fn write(condition: &Simple) -> Result<String, Fault> {
    let line = condition.line(COLUMNS);
    line.map_err(|error| Fault::at("invalid_filter", error))
}

pub(super) fn read_sort(line: &str) -> Result<SortOrder, Fault> {
    SortOrder::parse(line).map_err(|error| Fault::at("invalid_sort", error))
}

/// What the service offers for the build being read. Without this answer nothing is presumed absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capabilities {
    pub assembly: String,
    pub gnomad: bool,
    pub hemizygotes: bool,
    /// Whether it has ClinVar's list of names. A page that doesn't know leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub combinations: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub over_header: bool,
}

fn check_build(build: &str) -> Result<(), Fault> {
    if BUILDS.contains(&build) {
        Ok(())
    } else {
        Err(Fault::new(
            "usage",
            &format!("The build is one of {}.", BUILDS.join(" and ")),
        ))
    }
}

native_only! {
    impl Capabilities {
        /// Only the build is known.
        pub(crate) fn of(assembly: String) -> Self {
            Self { assembly, gnomad: true, hemizygotes: true, combinations: false, over_header: false }
        }
    }
}

impl Capabilities {
    pub(super) fn check(
        &self,
        filter: Option<&Filter<Column>>,
        sort: Option<&SortOrder>,
    ) -> Result<(), Fault> {
        check_build(&self.assembly)?;
        for field in COLUMNS {
            let column = field.id;
            if !column.is_frequency()
                || self.gnomad && (column != Column::GnomadHemi || self.hemizygotes)
            {
                continue;
            }
            let same = |c| c == column;
            let code = if filter.is_some_and(|f| f.names(&same)) {
                "invalid_filter"
            } else if sort.is_some_and(|o| o.names(&same)) {
                "invalid_sort"
            } else {
                continue;
            };
            let name = if column == Column::Rare {
                "population frequencies"
            } else {
                field.name
            };
            return Err(Fault::new(
                code,
                &format!("This service has no {name} for {} files.", self.assembly),
            ));
        }
        Ok(())
    }
}

/// Somebody whose role is known.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Known {
    #[serde(flatten)]
    pub(super) person: Person,
    /// The PED file marks the person as affected.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    affected: bool,
    /// Whether the question reads this person's values.
    in_use: bool,
}

/// Whose values a question reads, and everybody whose role is known.
#[derive(Debug, Default)]
pub(super) struct Crew {
    pub(super) cast: Cast,
    pairs: bool,
    pub(super) people: Vec<Known>,
    /// Whoever could be the child.
    pub(super) children: Vec<Child>,
    pub(super) unclear: Vec<Unclear>,
    /// What a person's roles overrule.
    pub(super) overruled: Vec<PeopleFault>,
}

/// What a page always hears about the people in the file.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Who<'a> {
    people: &'a [Known],
    children: &'a [Child],
    unclear: &'a [Unclear],
    overruled: &'a [PeopleFault],
}

impl Crew {
    /// The samples whose values to keep: also those of everybody whose role is known, because the
    /// next question may be about them.
    pub(super) fn keep(&self) -> Keep {
        let place = |role| {
            let mut found = self.people.iter().filter(|known| known.person.role == role);
            found.next().map(|known| known.person.place)
        };
        let first = [Role::Child, Role::Tumor].into_iter().find_map(place);
        let own = self.cast.samples().first().copied().or(first);
        let known = self.people.iter().map(|known| known.person.place);
        let mut others: Vec<_> = known.chain(self.cast.others()).collect();
        others.sort_unstable();
        others.dedup();
        others.retain(|place| Some(*place) != own);
        let phase = self
            .cast
            .trio()
            .filter(|_| self.pairs)
            .and_then(|trio| trio.child_place(own));
        Keep {
            own,
            others,
            phase,
            caller: self.cast.caller,
        }
    }

    pub(super) fn who(&self) -> Who<'_> {
        Who {
            people: &self.people,
            children: &self.children,
            unclear: &self.unclear,
            overruled: &self.overruled,
        }
    }
}

/// The build that a person named.
#[derive(Clone, Debug, Default)]
pub struct Named {
    pub assembly: Option<String>,
    /// It counts whatever the header says.
    pub over_header: bool,
}

/// What is asked, before the file's header says how to answer it.
#[derive(Clone, Debug)]
pub(super) struct Plans {
    ask: Ask,
    pub(super) named: Named,
    pub(super) filter: Option<Filter<Column>>,
    order: Option<SortOrder>,
    columns: Option<TableColumns>,
    pub(super) sample: Option<String>,
    ped: Option<Ped>,
    keep_unknown: bool,
    transcripts: Transcripts,
}

pub(super) fn cast_fault(header: &Header, chosen: Option<&str>, fault: CastFault) -> Fault {
    let message = fault.message();
    let (code, role, why) = match fault {
        CastFault::Role { role, why, .. } => ("role_needed", Some(role), Some(why)),
        // A name that the file doesn't have.
        CastFault::People(why) if chosen.is_some() => return Fault::about_people("usage", why),
        CastFault::People(why) => ("sample_needed", None, Some(why)),
    };
    let samples = Some(header.samples().to_vec());
    Fault::about(code, &message, AboutPeople { samples, role, why })
}

impl Plans {
    pub(super) fn new(named: Named, mut ask: Ask) -> Result<Self, Fault> {
        // A page has an empty box where the command has no option.
        let roles = &mut ask.roles;
        for line in [
            &mut ask.filter,
            &mut ask.sort,
            &mut ask.ped,
            &mut roles.child,
            &mut roles.father,
            &mut roles.mother,
            &mut roles.tumor,
            &mut roles.normal,
        ] {
            line.take_if(|line| line.trim().is_empty());
        }
        let whole = ask.clone();
        let usage = |message: &str| Fault::new("usage", message);
        if named.over_header && named.assembly.is_none() {
            return Err(usage("overHeader needs an assembly."));
        }
        if let Some(build) = &named.assembly {
            check_build(build)?;
        }
        let filter = ask.filter.as_deref().map(read_filter).transpose()?;
        let order = ask.sort.as_deref().map(read_sort).transpose()?;
        let columns = ask.columns.map(|names| names.join(","));
        let columns = columns.as_deref().map(TableColumns::parse).transpose();
        let columns = columns.map_err(|error| Fault::at("invalid_columns", error))?;
        if ask.left_out_by_share {
            let line = filter
                .as_ref()
                .ok_or_else(|| usage("leftOutByShare needs a filter."))?;
            super::super::check_share_filter(line).map_err(usage)?;
        }
        if filter.is_none() && columns.as_ref().is_some_and(TableColumns::needs_filter) {
            return Err(usage(NOTHING_MATCHED));
        }
        let ped = ask.ped.as_deref().map(Ped::parse).transpose();
        let transcripts = match ask.transcripts {
            None => Ok(Transcripts::Canonical),
            Some(Scope::Word(word)) => word.parse(),
            Some(Scope::List(list)) => {
                let list = Transcripts::list(list);
                list.check().map(|()| list)
            }
        };
        Ok(Self {
            ask: whole,
            named,
            filter,
            order,
            columns,
            sample: ask.sample,
            ped: ped.map_err(|why| Fault::about_people("invalid_ped", why))?,
            keep_unknown: ask.keep_unknown,
            transcripts: transcripts.map_err(usage)?,
        })
    }

    /// The same question with other columns, or with none chosen.
    pub(super) fn with_columns(&self, columns: Option<Vec<String>>) -> Result<Self, Fault> {
        let ask = Ask {
            columns,
            ..self.ask.clone()
        };
        Self::new(self.named.clone(), ask)
    }

    /// Another filter for the same people, to count what it finds. `within` holds as well.
    pub(super) fn counting(&self, filter: &str, within: &str) -> Result<Self, Fault> {
        // Each stands on its own, and a mistake has its place in the text that a person wrote.
        conditions(filter)?;
        let lines = [within, filter].map(str::trim);
        let filter = match lines.map(str::is_empty) {
            [false, false] => format!("({}) and ({})", lines[0], lines[1]),
            _ => lines.concat(),
        };
        let ask = Ask {
            filter: Some(filter),
            left_out_by_share: false,
            sort: None,
            keep_unknown: false,
            // Nothing is shown, so nothing is looked up but what the filter reads.
            columns: Some(vec![Column::Position.name().to_owned()]),
            ..self.ask.clone()
        };
        let mut plans = Self::new(self.named.clone(), ask)?;
        plans.filter.get_or_insert_with(Filter::everything);
        Ok(plans)
    }

    /// Whether these are about the same results, and differ at most in what they show.
    pub(super) fn has_same_rows(&self, other: &Self) -> bool {
        let rows = |ask: &Ask| Ask {
            columns: None,
            ..ask.clone()
        };
        rows(&self.ask) == rows(&other.ask)
    }

    /// Let a person's word count more than the header's, if it should.
    pub(super) fn overrule(&self, header: &mut Header) {
        if let Some(build) = self
            .named
            .assembly
            .as_ref()
            .filter(|_| self.named.over_header)
        {
            header.read_as(build);
        }
    }

    /// Who is who in the file with this header.
    pub(super) fn people(&self, header: &Header) -> Result<People, Fault> {
        People::find(header, self.ped.as_ref(), &self.ask.roles).map_err(|w| {
            let code = if w.is_conflict() {
                "role_conflict"
            } else {
                "usage"
            };
            Fault::about_people(code, w)
        })
    }

    /// Resolve a new question once. Counts and saves inherit the same explicit sample.
    pub(super) fn resolve(&mut self, header: &Header) -> Result<(Plan, Crew), Fault> {
        let first = std::mem::take(&mut self.ask.first_sample);
        let mut crew = self.crew(header);
        if first
            && let Err(fault) = &crew
            && let Some(PeopleFault::SeveralSamples { .. }) =
                fault.people.as_ref().and_then(|p| p.why.as_ref())
            && let Some((_, name)) = header.first_sample()
        {
            self.sample = Some(name.clone());
            self.ask.sample.clone_from(&self.sample);
            crew = self.crew(header);
        }
        let crew = crew?;
        Ok((self.plan(header, &crew.cast)?, crew))
    }

    /// Whose values to read in the file with this header.
    pub(super) fn crew(&self, header: &Header) -> Result<Crew, Fault> {
        if let Some(service) = &self.ask.capabilities {
            let actual = self.build(header)?;
            if service.assembly != actual {
                return Err(Fault::new(
                    "assembly_conflict",
                    &format!(
                        "The service information is for {}, but the reader uses {actual}.",
                        service.assembly
                    ),
                ));
            }
            service.check(self.filter.as_ref(), self.order.as_ref())?;
        }
        let people = self.people(header)?;
        let reads = Reads {
            filter: self.filter.as_ref(),
            order: self.order.as_ref(),
            columns: self.columns.as_ref(),
        };
        let chosen = self.sample.as_deref();
        let cast = Cast::new(
            header,
            &people,
            reads,
            chosen,
            self.named.assembly.as_deref(),
        )
        .map_err(|fault| cast_fault(header, chosen, fault))?;
        let known = people.persons().iter().map(|person| Known {
            affected: person.affected,
            in_use: cast.people().contains(person),
            person: person.clone(),
        });
        Ok(Crew {
            pairs: self
                .filter
                .as_ref()
                .is_some_and(|filter| filter.names(&Column::two_hits)),
            people: known.collect(),
            children: people.children().to_vec(),
            unclear: people.unclear().to_vec(),
            overruled: people.overruled().to_vec(),
            cast,
        })
    }

    /// The columns of the table, with everybody's own values.
    pub(super) fn columns(&self, cast: &Cast) -> Option<TableColumns> {
        let columns = self.columns.clone();
        columns.map(|columns| cast.columns(columns))
    }

    /// The parts of a reply that the output shows. Empty if it shows none.
    pub(super) fn fields(&self) -> Vec<String> {
        let chosen = self.columns.as_ref().map(TableColumns::reply_fields);
        let fields = chosen.unwrap_or_else(|| FIELDS.to_vec());
        fields.into_iter().map(str::to_owned).collect()
    }

    pub(super) fn plan(&self, header: &Header, cast: &Cast) -> Result<Plan, Fault> {
        let order = self.order.clone();
        let selection = self.filter.clone().map(|filter| {
            let samples = cast.samples().to_vec();
            let mut rows = Selection::new(cast.filter(filter), samples, self.keep_unknown);
            rows.filter = rows.filter.with_names(self.has_names());
            if self.ask.left_out_by_share {
                rows = rows.left_out_by_share();
            }
            if rows.filter.sample().is_none() {
                rows.note_samples(header);
            }
            rows
        });
        let filter = selection.as_ref().map(|rows| &rows.filter);
        let question = Question::new(
            self.fields(),
            self.transcripts.clone(),
            filter,
            order.as_ref(),
            (true, self.columns.is_some()),
        );
        let assembly = match self.build(header) {
            Err(fault) if !question.asked.is_empty() => return Err(fault),
            build => build.ok(),
        };
        Ok(Plan {
            family: cast.family().cloned(),
            shares: cast.shares().to_vec(),
            reads_gnomad: self.reads_gnomad(),
            selection,
            order,
            question,
            assembly,
        })
    }

    /// Whether the service has ClinVar's list of names, as far as the page said.
    pub(super) fn has_names(&self) -> bool {
        let service = self.ask.capabilities.as_ref();
        self.ask.combinations || service.is_some_and(|service| service.combinations)
    }

    /// Whether the filter or the sort names how common a variant is.
    fn reads_gnomad(&self) -> bool {
        let (filter, order) = (self.filter.as_ref(), self.order.as_ref());
        filter.is_some_and(|line| line.names(&Column::is_frequency))
            || order.is_some_and(|line| line.names(&Column::is_frequency))
    }

    /// The same question without the conditions on a column, to count what the column holds for
    /// the alleles that meet the others.
    pub(super) fn beside(
        &self,
        header: &Header,
        cast: &Cast,
        column: Column,
        name: &str,
    ) -> Result<(Plan, Column), Fault> {
        // A menu can be the first question about a sample or the family. Resolve it
        // like a count, but leave the condition itself out of the selection below.
        let crew;
        let cast = if column.is_sample() || matches!(column, Column::Family(_) | Column::Of(..)) {
            let reads = format!("{name} = missing");
            let within = self.ask.filter.as_deref().unwrap_or_default();
            crew = self.counting(&reads, within)?.crew(header)?;
            &crew.cast
        } else {
            cast
        };
        let filter = self.filter.as_ref();
        let others = filter.map_or_else(Filter::everything, |filter| {
            if self.ask.left_out_by_share {
                filter.clone()
            } else {
                filter.without(&|named| named == column)
            }
        });
        let samples = cast.samples().to_vec();
        let mut rows = Selection::new(cast.filter(others), samples, self.keep_unknown);
        if self.ask.left_out_by_share {
            rows = rows.left_out_by_share();
        }
        let column = cast.column(column);
        rows.filter = rows.filter.with_names(self.has_names()).beside(column);
        let question = Question::new(
            self.fields(),
            self.transcripts.clone(),
            Some(&rows.filter),
            None,
            (true, self.columns.is_some()),
        );
        let plan = Plan {
            family: None,
            shares: Vec::new(),
            selection: Some(rows),
            order: None,
            question,
            reads_gnomad: self.reads_gnomad() || column.is_frequency(),
            assembly: match self.build(header) {
                Err(fault) if column.reply_field().is_some() => return Err(fault),
                build => build.ok(),
            },
        };
        Ok((plan, column))
    }

    fn build(&self, header: &Header) -> Result<String, Fault> {
        Ask::file_build(header, self.named.assembly.as_deref())
    }
}

impl Ask {
    /// Resolve a build from the VCF and the caller's explicit choice.
    pub(crate) fn file_build(header: &Header, named: Option<&str>) -> Result<String, Fault> {
        let conflict = |message: String| Fault::new("assembly_conflict", &message);
        let fits = |build: &str, named| header.check_assembly(build, named);
        if let Some(build) = named {
            check_build(build)?;
            return fits(build, true)
                .map(|()| build.to_owned())
                .map_err(conflict);
        }
        if let Some(build) = BUILDS.iter().find(|build| fits(build, false).is_ok()) {
            return Ok((*build).to_owned());
        }
        if let Some(shown) = header.other_build() {
            let [usual, other] = BUILDS;
            let message =
                format!("This file is on neither {other} nor {usual}. Its header shows {shown}.");
            return Err(Fault::new("assembly_conflict", &message));
        }
        let [usual, other] = BUILDS.map(|build| fits(build, true));
        usual.or(other).map_err(conflict)?;
        let message = format!(
            "The header doesn't name the genome build. Say whether it is {}.",
            BUILDS.join(" or ")
        );
        Err(Fault::new("assembly_needed", &message))
    }
}

native_only! {
    impl Ask {
        /// Refuse what the service doesn't have.
        pub(crate) fn has(&mut self, service: Capabilities) {
            self.capabilities = Some(service);
        }

        pub(crate) fn choose_transcripts(&mut self, transcripts: Transcripts) {
            self.transcripts = Some(match transcripts {
                Transcripts::List(names) => Scope::List(names),
                other => Scope::Word(other.to_string()),
            });
        }
        /// A view requiring only file fields, before any requests are allowed.
        pub(crate) fn local(transcripts: &Transcripts) -> Self {
            let mut ask = Self {
                columns: Some(
                    ["chromosome", "position", "ref", "alt"]
                        .map(String::from)
                        .to_vec(),
                ),
                ..Self::default()
            };
            ask.choose_transcripts(transcripts.clone());
            ask
        }
    }
}
