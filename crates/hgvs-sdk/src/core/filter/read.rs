//! Reads a filter line. `not` binds first, then `and`, then `or`.

use super::super::NEW_TERM;
use super::super::words::{excerpt, nearest_match};
use super::next::{Next, Wants};
use super::owned::owned;
use super::step::{Comparison, Simple, Step};
use super::{
    ANY, Field, Filter, FilterError, Kind, MAX_CHARACTERS, MAX_NESTING, MISSING, Node, Owner, Test,
    UNKNOWN, combines, number, terms,
};
use std::ops::Bound;

const KEYWORDS: [&str; 4] = ["and", "or", "not", "in"];
/// Longer signs come first, so `<=` is never read as `<`.
const SIGNS: [&str; 10] = ["..", "!=", "<=", ">=", "=", "<", ">", "(", ")", ","];
/// Signs from other languages, and what they are here.
const FOREIGN: [(&str, &str); 9] = [
    ("==", "="),
    ("=>", ">="),
    ("=<", "<="),
    ("<>", "!="),
    ("&&", "and"),
    ("||", "or"),
    ("&", "and"),
    ("|", "or"),
    ("!", "not"),
];

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Quoted(String),
    Sign(&'static str),
    End,
}

/// A token and the bytes of the line it covers.
#[derive(Clone, Debug)]
struct Spot {
    token: Token,
    start: usize,
    end: usize,
}

impl Spot {
    fn is_sign(&self, sign: &str) -> bool {
        matches!(self.token, Token::Sign(found) if found == sign)
    }

    fn is_keyword(&self, keyword: &str) -> bool {
        matches!(&self.token, Token::Word(word) if word.eq_ignore_ascii_case(keyword))
    }

    fn is_any_keyword(&self) -> bool {
        KEYWORDS.iter().any(|keyword| self.is_keyword(keyword))
    }
}

struct Reader<'a, F: 'static> {
    line: &'a str,
    fields: &'static [Field<F>],
    positive_only: fn(F) -> bool,
    /// The token before `next`, for a message about a line that ends too early.
    last: Spot,
    next: Spot,
    depth: usize,
    /// Where brackets would go to show that `and` binds before `or`.
    implied: Vec<(usize, char)>,
    /// The parts that the outermost `and` joins.
    steps: Vec<Step>,
    parts: Vec<(String, bool)>,
    /// The values of the condition that is being read, as the field spells them.
    values: Vec<String>,
    /// What was read last, if it is one condition without brackets around it.
    simple: Option<Simple>,
    /// Whose value the condition that is being read is about, if a name stands before the field.
    owner: Option<&'static Owner<F>>,
    /// Each field in the line, and the bytes it covers.
    named: Vec<(F, usize, usize)>,
    /// What can stand where the reading is.
    wants: Option<Wants<F>>,
}

/// What can come next at the end of a line that somebody still types. None after a mistake.
pub(super) fn next<F: Copy>(line: &str, fields: &'static [Field<F>]) -> Option<Next<F>> {
    let mut reader = Reader::new(line, fields, |_| false);
    let from = loop {
        let end = reader.next.end;
        match reader.step() {
            Ok(()) if reader.next.token != Token::End => {}
            // A word may go on, and a sign or a quoted text is whole.
            Ok(()) if matches!(reader.last.token, Token::Word(_)) && end == line.len() => {
                break reader.last.start;
            }
            Ok(()) => break line.len(),
            // Only a quote that nobody has closed yet.
            Err(_) => {
                let rest = line.get(end..)?.trim_start();
                rest.starts_with(['"', '\'']).then_some(())?;
                break line.len() - rest.len();
            }
        }
    };
    let mut reader = Reader::new(line.get(..from)?, fields, |_| false);
    reader.step().ok()?;
    let _ = reader.any();
    let wants = reader.wants.filter(|_| reader.next.token == Token::End)?;
    Some(Next { from, wants })
}

