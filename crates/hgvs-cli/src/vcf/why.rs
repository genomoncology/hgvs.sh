//! The same short answers on stdout and in the viewer.
use hgvs_sh::vcf::session::{Explanation, Location, Reason, Variant, Verdict};

fn safe(s: &str) -> String {
    s.replace(hgvs_sh::cells::is_harmful, " ")
}

fn location(site: &Location) -> String {
    format!(
        "Row {}, {}:{} {}>{}",
        site.row,
        safe(&site.chromosome),
        site.position,
        safe(&site.reference),
        safe(&site.alternate)
    )
}

fn describe(v: &Variant, panel: bool) -> String {
    let name = location(&v.location);
    let conditions = v
        .conditions
        .iter()
        .filter(|c| !v.not_carried || c.why != Reason::Waits);
    let count = conditions.clone().count();
    let mut text = match v.answer {
        Verdict::Listed => return format!("{name}, is listed."),
        Verdict::Waiting => format!("{name}, waits for a look-up:"),
        Verdict::Hidden => match count {
            1 if v.not_carried => {
                return format!("{name}, is hidden because the sample doesn't carry it.");
            }
            1 => format!("{name}, is hidden by one condition:"),
            n => format!("{name}, is hidden by {n} conditions:"),
        },
    };
    for c in conditions {
        text.push_str(if panel || count > 1 { "\n  " } else { " " });
        text.push_str(&safe(&c.text));
        text.push('.');
        match c.why {
            Reason::LookupFailed => {
                text.push_str(" The row is undecided because its lookup failed.")
            }
            Reason::Missing => text.push_str(" Its value is missing."),
            Reason::Waits if v.answer == Verdict::Waiting => (),
            Reason::Waits => text.push_str(" It waits for a look-up."),
            Reason::Fails => {
                if c.negated {
                    text.push_str(" The condition inside is true.");
                }
                if !c.value.is_empty() {
                    text.push_str(&format!(" It has {}.", safe(&c.value)))
                }
            }
        }
    }
    text
}

pub(crate) fn file_size(rows: usize) -> String {
    let unit = if rows == 1 { "row" } else { "rows" };
    format!("The file has {} {unit}.", hgvs_sh::grouped(rows as u64))
}

pub(crate) fn lines(answer: &Explanation, panel: bool) -> Vec<String> {
    let mut lines: Vec<_> = answer.variants.iter().map(|v| describe(v, panel)).collect();
    if answer.more > 0 {
        lines.push(format!("and {} more", answer.more))
    }
    if answer.incomplete {
        lines.push("Some genes haven't been looked up. Only known matches are shown.".to_owned());
    } else if let Some(rows) = answer.file_rows {
        lines.push(file_size(rows));
    } else if lines.is_empty() {
        lines.push(format!(
            "The file doesn't have {}.",
            safe(answer.asked.trim())
        ));
        if !answer.near.is_empty() {
            let mut nearby = String::from("Nearby:");
            for site in &answer.near {
                nearby.push_str(&format!("\n  {}.", location(site)));
            }
            lines.push(nearby);
        }
    }
    lines
}
