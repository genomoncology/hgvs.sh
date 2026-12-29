//! What a filter line can go on with in one file, for somebody who types it or chooses from a list.

use super::super::filter::{
    Field, Filter, FilterError, Kind, MISSING, Next, Owner, Wants, next, written,
};
use super::columns::COLUMNS;
use super::in_file::grouped;
use super::present::{COMMON, label};
use super::session::Choices;
use super::sort::fault;
use super::{Column, FamilyWord, People, Role, read_filter};

/// What can stand at the end of a line, and what there is to say about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// The byte of the line where the word starts that an offer replaces.
    pub from: usize,
    /// What helps to choose, such as the lowest and the highest number in the file. Often empty.
    pub about: String,
    /// The best first.
    pub list: Vec<Offer>,
    /// Whether the values of the file are still being counted.
    pub is_counting: bool,
}

/// One way to go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// What to write.
    pub text: String,
    /// What it means. Empty if the text says it.
    pub says: String,
    /// How many variants have the value.
    pub count: Option<usize>,
    /// Whether only a lookup knows it.
    pub looks_up: bool,
}

impl Offer {
    fn new(text: impl Into<String>, says: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            says: says.into(),
            count: None,
            looks_up: false,
        }
    }
}

impl Offers {
    /// The line with this offer at its end, ready for the next word.
    pub fn take(&self, line: &str, offer: &Offer) -> String {
        let kept = line.get(..self.from).unwrap_or(line);
        let text = &offer.text;
        let kept = match text.as_str() {
            "," | ")" => kept.trim_end(),
            _ => kept,
        };
        let is_open =
            kept.is_empty() || kept.ends_with([' ', '(']) || [",", ")"].contains(&&**text);
        let before = if is_open { "" } else { " " };
        let after = if text.ends_with('(') { "" } else { " " };
        format!("{kept}{before}{text}{after}")
    }
}

/// A line that somebody still types.
#[derive(Debug)]
pub struct Typing<'a> {
    word: &'a str,
    next: Next<Column>,
    /// Whether variants are looked up here.
    looks_up: bool,
}

type Whose = Option<&'static Owner<Column>>;

impl<'a> Typing<'a> {
    /// None if the line has a mistake before its last word.
    pub fn of(line: &'a str) -> Option<Self> {
        let next = next(line, COLUMNS)?;
        let word = line.get(next.from..)?.trim_start_matches(['"', '\'']);
        Some(Self {
            word,
            next,
            looks_up: false,
        })
    }

    /// For somebody who has variants looked up, so that those fields can be used too.
    #[doc(hidden)]
    pub fn with_look_ups(mut self) -> Self {
        self.looks_up = true;
        self
    }

    /// Whether the field needs a lookup and there is none.
    fn is_closed(&self) -> bool {
        !self.looks_up && self.looked_up().is_some()
    }

    /// The word at the end, as far as it is typed.
    pub fn word(&self) -> &'a str {
        self.word
    }

    /// The field that is being compared, and whose value is meant.
    fn compared(&self) -> Option<(&'static Field<Column>, Whose)> {
        match self.next.wants {
            Wants::Test(field, owner) | Wants::Value(field, owner) => Some((field, owner)),
            _ => None,
        }
    }

    /// The name of the field that is being compared or was typed last, if only a lookup knows it.
    pub fn looked_up(&self) -> Option<&'static str> {
        let is_whole = |field: &&Field<Column>| field.name.eq_ignore_ascii_case(self.word);
        let field = match self.next.wants {
            Wants::Field => COLUMNS.iter().find(is_whole)?,
            _ => self.compared()?.0,
        };
        field.id.reply_field().map(|_| field.name)
    }

    /// The field whose values in the file help to go on.
    pub fn counted(&self) -> Option<String> {
        let (field, owner) = self.compared()?;
        let is_there = self.looks_up || field.id.reply_field().is_none();
        let helps = is_there && field.kind != Kind::Flag;
        helps.then(|| match owner {
            Some(owner) => format!("{}.{}", owner.name, field.name),
            None => field.name.to_owned(),
        })
    }

    /// `choices` are the values of [`counted`](Self::counted), unless they are yet to come.
    pub fn offers(&self, people: &People, has_samples: bool, choices: Option<&Choices>) -> Offers {
        let word = self.word.to_lowercase();
        let starts = |offer: &Offer| offer.text.to_lowercase().starts_with(&word);
        let mut list = match self.next.wants {
            Wants::Field => fields(&word, people, has_samples, self.looks_up),
            Wants::Test(field, _) if !self.is_closed() => tests(field, choices),
            // A sign such as < takes nothing but a number.
            Wants::Value(field, _) if !self.is_closed() && field.kind != Kind::Number => {
                values(field, choices, "")
            }
            Wants::Test(..) | Wants::Value(..) => Vec::new(),
            Wants::List => vec![Offer::new("(", "Starts the list")],
            Wants::More => vec![
                Offer::new(",", "Another value"),
                Offer::new(")", "Ends the list"),
            ],
            Wants::Join { closes } => {
                let mut list = vec![
                    Offer::new("and", "Another condition that must hold too"),
                    Offer::new("or", "Another condition that may hold instead"),
                ];
                list.extend(closes.then(|| Offer::new(")", "Ends the group")));
                list
            }
        };
        match self.next.wants {
            Wants::Field => {}
            Wants::Value(..) => list.retain(|one| one.text.to_lowercase().contains(&word)),
            _ => list.retain(starts),
        }
        let about = self.compared().zip(choices);
        Offers {
            from: self.next.from,
            about: about.map_or_else(String::new, |((field, _), all)| about_values(field, all)),
            list,
            is_counting: false,
        }
    }
}