pub(super) fn line<F: Copy>(
    line: &str,
    fields: &'static [Field<F>],
    positive_only: fn(F) -> bool,
) -> Result<Filter<F>, FilterError> {
    let mut reader = Reader::new(line, fields, positive_only);
    let count = line.chars().count();
    if count > MAX_CHARACTERS {
        let message =
            format!("The filter is {count} characters long. The limit is {MAX_CHARACTERS}.");
        return Err(reader.error(message, (0, line.len())));
    }
    reader.step()?;
    if reader.next.token == Token::End {
        let numeric = fields.iter().find(|field| field.kind == Kind::Number);
        let example = numeric.or(fields.first()).map_or("", |field| field.example);
        let message = format!("The filter is empty. Write a condition such as {example}.");
        return Err(reader.error(message, (0, 0)));
    }
    let root = reader.any()?;
    if reader.next.token != Token::End {
        return Err(reader.expected("and, or or the end", ""));
    }
    let mut reading = line.to_owned();
    reader.implied.sort_unstable();
    for (at, bracket) in reader.implied.iter().rev() {
        reading.insert(*at, *bracket);
    }
    Ok(Filter {
        root,
        steps: reader.steps,
        parts: reader.parts,
        reading: (!reader.implied.is_empty()).then_some(reading),
        named: reader.named,
    })
}

impl<'a, F: Copy> Reader<'a, F> {
    fn new(line: &'a str, fields: &'static [Field<F>], positive_only: fn(F) -> bool) -> Self {
        let start = Spot {
            token: Token::End,
            start: 0,
            end: 0,
        };
        Self {
            line,
            fields,
            positive_only,
            last: start.clone(),
            next: start,
            depth: 0,
            implied: Vec::new(),
            steps: Vec::new(),
            parts: Vec::new(),
            values: Vec::new(),
            owner: None,
            simple: None,
            named: Vec::new(),
            wants: None,
        }
    }

    fn any(&mut self) -> Result<Node<F>, FilterError> {
        let (mut nodes, mut groups) = (Vec::new(), Vec::new());
        let first = self.next.start;
        loop {
            let start = self.next.start;
            let mut parts = vec![self.part()?];
            let mut steps = vec![self.step_from(start)];
            while self.next.is_keyword("and") {
                self.step()?;
                let start = self.next.start;
                parts.push(self.part()?);
                steps.push(self.step_from(start));
            }
            if self.depth == 0 {
                self.steps = steps;
            }
            if parts.len() > 1 {
                groups.extend([(start, '('), (self.last.end, ')')]);
            }
            nodes.push(one_or(parts, Node::All));
            if !self.next.is_keyword("or") {
                break;
            }
            self.step()?;
        }
        if nodes.len() > 1 {
            if self.depth == 0 {
                self.simple = None;
                self.steps = vec![self.step_from(first)];
            }
            self.implied.append(&mut groups);
        }
        Ok(one_or(nodes, Node::Any))
    }

    /// What was read since `start`.
    fn step_from(&mut self, start: usize) -> Step {
        let text = self.line.get(start..self.last.end).unwrap_or_default();
        Step {
            text: text.to_owned(),
            position: self.character(start),
            simple: self.simple.take(),
        }
    }

    /// One of the parts that `and` and `or` join.
    fn part(&mut self) -> Result<Node<F>, FilterError> {
        let start = self.next.start;
        let group = self.next.is_sign("(");
        let negated = self.next.is_keyword("not");
        let before = self.parts.len();
        let part = self.one()?;
        if !group {
            // A negation is removed as a whole, including any bracketed expression.
            self.parts.truncate(before);
            self.parts.push((
                self.line
                    .get(start..self.last.end)
                    .unwrap_or_default()
                    .to_owned(),
                negated,
            ));
        }
        self.wants = Some(Wants::Join {
            closes: self.depth > 0,
        });
        Ok(part)
    }

