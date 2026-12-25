//! Reading XML part by part, with the place of each piece in its text.

use super::Fault;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::ops::Range;

const ENTITIES: &str = "The Excel file defines XML entities of its own. Excel never does, and harmful files do, so it isn't opened.";

/// Go through a text from its start to its end. Every element has to be closed.
pub(super) fn walk<'x>(
    text: &'x str,
    part: &str,
    mut see: impl FnMut(&Event<'x>, Range<usize>) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let broken = || Fault::damaged(part);
    let mark = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut reader = Reader::from_str(text.get(mark..).unwrap_or_default());
    let place = |reader: &Reader<&[u8]>| {
        usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX) + mark
    };
    let mut depth = 0_usize;
    let mut start = place(&reader);
    loop {
        let event = reader.read_event().map_err(|_| broken())?;
        let end = place(&reader);
        match &event {
            Event::DocType(_) => return Err(Fault::new(ENTITIES)),
            Event::Start(element) => {
                if !is_name(element.name().as_ref(), true) {
                    return Err(broken());
                }
                depth += 1;
            }
            Event::Empty(element) if !is_name(element.name().as_ref(), true) => {
                return Err(broken());
            }
            Event::End(element) => {
                if !is_name(element.name().as_ref(), true) {
                    return Err(broken());
                }
                depth = depth.checked_sub(1).ok_or_else(broken)?;
            }
            Event::Eof if depth > 0 => return Err(broken()),
            Event::Eof => return Ok(()),
            _ => {}
        }
        see(&event, start..end)?;
        start = end;
    }
}

/// Whether `name` is a safe XML name (QName when `allow_colon` is true, NCName otherwise).
pub(super) fn is_name(name: &str, allow_colon: bool) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let is_start = |sign: char| sign == '_' || sign.is_alphabetic();
    let is_rest = |sign: char| matches!(sign, '_' | '-' | '.') || sign.is_alphanumeric();
    if !is_start(first) {
        return false;
    }
    let mut colons = 0usize;
    let mut after_colon = false;
    for sign in chars {
        if sign == ':' && allow_colon && colons == 0 {
            colons = 1;
            after_colon = true;
            continue;
        }
        if after_colon {
            if !is_start(sign) {
                return false;
            }
            after_colon = false;
        } else if !is_rest(sign) {
            return false;
        }
    }
    !after_colon
}

/// The sign that a reference such as `&gt;` or `&#x3e;` stands for.
pub(super) fn entity(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            // XML has no signs that steer a terminal, not even written as numbers.
            let sign = char::from_u32(code.ok()?)?;
            (!sign.is_control() || matches!(sign, '\t' | '\n' | '\r')).then_some(sign)
        }
    }
}

fn unescape(raw: &str) -> Option<String> {
    let mut value = String::new();
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('&') {
        value.push_str(before);
        let (name, after) = after.split_once(';')?;
        value.push(entity(name)?);
        rest = after;
    }
    value.push_str(rest);
    Some(value)
}

/// The value of an attribute, by its name without a prefix.
pub(super) fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    let mut all = element.attributes().flatten();
    let found = all.find(|attribute| attribute.key.local_name().as_ref() == name)?;
    unescape(&found.value)
}

/// Attribute text for double-quoted XML. Signs that XML doesn't allow are left out.
fn escaped_attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(sign),
            _ if sign.is_control() || matches!(sign, '\u{fffe}' | '\u{ffff}') => {}
            _ => out.push(sign),
        }
    }
    out
}

/// The element once more, without some of its attributes or with other values in them.
pub(super) fn rewritten(
    element: &BytesStart<'_>,
    is_empty: bool,
    changes: &[(&str, Option<String>)],
    part: &str,
) -> Result<String, Fault> {
    let broken = || Fault::damaged(part);
    let tag = element.name();
    let tag = tag.as_ref();
    if !is_name(tag, true) {
        return Err(broken());
    }
    let mut out = format!("<{tag}");
    for entry in element.attributes() {
        let attribute = entry.map_err(|_| broken())?;
        let name = attribute.key.as_ref();
        if !is_name(name, true) {
            return Err(broken());
        }
        let value = match changes.iter().find(|(changed, _)| *changed == name) {
            Some((_, None)) => continue,
            Some((_, Some(value))) => escaped_attr(value),
            None => escaped_attr(&unescape(&attribute.value).ok_or_else(broken)?),
        };
        out.push_str(&format!(" {name}=\"{value}\""));
    }
    out.push_str(if is_empty { "/>" } else { ">" });
    Ok(out)
}

/// Text for XML. Signs that XML doesn't allow are left out.
pub(super) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' => out.push(sign),
            _ if sign.is_control() || matches!(sign, '\u{fffe}' | '\u{ffff}') => {}
            _ => out.push(sign),
        }
    }
    out
}
