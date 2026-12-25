//! A field with its owner in front, such as `father.depth`.

use super::super::words::{excerpt, nearest_match};
use super::{Field, FilterError, Owner};

/// A field, and the owner whose value is meant.
type Owned<F> = (&'static Field<F>, &'static Owner<F>);

/// Read a word as an owner and a field. `at` is the word's place in the line, counting characters
/// from 1. None if it has neither, so that it may still be something else.
pub(crate) fn owned<F>(
    word: &str,
    fields: &'static [Field<F>],
    at: usize,
) -> Option<Result<Owned<F>, FilterError>> {
    let (who, name) = word.split_once('.')?;
    let is_who = |owner: &&Owner<F>| owner.name.eq_ignore_ascii_case(who);
    let is_known = fields
        .iter()
        .any(|field| field.owners.iter().any(|owner| is_who(&owner)));
    let field = fields
        .iter()
        .find(|field| field.name.eq_ignore_ascii_case(name));
    let field = match field {
        Some(field) if is_known || !field.owners.is_empty() => field,
        None if is_known => return Some(Err(no_field(name, fields, at + who.chars().count() + 1))),
        _ => return None,
    };
    if field.owners.is_empty() {
        return Some(Err(FilterError {
            message: format!(
                "'{}' belongs to the variant and not to a person. Write it without '{who}.'.",
                field.name
            ),
            position: at,
            length: word.chars().count(),
            suggestion: Some(field.name),
        }));
    }
    let owner = field.owners.iter().find(is_who);
    Some(
        owner
            .map(|owner| (field, owner))
            .ok_or_else(|| no_owner(who, field.owners, at)),
    )
}

fn no_field<F>(name: &str, fields: &'static [Field<F>], at: usize) -> FilterError {
    let owned = fields.iter().filter(|field| !field.owners.is_empty());
    let names: Vec<_> = owned.map(|field| field.name).collect();
    let meant = fields.iter().find(|field| {
        let is_it = |word: &&str| word.eq_ignore_ascii_case(name);
        !field.owners.is_empty() && field.also.iter().any(is_it)
    });
    let meant = meant
        .map(|field| field.name)
        .or_else(|| nearest_match(name, &names));
    unknown("field", name, meant, at, || {
        format!("A person has {}.", one_of(&names, "and"))
    })
}

fn no_owner<F>(who: &str, owners: &'static [Owner<F>], at: usize) -> FilterError {
    let names: Vec<_> = owners.iter().map(|owner| owner.name).collect();
    let meant = owners
        .iter()
        .find(|owner| owner.also.iter().any(|word| word.eq_ignore_ascii_case(who)));
    let meant = meant
        .map(|owner| owner.name)
        .or_else(|| nearest_match(who, &names));
    unknown("person", who, meant, at, || {
        format!("Use {}.", one_of(&names, "or"))
    })
}

fn unknown(
    what: &str,
    word: &str,
    suggestion: Option<&'static str>,
    at: usize,
    otherwise: impl FnOnce() -> String,
) -> FilterError {
    let fix = match suggestion {
        Some(suggestion) => format!("Did you mean '{suggestion}'?"),
        None => otherwise(),
    };
    FilterError {
        message: format!(
            "Unknown {what} '{}' at character {at}. {fix}",
            excerpt(word)
        ),
        position: at,
        length: word.chars().count(),
        suggestion,
    }
}

fn one_of(names: &[&str], between: &str) -> String {
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, others)) => format!("{} {between} {last}", others.join(", ")),
        None => String::new(),
    }
}