    fn one(&mut self) -> Result<Node<F>, FilterError> {
        let opening = self.next.clone();
        let negated = opening.is_keyword("not");
        if !negated && !opening.is_sign("(") {
            return self.condition();
        }
        self.depth += 1;
        if self.depth > MAX_NESTING {
            let at = self.character(opening.start);
            let message = format!(
                "The filter goes more than {MAX_NESTING} brackets or nots deep at character {at}."
            );
            return Err(self.error(message, (opening.start, opening.end)));
        }
        self.step()?;
        let node = if negated {
            let node = self.one()?;
            let simple = self.simple.take().filter(|simple| !simple.not);
            self.simple = simple.map(|simple| Simple {
                not: true,
                ..simple
            });
            Node::Not(Box::new(node))
        } else {
            let node = self.any()?;
            self.close(&opening, "and, or or )")?;
            self.simple = None;
            node
        };
        self.depth -= 1;
        Ok(node)
    }

    fn close(&mut self, opening: &Spot, expected: &str) -> Result<(), FilterError> {
        if self.next.is_sign(")") {
            return self.step();
        }
        if self.next.token == Token::End {
            let at = self.character(opening.start);
            let message = format!("The bracket at character {at} is never closed.");
            return Err(self.error(message, (opening.start, opening.end)));
        }
        Err(self.expected(expected, ""))
    }

    fn condition(&mut self) -> Result<Node<F>, FilterError> {
        let field = self.field()?;
        self.wants = Some(Wants::Test(field, self.owner));
        self.values.clear();
        let sign = self.next.clone();
        if field.kind == Kind::Flag {
            return match sign.token {
                Token::Sign(sign @ ("=" | "!=" | "<" | "<=" | ">" | ">=")) => {
                    let name = field.name;
                    let fix = if (self.positive_only)(field.id) {
                        format!("Write {name}.")
                    } else {
                        format!("Write {name} or not {name}.")
                    };
                    let misfit =
                        self.misfit(&format!("'{name}' stands alone, so "), " doesn't fit", &fix);
                    let fits = matches!(sign, "=" | "!=")
                        && self.step().is_ok()
                        && self.next.is_keyword(MISSING);
                    if !fits {
                        return Err(misfit);
                    }
                    self.step()?;
                    Ok(self.missing(field, sign))
                }
                _ => {
                    self.simple = Some(self.simple(field, Comparison::Is));
                    Ok(Node::Condition(self.id(field), vec![Test::Flag]))
                }
            };
        }
        if sign.is_keyword("has") {
            return self.terms_of(field);
        }
        if sign.is_keyword("in") {
            return self.within(field);
        }
        let Token::Sign(sign @ ("=" | "!=" | "<" | "<=" | ">" | ">=")) = sign.token else {
            let hint = if sign.is_keyword("not") {
                " Write not before the field."
            } else {
                ""
            };
            let signs = match field.kind {
                Kind::Terms(_) => "= != in or has",
                _ => "= != < <= > >= or in",
            };
            return Err(self.expected(signs, hint));
        };
        if field.kind != Kind::Number && !matches!(sign, "=" | "!=") {
            return Err(self.text_only(field));
        }
        self.step()?;
        let missing = self.expected("a number", "");
        let test = self.value(field)?;
        let test = match (sign, test) {
            ("<", Test::Number(_, Bound::Included(n))) => {
                Test::Number(Bound::Unbounded, Bound::Excluded(n))
            }
            ("<=", Test::Number(_, high)) => Test::Number(Bound::Unbounded, high),
            (">", Test::Number(Bound::Included(n), _)) => {
                Test::Number(Bound::Excluded(n), Bound::Unbounded)
            }
            (">=", Test::Number(low, _)) => Test::Number(low, Bound::Unbounded),
            (_, test) => test,
        };
        if matches!(test, Test::Missing) && !matches!(sign, "=" | "!=") {
            return Err(missing);
        }
        if matches!(test, Test::Missing) {
            return Ok(self.missing(field, sign));
        }
        self.simple = Some(self.simple(field, Comparison::of(sign)));
        let node = Node::Condition(self.id(field), vec![test]);
        Ok(if sign == "!=" {
            Node::Not(Box::new(node))
        } else {
            node
        })
    }

    /// Whether the field has no value, or with `!=` whether it has one.
    fn missing(&mut self, field: &'static Field<F>, sign: &str) -> Node<F> {
        let not = sign == "!=";
        self.simple = Some(Simple {
            not,
            ..self.simple(field, Comparison::Missing)
        });
        let node = Node::Condition(self.id(field), vec![Test::Missing]);
        if not { Node::Not(Box::new(node)) } else { node }
    }