/// The fields with this word in their names, those first that start with it, and before any letter
/// those that matter most. What only a lookup knows comes last if there is none.
fn fields(word: &str, people: &People, has_samples: bool, has_look_ups: bool) -> Vec<Offer> {
    let has = |role| people.get(role).is_some();
    let is_family = [Role::Child, Role::Father, Role::Mother]
        .into_iter()
        .all(has);
    // With a child and a tumor nobody knows whose value a field without a name in front means.
    let has_own = has_samples && !(has(Role::Child) && has(Role::Tumor));
    let mut found = Vec::new();
    let mut add = |name: String, field: &Field<Column>| {
        let others = field.also.iter().any(|other| other.contains(word));
        let is_meant = others || label(field.name).to_lowercase().contains(word);
        let rank = match name.find(word) {
            Some(0) if name.len() == word.len() => 0,
            Some(0) => 1,
            Some(_) => 2,
            None if is_meant => 3,
            None => return,
        };
        let meaning = field.meaning.trim_start_matches("Looked up. ");
        let says = meaning.split_inclusive(". ").next().unwrap_or(meaning);
        let looks_up = field.id.reply_field().is_some();
        let mut common = ["rare"].iter().chain(COMMON);
        let place = common.position(|one| word.is_empty() && *one == name);
        found.push((
            (looks_up && !has_look_ups, rank, place.unwrap_or(usize::MAX)),
            Offer {
                looks_up,
                ..Offer::new(name, says.trim_end())
            },
        ));
    };
    for field in COLUMNS {
        let is_here = match field.id {
            Column::Family(FamilyWord::TwoHits) => true,
            Column::Family(_) => is_family,
            id => !id.is_sample() || has_own,
        };
        if is_here {
            add(field.name.to_owned(), field);
        }
    }
    let named = people
        .persons()
        .iter()
        .filter(|_| people.persons().len() > 1);
    for person in named {
        for field in COLUMNS.iter().filter(|field| !field.owners.is_empty()) {
            add(format!("{}.{}", person.role.name(), field.name), field);
        }
    }
    let words = [
        ("not", "Turns the next condition round"),
        ("(", "Starts a group of conditions"),
    ];
    let words = words.into_iter().filter(|(text, _)| text.starts_with(word));
    found.extend(words.map(|(text, says)| ((false, 4, 0), Offer::new(text, says))));
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, offer)| offer).collect()
}

/// How a field can be compared: for a number the signs, and for a text at once with each value.
fn tests(field: &Field<Column>, choices: Option<&Choices>) -> Vec<Offer> {
    let signs: &[_] = match field.kind {
        // The reading of the flag alone is over.
        Kind::Flag => &[],
        Kind::Number => &[
            (">=", "This or more"),
            ("<=", "This or less"),
            ("=", "Exactly this"),
            ("in", "Between two numbers, as in 10..20"),
        ],
        Kind::Text | Kind::Choice(_) | Kind::Terms(_) => {
            &[("in (", "One of several"), ("!=", "Anything but this")]
        }
    };
    let signs = signs.iter().map(|(text, says)| Offer::new(*text, *says));
    match field.kind {
        Kind::Number => signs.chain(values(field, choices, "= ")).collect(),
        _ => values(field, choices, "= ")
            .into_iter()
            .chain(signs)
            .collect(),
    }
}

/// The values that are in the file, and that there is none.
fn values(field: &Field<Column>, choices: Option<&Choices>, sign: &str) -> Vec<Offer> {
    let Some(choices) = choices.filter(|_| field.kind != Kind::Flag) else {
        return Vec::new();
    };
    let value = |text: &str, says, count| Offer {
        count,
        ..Offer::new(format!("{sign}{text}"), says)
    };
    let all = choices.values.iter();
    let all = all.map(|choice| value(&written(&choice.value), "", choice.count));
    let missing = choices.missing.filter(|count| *count > 0);
    all.chain(missing.map(|count| value(MISSING, "No value", Some(count))))
        .collect()
}