    /// The field's own ID, or that of the owner's value.
    fn id(&self, field: &Field<F>) -> F {
        self.owner.map_or(field.id, |owner| owner.id)
    }

    /// What follows a field from the word `in`: a range, or a list.
    fn within(&mut self, field: &'static Field<F>) -> Result<Node<F>, FilterError> {
        self.step()?;
        let is_list = self.next.is_sign("(");
        let tests = self.list_or_range(field)?;
        let missing = count_missing(&tests);
        self.simple = if !is_list {
            Some(self.simple(field, Comparison::Range))
        } else if missing + self.values.len() == tests.len() {
            Some(Simple {
                or_missing: missing > 0,
                ..self.simple(field, Comparison::In)
            })
        } else {
            // A list may hold ranges.
            None
        };
        Ok(Node::Condition(self.id(field), tests))
    }

    /// What follows a field that combines terms, from the word `has`: a term, or a list of them.
    fn terms_of(&mut self, field: &'static Field<F>) -> Result<Node<F>, FilterError> {
        if !matches!(field.kind, Kind::Terms(_)) {
            let before = format!("'{}' holds one value, so ", field.name);
            return Err(self.misfit(&before, " doesn't fit", "Use = or in."));
        }
        self.step()?;
        let tests = if self.next.is_sign("(") {
            self.list(field, Self::term)?
        } else {
            vec![self.term(field)?]
        };
        self.simple = Some(Simple {
            or_missing: count_missing(&tests) > 0,
            ..self.simple(field, Comparison::Has)
        });
        Ok(Node::Condition(self.id(field), tests))
    }

    /// One term of a text that may combine several.
    fn term(&mut self, field: &'static Field<F>) -> Result<Test, FilterError> {
        let spot = (self.next.start, self.next.end);
        let test = self.value(field)?;
        let Test::Terms { terms, text, known } = test else {
            return Ok(test);
        };
        if !known.contains(&text.as_str()) {
            let typed = self.line.get(spot.0..spot.1).unwrap_or_default();
            let terms: Vec<_> = terms.iter().map(|term| known_word(term, known)).collect();
            let message = format!(
                "'{}' at character {} is more than one term. Write each one in its own quotes: (\"{}\").",
                excerpt(typed.trim_matches(['"', '\''])),
                self.character(spot.0),
                terms.join("\", \"")
            );
            return Err(self.error(message, spot));
        }
        Ok(Test::Holds(vec![text], known))
    }

    fn simple(&mut self, field: &Field<F>, test: Comparison) -> Simple {
        Simple {
            field: match self.owner {
                Some(owner) => format!("{}.{}", owner.name, field.name),
                None => field.name.to_owned(),
            },
            not: false,
            test,
            values: std::mem::take(&mut self.values),
            or_missing: false,
        }
    }

    fn field(&mut self) -> Result<&'static Field<F>, FilterError> {
        self.wants = Some(Wants::Field);
        let word = match &self.next.token {
            Token::Word(word) if !self.next.is_any_keyword() => word.clone(),
            _ => return Err(self.expected("a field", "")),
        };
        let fields = self.fields;
        self.owner = None;
        if let Some(found) = owned(&word, fields, self.character(self.next.start)) {
            let (field, owner) = found?;
            self.owner = Some(owner);
            self.named.push((owner.id, self.next.start, self.next.end));
            self.step()?;
            return Ok(field);
        }
        let same = |name: &&str| name.eq_ignore_ascii_case(&word);
        if let Some(field) = fields.iter().find(|field| same(&field.name)) {
            self.named.push((field.id, self.next.start, self.next.end));
            self.step()?;
            return Ok(field);
        }
        let names: Vec<_> = fields.iter().map(|field| field.name).collect();
        let suggestion = fields
            .iter()
            .find(|field| field.also.iter().any(&same))
            .map(|field| field.name)
            .or_else(|| nearest_match(&word, &names));
        Err(self.unknown("field", &word, suggestion, || {
            format!("The fields are {}.", listed(&names))
        }))
    }

    /// `10..20`, or a list in brackets whose entries may be ranges too.
    fn list_or_range(&mut self, field: &'static Field<F>) -> Result<Vec<Test>, FilterError> {
        let opening = self.next.clone();
        if !opening.is_sign("(") {
            if field.kind != Kind::Number {
                self.wants = Some(Wants::List);
                let missing = self.expected("a list in brackets", "");
                self.step()?;
                let range = self.next.is_sign("..");
                return Err(if range {
                    self.text_only(field)
                } else {
                    missing
                });
            }
            let low = self.value(field)?;
            // The sentence says how a range goes on.
            self.wants = None;
            if !self.next.is_sign("..") {
                let hint = " Write a range such as 10..20 or a list in brackets.";
                return Err(self.expected("..", hint));
            }
            return Ok(vec![self.range(field, low, opening.start)?]);
        }
        self.list(field, Self::value_or_range)
    }

    fn value_or_range(&mut self, field: &'static Field<F>) -> Result<Test, FilterError> {
        let start = self.next.start;
        let test = self.value(field)?;
        if !self.next.is_sign("..") {
            return Ok(test);
        }
        if field.kind != Kind::Number {
            return Err(self.text_only(field));
        }
        self.range(field, test, start)
    }

    /// A list in brackets, with commas between its entries.
    fn list(
        &mut self,
        field: &'static Field<F>,
        entry: fn(&mut Self, &'static Field<F>) -> Result<Test, FilterError>,
    ) -> Result<Vec<Test>, FilterError> {
        let opening = self.next.clone();
        self.step()?;
        let mut tests = Vec::new();
        loop {
            tests.push(entry(self, field)?);
            self.wants = Some(Wants::More);
            if !self.next.is_sign(",") {
                break;
            }
            self.step()?;
        }
        self.close(&opening, ", or )")?;
        Ok(tests)
    }

    fn range(
        &mut self,
        field: &'static Field<F>,
        low: Test,
        start: usize,
    ) -> Result<Test, FilterError> {
        self.step()?;
        let high = self.value(field)?;
        let (Test::Number(low, _), Test::Number(_, high)) = (low, high) else {
            let at = self.character(start);
            let message = format!("The range at character {at} needs a number at both ends.");
            return Err(self.error(message, (start, self.last.end)));
        };
        if let (Bound::Included(first), Bound::Included(second)) = (low, high)
            && first > second
        {
            let at = self.character(start);
            let message =
                format!("The range at character {at} runs backwards. Write {second}..{first}.");
            return Err(self.error(message, (start, self.last.end)));
        }
        Ok(Test::Number(low, high))
    }

    fn value(&mut self, field: &'static Field<F>) -> Result<Test, FilterError> {
        self.wants = Some(Wants::Value(field, self.owner));
        let text = match &self.next.token {
            Token::Word(word) if !self.next.is_any_keyword() => word.clone(),
            Token::Quoted(text) => text.clone(),
            _ if field.kind == Kind::Number => return Err(self.expected("a number", "")),
            Token::Sign("<" | "<=" | ">" | ">=" | "=" | "!=" | "..") => {
                let hint = " Put text that holds other signs in quotes.";
                return Err(self.expected("a value", hint));
            }
            _ => return Err(self.expected("a value", "")),
        };
        let quoted = matches!(self.next.token, Token::Quoted(_));
        if !quoted && text.eq_ignore_ascii_case(MISSING) {
            self.step()?;
            return Ok(Test::Missing);
        }
        let mut spelling = text.clone();
        let test = match field.kind {
            Kind::Number => match number(&text) {
                Some(number) => Test::Number(Bound::Included(number), Bound::Included(number)),
                None => return Err(self.expected("a number", "")),
            },
            Kind::Choice(words) => {
                let plain = (field.plain)(&text);
                if !words.iter().any(|word| word.eq_ignore_ascii_case(plain)) {
                    return Err(match (field.covers)(&text) {
                        [] => self.not_listed(field.name, &text, &text, words.to_vec(), ", "),
                        [word] => self.unknown(field.name, &text, Some(word), String::new),
                        covered => self.too_wide(field.name, &text, covered),
                    });
                }
                spelling = known_word(plain, words);
                if spelling == ANY {
                    Test::Any
                } else if spelling == UNKNOWN {
                    Test::Unknown
                } else {
                    Test::Text(plain.to_owned())
                }
            }
            Kind::Terms(known) => {
                if let Some(word) = reason(&text, field) {
                    word.clone_into(&mut spelling);
                    Test::Without(word)
                } else {
                    let terms = self.combined(field, &text, known)?;
                    spelling = known_spelling(&text, &terms, known);
                    Test::Terms {
                        terms,
                        text: spelling.clone(),
                        known,
                    }
                }
            }
            Kind::Flag | Kind::Text => {
                (field.plain)(&text).clone_into(&mut spelling);
                Test::Text(spelling.clone())
            }
        };
        self.values.push(spelling);
        self.step()?;
        Ok(test)
    }

    /// The terms that the text combines, if its source could write it so.
    fn combined(
        &self,
        field: &Field<F>,
        text: &str,
        known: &'static [&'static str],
    ) -> Result<Vec<String>, FilterError> {
        if let Some(found) = known_terms(text, known) {
            return Ok(found);
        }
        let is_right =
            |part: &str| known_terms(part, known).is_some() || reason(part, field).is_some();
        // A word that says why there is no value stands beside no term.
        let joined = || {
            let parts: Vec<_> = terms(text).map(spelled).collect();
            parts.iter().all(|part| is_right(part)).then_some(parts)
        };
        if let Some(items) = comma_list(text, &is_right).or_else(joined) {
            let at = self.character(self.next.start);
            let message = format!(
                "'{}' at character {at} is more than one value for {}. Write each one in its own quotes: (\"{}\").",
                excerpt(text),
                field.name,
                items.join("\", \"")
            );
            return Err(self.error(message, (self.next.start, self.next.end)));
        }
        let listed = [known, field.without].concat();
        let is_wrong = |part: &&str| !is_right(part);
        let part = terms(text).find(is_wrong).unwrap_or(text);
        // The comma may belong to a term that is only misspelled.
        let part = if nearest_match(&spelled(part), &listed).is_some() {
            part
        } else {
            let mut pieces = part.split(',').map(str::trim);
            pieces.find(is_wrong).unwrap_or(part)
        };
        let mut error = self.not_listed(field.name, part, &spelled(part), listed, "; ");
        error.message.push(' ');
        error.message.push_str(NEW_TERM);
        Err(error)
    }

    /// A word that isn't on the field's list. `plain` is how the list would spell it.
    fn not_listed(
        &self,
        field: &str,
        word: &str,
        plain: &str,
        mut listed: Vec<&'static str>,
        mark: &str,
    ) -> FilterError {
        let all = listed.join(mark);
        listed.push(MISSING);
        let suggestion = nearest_match(plain, &listed);
        self.unknown(field, word, suggestion, || {
            format!("Use {all} or {MISSING}.")
        })
    }

    /// A word from another vocabulary that covers several of the field's.
    fn too_wide(&self, field: &str, word: &str, covered: &[&str]) -> FilterError {
        let message = format!(
            "'{}' at character {} covers more than one word here. Write those you mean, as in {field} in ({}).",
            excerpt(word),
            self.character(self.next.start),
            covered.join(", ")
        );
        self.error(message, (self.next.start, self.next.end))
    }

    /// Move to the next token.
    fn step(&mut self) -> Result<(), FilterError> {
        let from = self.next.end;
        let rest = self.line.get(from..).unwrap_or_default();
        let skipped = rest.len() - rest.trim_start().len();
        let (rest, start) = (rest.trim_start(), from + skipped);
        let (token, length) = match rest.chars().next() {
            None => (Token::End, 0),
            Some(quote @ ('"' | '\'')) => self.quoted(rest, start, quote)?,
            Some(first) => {
                let foreign = FOREIGN.iter().find(|(sign, _)| rest.starts_with(sign));
                let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign));
                match (foreign, sign) {
                    // `!=` is ours, although it starts with a foreign `!`.
                    (Some((wrong, right)), sign)
                        if sign.is_none_or(|sign| sign.len() < wrong.len()) =>
                    {
                        let spot = (start, start + wrong.len());
                        return Err(self.unknown_at(
                            "sign",
                            wrong,
                            Some(*right),
                            String::new,
                            spot,
                        ));
                    }
                    (_, Some(sign)) => (Token::Sign(sign), sign.len()),
                    _ => self.word(rest, start, first)?,
                }
            }
        };
        let next = Spot {
            token,
            start,
            end: start + length,
        };
        self.last = std::mem::replace(&mut self.next, next);
        Ok(())
    }

    fn word(&self, rest: &str, start: usize, first: char) -> Result<(Token, usize), FilterError> {
        let end = rest.find(|c| !is_part_of_word(c)).unwrap_or(rest.len());
        let word = rest.get(..end).and_then(|word| word.split("..").next());
        match word {
            Some(word) if !word.is_empty() => Ok((Token::Word(word.to_owned()), word.len())),
            _ => {
                let hint = || match first {
                    '“' | '”' | '‘' | '’' => "Use straight quotes.".to_owned(),
                    _ => "Put text that holds other signs in quotes.".to_owned(),
                };
                let shown = excerpt(&first.to_string());
                let spot = (start, start + first.len_utf8());
                Err(self.unknown_at("sign", &shown, None, hint, spot))
            }
        }
    }

    /// Text in quotes. A backslash keeps the next character as it is.
    fn quoted(&self, rest: &str, start: usize, quote: char) -> Result<(Token, usize), FilterError> {
        let mut text = String::new();
        let mut chars = rest.char_indices().skip(1);
        while let Some((at, c)) = chars.next() {
            match c {
                '\\' => text.extend(chars.next().map(|(_, c)| c)),
                c if c == quote => return Ok((Token::Quoted(text), at + c.len_utf8())),
                c => text.push(c),
            }
        }
        let at = self.character(start);
        let message = format!("The quote at character {at} is never closed.");
        Err(self.error(message, (start, self.line.len())))
    }

    fn character(&self, byte: usize) -> usize {
        self.line.get(..byte).unwrap_or_default().chars().count() + 1
    }

    fn error(&self, message: String, (start, end): (usize, usize)) -> FilterError {
        let part = self.line.get(start..end).unwrap_or_default();
        FilterError {
            message,
            position: self.character(start),
            length: part.chars().count(),
            suggestion: None,
        }
    }

    /// Something else was needed here.
    fn expected(&self, what: &str, hint: &str) -> FilterError {
        let shown = |spot: &Spot| excerpt(self.line.get(spot.start..spot.end).unwrap_or_default());
        let message = if self.next.token == Token::End {
            let last = shown(&self.last);
            format!("Expected {what} after '{last}', but the filter ends.{hint}")
        } else {
            let at = self.character(self.next.start);
            let found = shown(&self.next);
            format!("Expected {what} at character {at}, found '{found}'.{hint}")
        };
        self.error(message, (self.next.start, self.next.end))
    }

    /// The next token doesn't go with the field before it.
    fn misfit(&self, before: &str, after: &str, fix: &str) -> FilterError {
        let at = self.character(self.next.start);
        let sign = self
            .line
            .get(self.next.start..self.next.end)
            .unwrap_or_default();
        let message = format!("{before}'{sign}' at character {at}{after}. {fix}");
        self.error(message, (self.next.start, self.next.end))
    }

    fn text_only(&self, field: &Field<F>) -> FilterError {
        let before = format!("'{}' holds text, so ", field.name);
        let fix = match field.kind {
            Kind::Terms(_) => "Use =, !=, in or has.",
            _ => "Use =, != or in.",
        };
        self.misfit(&before, " can't compare it", fix)
    }

    fn unknown(
        &self,
        what: &str,
        word: &str,
        suggestion: Option<&'static str>,
        otherwise: impl FnOnce() -> String,
    ) -> FilterError {
        let spot = (self.next.start, self.next.end);
        self.unknown_at(what, word, suggestion, otherwise, spot)
    }

    fn unknown_at(
        &self,
        what: &str,
        word: &str,
        suggestion: Option<&'static str>,
        otherwise: impl FnOnce() -> String,
        spot: (usize, usize),
    ) -> FilterError {
        let (at, word) = (self.character(spot.0), excerpt(word));
        let fix = match suggestion {
            Some(suggestion) => format!("Did you mean '{suggestion}'?"),
            None => otherwise(),
        };
        let message = format!("Unknown {what} '{word}' at character {at}. {fix}");
        FilterError {
            suggestion,
            ..self.error(message, spot)
        }
    }
}