fn about_values(field: &Field<Column>, choices: &Choices) -> String {
    let label = label(field.name);
    if let Some(range) = &choices.range {
        let [from, to] = [range.from, range.to].map(|end| grouped(&end.to_string()));
        return format!("{label} goes from {from} to {to} here.");
    }
    if choices.values.iter().all(|choice| choice.count.is_none()) {
        return String::new();
    }
    let more = match choices.more {
        0 => String::new(),
        more => format!(" Type letters to find {more} more values."),
    };
    let scope = if choices.scope == "file" {
        "for the whole file"
    } else {
        "for the variants that meet the other conditions"
    };
    format!("Counts are {scope}.{more}")
}

/// Read a filter for a viewer that looks nothing up. None if the line is blank.
pub fn read_without_lookups(line: &str) -> Result<Option<Filter<Column>>, FilterError> {
    if line.trim().is_empty() {
        return Ok(None);
    }
    let filter = read_filter(line).map_err(|error| {
        // What is still missing doesn't matter if the field can't be used.
        let typing = Typing::of(line);
        let field = typing.as_ref().and_then(Typing::looked_up);
        let start = field.and_then(|name| Some((line.to_lowercase().rfind(name)?, name)));
        start.map_or(error, |(start, name)| not_yet(line, start, name))
    })?;
    let looks_up = |column: Column| column.reply_field().is_some();
    if let Some(place) = filter.place(&looks_up) {
        let name = line.get(place.clone()).unwrap_or_default();
        return Err(not_yet(line, place.start, name));
    }
    Ok(Some(filter))
}

fn not_yet(line: &str, start: usize, name: &str) -> FilterError {
    let message = format!("{name} has to be looked up, and look-ups are off.");
    fault(line, (start, name), message)
}

#[cfg(test)]
mod tests {
    use super::{People, Typing, read_without_lookups};

    fn offered(line: &str) -> Vec<String> {
        let typing = Typing::of(line).unwrap_or_else(|| panic!("{line}"));
        let offers = typing.offers(&People::default(), true, None);
        offers.list.into_iter().map(|offer| offer.text).collect()
    }

    /// At each place of a line, what it goes on with there is offered.
    #[test]
    fn offers_what_can_come_next() {
        let line = "not ( pass or depth >= 20 and gq in 7..9 ) and genotype in ( het , hom )";
        let words: Vec<_> = line.split(' ').collect();
        let mut before = String::new();
        for word in words {
            let offered = offered(&before);
            let is_value = ["20", "7..9", "het", "hom"].contains(&word);
            let is_there = offered
                .iter()
                .any(|text| text.split(' ').next() == Some(word));
            assert!(is_value || is_there, "{before}| {word}: {offered:?}");
            before = before + word + " ";
        }
        assert_eq!(offered(&before), ["and", "or"]);
    }

    /// Before any letter those come first that matter most, and without look-ups those that work.
    #[test]
    fn offers_first_what_matters_most() {
        assert_eq!(
            offered("")[..5],
            ["genotype", "depth", "quality", "pass", "filter"]
        );
        let typing = Typing::of("pass and ").unwrap().with_look_ups();
        let list = typing.offers(&People::default(), true, None).list;
        let list: Vec<_> = list.into_iter().map(|offer| offer.text).collect();
        assert_eq!(list[..2], ["rare", "clinvar"]);
        assert_eq!(list[1..8], *super::COMMON);
    }

    #[test]
    fn offers_by_the_letters_typed() {
        assert_eq!(offered("pass and dep")[0], "depth");
        assert_eq!(offered("pass o"), ["or"]);
        // The whole name counts most, then the first letters, then those in the middle.
        assert_eq!(offered("alt")[..2], ["alt", "alt_reads"]);
        assert_eq!(offered("reads")[0], "alt_reads");
        assert!(offered("depth >= ").is_empty());
        assert!(Typing::of("nothing = 1 and ").is_none());
    }

    #[test]
    fn taking_an_offer_leaves_a_line_that_goes_on() {
        for (line, text, after) in [
            ("pass and dep", "depth", "pass and depth "),
            ("depth ", ">=", "depth >= "),
            ("genotype in (het ", ",", "genotype in (het, "),
            ("genotype in (het ", ")", "genotype in (het) "),
        ] {
            let typing = Typing::of(line).unwrap();
            let offers = typing.offers(&People::default(), true, None);
            let Some(offer) = offers.list.iter().find(|offer| offer.text == text) else {
                panic!("{line}: {offers:?}");
            };
            assert_eq!(offers.take(line, offer), after);
        }
    }

    #[test]
    fn a_lookup_is_refused_where_it_stands() {
        for line in ["pass and gene = TP53", "pass and gene", "pass and gene = "] {
            let fault = read_without_lookups(line).unwrap_err();
            assert_eq!((fault.position, fault.length), (10, 4), "{line}");
        }
        assert!(read_without_lookups(" ").unwrap().is_none());
        assert!(read_without_lookups("pass").unwrap().is_some());
    }
}