fn count_missing(tests: &[Test]) -> usize {
    let missing = tests.iter().filter(|test| matches!(test, Test::Missing));
    missing.count()
}

fn is_part_of_word(c: char) -> bool {
    c.is_alphanumeric() || "_-+.:*".contains(c)
}

/// The text as a line needs it: in quotes, unless it reads as one word.
pub(super) fn quoted(text: &str) -> String {
    let is_word = !text.is_empty() && text.chars().all(is_part_of_word) && !text.contains("..");
    let means_more = |word: &str| word.eq_ignore_ascii_case(text);
    if is_word && !means_more(MISSING) && !KEYWORDS.into_iter().any(means_more) {
        return text.to_owned();
    }
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// The word as the list writes it.
fn known_word(text: &str, known: &[&str]) -> String {
    let word = known.iter().find(|word| word.eq_ignore_ascii_case(text));
    (*word.unwrap_or(&text)).to_owned()
}

/// The text with each of its terms as the list writes it.
fn known_spelling(text: &str, found: &[String], known: &[&str]) -> String {
    if let Some(word) = known.iter().find(|word| combines(word, found)) {
        return (*word).to_owned();
    }
    let text = spelled(text);
    let mut spelling = String::new();
    for piece in text.split_inclusive(['/', ';']) {
        let term = piece.trim_end_matches(['/', ';']);
        spelling.push_str(&known_word(term.trim(), known));
        spelling.push_str(match piece.get(term.len()..) {
            Some(";") => "; ",
            Some(mark) => mark,
            None => "",
        });
    }
    spelling
}

/// The text with spaces for underscores, and one after each comma.
fn spelled(text: &str) -> String {
    let text = text.replace('_', " ");
    let pieces: Vec<_> = text.split(',').map(str::trim).collect();
    pieces.join(", ")
}

/// The terms that the text combines, if each of them is known. One of them may hold a `/`.
fn known_terms(text: &str, known: &[&str]) -> Option<Vec<String>> {
    let found: Vec<_> = terms(&spelled(text)).map(str::to_owned).collect();
    let is_known = |term: &String| known.iter().any(|word| word.eq_ignore_ascii_case(term));
    let is_one = known.iter().any(|word| combines(word, &found));
    (is_one || found.iter().all(is_known)).then_some(found)
}

/// The field's word for why there is no value, if the text is one.
fn reason<F>(text: &str, field: &Field<F>) -> Option<&'static str> {
    let text = spelled(text);
    let mut words = field.without.iter().copied();
    words.find(|word| word.eq_ignore_ascii_case(&text))
}

/// The texts in a list with commas that was written as one text. A term may hold a comma too.
fn comma_list(text: &str, is_right: &impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let pieces: Vec<_> = text.split(',').collect();
    let mut rest = pieces.as_slice();
    let mut items = Vec::new();
    while !rest.is_empty() {
        let (item, length) = [2, 1].into_iter().find_map(|length| {
            let item = rest.get(..length)?.join(",");
            is_right(&item).then_some((item, length))
        })?;
        items.push(spelled(item.trim()));
        rest = rest.get(length..).unwrap_or_default();
    }
    Some(items)
}

fn one_or<F>(mut nodes: Vec<Node<F>>, join: fn(Vec<Node<F>>) -> Node<F>) -> Node<F> {
    match nodes.pop() {
        Some(only) if nodes.is_empty() => only,
        last => {
            nodes.extend(last);
            join(nodes)
        }
    }
}

/// `a, b and c`.
fn listed(words: &[&str]) -> String {
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.concat(),
    }
}
