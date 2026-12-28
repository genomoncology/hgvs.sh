//! Draws an open table.

use super::super::draw::{
    BOLD, DOUBT, FAULT, Keys, Line, PLAIN, Page, QUIET, count, counted, cut, fact, width, wrap,
};
use super::{At, Cursor, Group, Held, Item, Of, Planned, Table, held, saving};
use hgvs_sh::table::{OneRow, session::words};

pub(in super::super) const HELP: Keys = &[
    ("In a table", ""),
    ("← →", "Another column or genome build, or the next row"),
    ("x", "Take back what you chose or wrote"),
    ("l", "Look variants up. It asks before it sends"),
    ("Enter", "Open the rows, or one of them"),
    (
        "n",
        "Write what a row should say. Only that row is asked again",
    ),
    ("c", "The columns and the genome build"),
    ("s", "Save the table under a new name"),
];

/// The lines under a list that say more about the marked one, with the rule above them.
const ABOUT: usize = 6;

/// How many lines a list has room for.
pub(super) fn listed(height: usize) -> usize {
    // The title, a line under it, one for a notice, and the keys.
    height.saturating_sub(ABOUT + 4).max(1)
}

pub(in super::super) fn draw(table: &Table, notice: Option<&str>, page: &mut Page<'_>) {
    if let Some(saving) = &table.saving {
        return saving::draw(saving, table, notice, page);
    }
    if table.asks {
        return draw_question(table, page);
    }
    if table.is_looking_up() {
        return draw_progress(table, page);
    }
    let Some(plan) = &table.plan else {
        page.title(&table.name, "");
        page.put(1, 2, "Reading the table…", QUIET);
        return page.keys(&[("Esc", "back"), ("q", "quit")], "");
    };
    match table.at.last() {
        Some(At::Held(cursor)) => draw_held(table, plan, *cursor, page),
        Some(At::Plan { .. }) => draw_plan(table, plan, page),
        Some(At::Result(cursor)) => draw_result(table, plan, *cursor, notice.is_none(), page),
        Some(At::Rows(group, cursor)) => draw_rows(table, *group, *cursor, page),
        Some(At::Row(row, scroll)) => draw_row(table, *row, *scroll, page),
        None => {}
    }
    // Under a list, and over the keys of a row.
    let y = page.room().height.saturating_sub(match table.at.last() {
        Some(At::Plan { .. } | At::Row(..)) => 2,
        _ => ABOUT + 2,
    });
    if let Some(notice) = notice.filter(|_| table.writing.is_none()) {
        page.put(1, y, &cut(notice, page.width() - 2), BOLD);
    }
}

/// Texts below each other, as many lines as there is room for.
fn say(texts: Vec<(String, ratatui::style::Style)>, from: usize, to: usize, page: &mut Page<'_>) {
    let mut lines = texts.into_iter().flat_map(|(text, style)| {
        let lines = wrap(&text, page.width() - 2).into_iter();
        lines.map(move |line| (line, style)).collect::<Vec<_>>()
    });
    let shown: Vec<_> = lines.by_ref().take(to.saturating_sub(from)).collect();
    let is_cut = lines.next().is_some();
    for (at, (line, style)) in shown.iter().enumerate() {
        page.put(1, from + at, line, *style);
        if is_cut && at + 1 == shown.len() {
            page.put(
                width(line).min(page.width() - 3) + 1,
                from + at,
                "…",
                *style,
            );
        }
    }
}

/// What stands under a list about its marked line.
fn about(texts: Vec<(String, ratatui::style::Style)>, page: &mut Page<'_>) {
    let last = page.room().height.saturating_sub(1);
    let y = last.saturating_sub(ABOUT);
    page.put(0, y, &"─".repeat(page.width()), QUIET);
    say(texts, y + 1, last, page);
}

/* ---------- What a file holds ---------- */

fn rows_of(plan: &Planned, part: usize) -> String {
    plan.parts.get(part).map_or_else(String::new, |part| {
        format!("Rows {} to {}", count(part.from), count(part.to))
    })
}

fn draw_held(table: &Table, plan: &Planned, mut cursor: Cursor, page: &mut Page<'_>) {
    let title = match plan.sheets.len() {
        0 => counted(plan.parts.len(), "table"),
        sheets => counted(sheets, "sheet"),
    };
    page.title(&table.name, &title);
    let entries = held(plan);
    let heading = if plan.sheets.is_empty() {
        "Table"
    } else {
        "Sheet"
    };
    page.put(1, 1, heading, QUIET);
    page.put_right(1, "Changes", QUIET);
    let mut texts = Vec::new();
    for (y, at) in cursor
        .fit(entries.len(), listed(page.room().height))
        .enumerate()
    {
        let (x, name, changes, says) = match entries.get(at) {
            Some(Held::Sheet(at)) => {
                let Some(sheet) = plan.sheets.get(*at) else {
                    continue;
                };
                let says = match (sheet.is_hidden, sheet.is_taken) {
                    (true, _) => "The file hides this sheet.",
                    (_, true) => "It has the most DNA changes, or you chose it.",
                    _ => "Only one sheet is looked up.",
                };
                (1, sheet.name.clone(), sheet.changes, says)
            }
            Some(Held::Part(at)) => {
                let changes = plan.parts.get(*at).map(|part| part.about.changes);
                let x = if plan.sheets.is_empty() { 1 } else { 3 };
                let says =
                    "It has columns of its own. All tables of a sheet are looked up together.";
                (x, rows_of(plan, *at), changes, says)
            }
            None => continue,
        };
        let changes = changes.map_or_else(|| "not read".to_owned(), count);
        let end = page.put_right(y + 2, &changes, PLAIN);
        page.put(x, y + 2, &cut(&name, end.saturating_sub(x + 2)), PLAIN);
        if at == cursor.mark {
            page.mark(y + 2);
            texts = vec![(name, BOLD), (says.to_owned(), PLAIN)];
        }
    }
    about(texts, page);
    let keys = [
        ("Enter", "its columns"),
        ("↑↓", "move"),
        ("Esc", "back"),
        ("?", "help"),
        ("q", "quit"),
    ];
    page.keys(&keys, "");
}

/* ---------- Before a look-up ---------- */

/// Where the answers stand.
const ANSWER: usize = 19;
/// What nobody said stands beside this word.
const GUESSED: &str = "guessed";

struct Shown {
    name: &'static str,
    answer: String,
    /// Whether a person said so.
    is_own: bool,
    hint: String,
}

fn shown(table: &Table, plan: &Planned, at: usize, line: Of) -> Option<Shown> {
    let part = plan.parts.get(at)?;
    let wish = table.choices.tables.get(&at);
    let columns = wish.map(|wish| &wish.columns);
    let own = |is_own: bool| if is_own { "yours" } else { GUESSED };
    Some(match line {
        Of::Table => Shown {
            name: "Table",
            answer: rows_of(plan, at),
            is_own: true,
            hint: format!("{} of {}", at + 1, plan.parts.len()),
        },
        Of::Build => {
            let chosen = wish.and_then(|wish| wish.assembly.clone());
            let hint = match (&chosen, part.about.is_build_said, part.build.as_str()) {
                (Some(_), _, _) => "yours",
                (None, true, _) => "the table names it",
                (None, false, "GRCh38") => "guessed, the usual one",
                (None, false, _) => "from your settings",
            };
            Shown {
                name: "Genome build",
                is_own: chosen.is_some(),
                answer: chosen.unwrap_or_else(|| part.build.clone()),
                hint: hint.to_owned(),
            }
        }
        Of::Column(of) => {
            let chosen = columns.and_then(|columns| columns.places.get(&of).copied());
            let mut taken = part.columns.iter();
            // The plan says which one is read. Only if it can't, there is just the choice.
            let taken = taken.find(|(one, _, _)| *one == of).map(|one| one.1);
            let number = taken.or(chosen);
            let cells = number.into_iter().flat_map(|number: usize| {
                let rows = part.rows.iter();
                rows.filter_map(move |row| row.get(number - 1))
            });
            let cells = cells
                .map(|cell| cell.trim())
                .filter(|cell| !cell.is_empty());
            let cells = cells.take(3).collect::<Vec<_>>().join(", ");
            let hint = format!("{:<8} {cells}", own(chosen.is_some()));
            let name = number.and_then(|number| part.names.get(number - 1));
            Shown {
                name: of.name(),
                answer: name.cloned().unwrap_or_else(|| "–".to_owned()),
                is_own: chosen.is_some(),
                hint: number.map_or_else(|| "none found".to_owned(), |_| hint),
            }
        }
        Of::On => Shown {
            name: "Gene for all",
            answer: String::new(),
            is_own: true,
            hint: "if no row names one".to_owned(),
        },
        Of::Headings => {
            let row = columns.and_then(|columns| columns.header_row);
            Shown {
                name: "Headings in row",
                answer: count(row.unwrap_or(part.header_row)),
                is_own: row.is_some(),
                hint: own(row.is_some()).to_owned(),
            }
        }
    })
}

fn draw_plan(table: &Table, plan: &Planned, page: &mut Page<'_>) {
    let Some(At::Plan {
        part: at,
        cursor,
        on,
    }) = table.at.last()
    else {
        return;
    };
    let (part, mut cursor) = (plan.parts.get(*at), *cursor);
    let rows = part.map_or(0, |part| part.about.rows);
    page.title(&table.name, &counted(rows, "row"));
    let (lines, height) = (table.lines(), page.room().height);
    // The title, a rule, three lines about what goes out, one for a notice, and the keys.
    let most = lines.len().min(height.saturating_sub(7)).max(1);
    let y = if height > lines.len() + 14 { 2 } else { 1 };
    let wide = page.width().saturating_sub(ANSWER + 2).min(26);
    for (to, line) in cursor.fit(lines.len(), most).enumerate() {
        let Some(line) = lines.get(line) else {
            continue;
        };
        let Some(shown) = shown(table, plan, *at, *line) else {
            continue;
        };
        let (is_marked, y) = (Some(*line) == table.line(), y + to);
        page.put(2, y, shown.name, PLAIN);
        if *line == Of::On && is_marked {
            on.draw((ANSWER, y), wide, |_| false, page);
            continue;
        }
        let answer = if *line == Of::On {
            &on.text
        } else {
            &shown.answer
        };
        // What a person said stands out, and a guess doesn't.
        let style = if shown.is_own { BOLD } else { PLAIN };
        page.put(ANSWER, y, &cut(answer, wide), style);
        let x = ANSWER + wide + 3;
        let room = page.width().saturating_sub(x + 1);
        page.put(
            x,
            y,
            &cut(&shown.hint, room),
            match (shown.is_own, shown.hint.starts_with(GUESSED)) {
                (true, _) => PLAIN,
                (false, true) => DOUBT,
                (false, false) => QUIET,
            },
        );
        if is_marked {
            page.put(ANSWER - 2, y, "‹", PLAIN);
            page.put(ANSWER + wide, y, "›", PLAIN);
            page.mark(y);
        }
    }
    let y = y + most;
    page.put(0, y, &"─".repeat(page.width()), QUIET);
    let is_old = table.is_new || table.is_waiting();
    let mut texts = Vec::new();
    if is_old {
        texts.push(("Reading the table…".to_owned(), QUIET));
    } else {
        let message = part.and_then(|part| part.message.as_ref());
        let fault = plan.fault.as_ref().filter(|fault| Some(*fault) != message);
        texts.extend(
            [message, fault]
                .into_iter()
                .flatten()
                .map(|text| (text.clone(), FAULT)),
        );
        texts.extend(
            table
                .client
                .as_ref()
                .err()
                .map(|text| (text.clone(), DOUBT)),
        );
        let mut says = plan.says.iter();
        texts.extend(says.next().map(|text| (text.clone(), BOLD)));
        texts.extend(says.map(|text| (text.clone(), PLAIN)));
        if plan.is_done && plan.fault.is_none() {
            texts.push(("Everything here was looked up.".to_owned(), PLAIN));
        }
        texts.extend(
            part.iter()
                .flat_map(|part| &part.stays)
                .map(|text| (text.clone(), QUIET)),
        );
    }
    say(texts, y + 1, height.saturating_sub(2), page);
    draw_plan_keys(table, plan, page);
}

fn draw_plan_keys(table: &Table, plan: &Planned, page: &mut Page<'_>) {
    let look = if plan.texts > 0 || table.is_new {
        format!("look {} up", counted(plan.texts, "variant"))
    } else if !plan.is_done {
        "ask for the rest".to_owned()
    } else {
        "show the result".to_owned()
    };
    let mut keys = if table.is_typing() {
        vec![("Enter", "take it"), ("↑↓", "move"), ("Esc", "back")]
    } else {
        vec![
            ("Enter", look.as_str()),
            ("← →", "change"),
            ("x", "guess again"),
            ("↑↓", "move"),
            ("Esc", "back"),
            ("?", "help"),
            ("q", "quit"),
        ]
    };
    if plan.fault.is_some() && !table.is_typing() {
        keys.remove(0);
    }
    page.keys(&keys, "");
}

/* ---------- Looking up ---------- */

fn draw_question(table: &Table, page: &mut Page<'_>) {
    page.title("Look variants up?", &table.name);
    let says = table.plan.iter().flat_map(|plan| &plan.says);
    let styles = std::iter::once(BOLD).chain(std::iter::repeat(PLAIN));
    // Whoever comes from a row or a result didn't see which columns are read now.
    let parts = table.plan.iter().flat_map(|plan| &plan.parts);
    let stays = parts.flat_map(|part| &part.stays).map(|text| (text, QUIET));
    let says: Vec<_> = says.zip(styles).chain(stays).collect();
    let wide = page.width() - 2;
    let lines: usize = says.iter().map(|(text, _)| wrap(text, wide).len()).sum();
    let last = page.room().height.saturating_sub(1);
    // In a small window the texts need the room of the lines between them.
    let is_roomy = lines + says.len() + 2 <= last;
    let mut texts = Vec::new();
    for (text, style) in says {
        texts.push((text.clone(), style));
        texts.extend(is_roomy.then(|| (" ".to_owned(), PLAIN)));
    }
    say(texts, if is_roomy { 2 } else { 1 }, last, page);
    let keys = [("y", "yes, look them up"), ("Esc", "no, send nothing")];
    page.keys(&keys, "");
}

fn draw_progress(table: &Table, page: &mut Page<'_>) {
    page.title(&table.name, "");
    let job = table.job.as_ref();
    let told = job.and_then(super::Job::told);
    let all = table.plan.as_ref().map_or(0, |plan| plan.texts);
    let wide = (page.width() - 2).min(50);
    let (text, more) = match told {
        _ if job.is_some_and(|job| job.is_stopped) => ("Stopping…".to_owned(), None),
        Some(told) => {
            let done = told.done.min(all);
            page.put(1, 3, &"█".repeat(wide * done / all.max(1)), QUIET);
            let text = format!("{} of {} looked up", count(done), counted(all, "variant"));
            let name = told.stage.name();
            (
                text,
                name.map(|name| format!("{name}: {} left", count(told.left))),
            )
        }
        None => {
            let client = table.client.as_ref();
            let to = client.map_or_else(|_| String::new(), |client| client.target());
            (format!("Asking {to} what it has…"), None)
        }
    };
    page.put(1, 2, &cut(&text, page.width() - 2), BOLD);
    page.put(
        1,
        5,
        &cut(&more.unwrap_or_default(), page.width() - 2),
        PLAIN,
    );
    page.keys(
        &[("Esc", "stop, and keep what is there"), ("q", "quit")],
        "",
    );
}

/* ---------- What came of it ---------- */

fn draw_result(
    table: &Table,
    plan: &Planned,
    mut cursor: Cursor,
    says_state: bool,
    page: &mut Page<'_>,
) {
    let Some(found) = &table.found else { return };
    let summary = &found.summary;
    page.title(&table.name, &counted(table.rows(), "row"));
    let mut x = 1;
    for (number, name) in &found.counts {
        let said = count(*number);
        page.put(x, 1, &said, if *number > 0 { BOLD } else { PLAIN });
        page.put(x + width(&said) + 1, 1, name, PLAIN);
        x += width(&said) + width(name) + 4;
    }
    let items = table.items();
    let mut texts = Vec::new();
    for (y, at) in cursor
        .fit(items.len(), listed(page.room().height))
        .enumerate()
    {
        let Some(item) = items.get(at) else { continue };
        let (number, text, more) = of_item(table, *item);
        let number = number.map_or_else(|| "!".to_owned(), count);
        page.put(1, y + 2, &format!("{number:>7}"), BOLD);
        page.put(
            10,
            y + 2,
            &cut(&text, page.width().saturating_sub(11)),
            PLAIN,
        );
        if at == cursor.mark {
            page.mark(y + 2);
            texts = more;
        }
    }
    about(texts, page);
    let y = page.room().height.saturating_sub(ABOUT + 2);
    let state = found.fault.clone().map(|text| (text, FAULT));
    let state = state.or(words::open(summary.open).map(|text| (text, DOUBT)));
    if let Some((text, style)) = state.filter(|_| says_state) {
        page.put(1, y, &cut(&text, page.width() - 2), style);
    }
    let enter = match items.get(cursor.mark) {
        Some(Item::Remark(at)) => {
            let remark = summary.remarks.get(*at);
            remark
                .and_then(|remark| remark.value)
                .map(|value| format!("choose {value}"))
        }
        _ => Some("open the rows".to_owned()),
    };
    let mut keys = Vec::new();
    keys.extend(enter.as_ref().map(|does| ("Enter", does.as_str())));
    if !plan.is_done {
        keys.push(("l", "go on"));
    }
    keys.extend([
        ("s", "save"),
        ("c", "columns"),
        ("Esc", "back"),
        ("?", "help"),
        ("q", "quit"),
    ]);
    page.keys(&keys, "");
}

type Says = Vec<(String, ratatui::style::Style)>;

/// A line of the result, and what there is to say about it.
fn of_item(table: &Table, item: Item) -> (Option<usize>, String, Says) {
    let nothing = (None, String::new(), Vec::new());
    let Some(found) = &table.found else {
        return nothing;
    };
    let group = match item {
        Item::Remark(at) => {
            let Some(remark) = found.summary.remarks.get(at) else {
                return nothing;
            };
            let does = remark
                .value
                .map(|value| (format!("Enter chooses {value} and looks up again."), BOLD));
            let mut says = vec![(remark.text.clone(), PLAIN)];
            says.extend(does);
            return (None, remark.text.clone(), says);
        }
        Item::Rows(group) => group,
    };
    let rows = table.count(group);
    let (text, says) = match group {
        Group::Reason(code) => {
            let reason = found.reasons.iter().find(|one| one.reason == code);
            let example = reason.and_then(|one| one.examples.first());
            let Some((reason, example)) = reason.zip(example) else {
                return nothing;
            };
            let names = example.names.join(", ");
            let title = format!("Row {}, for example: {names}", count(example.row));
            let title = title.trim_end_matches(": ").to_owned();
            let mut says = vec![(title, BOLD), (example.text.clone(), PLAIN)];
            says.extend(reason.settled_by.map(|by| {
                let what = match by {
                    "on" => "One gene or transcript",
                    "assembly" => "The genome build",
                    _ => "Another choice of columns",
                };
                (
                    format!("{what} can settle {}. c leads there.", counted(rows, "row")),
                    BOLD,
                )
            }));
            (example.text.clone(), says)
        }
        Group::Differ => {
            let text = "Your table and ClinVar say something else";
            let says = "That doesn’t tell which one is right.";
            (text.to_owned(), vec![(says.to_owned(), PLAIN)])
        }
        Group::Corrected => {
            let says = "Your own cells stay as they are. The file says what you wrote behind them.";
            (
                "Corrected by you".to_owned(),
                vec![(says.to_owned(), PLAIN)],
            )
        }
        Group::All => ("All rows".to_owned(), Vec::new()),
    };
    (Some(rows), text, says)
}

/* ---------- The rows ---------- */

fn draw_rows(table: &Table, group: Group, cursor: Cursor, page: &mut Page<'_>) {
    page.title(&table.name, &counted(table.total, "row"));
    let wide = page.width();
    let says = (wide.saturating_sub(26)) * 2 / 5;
    let differs = group == Group::Differ;
    let half = (wide.saturating_sub(28 + says)) / 2;
    // The row, its status, what the file says, and what was found or both words.
    let places = [1, 10, 25, 27 + says, 29 + says + half];
    let headings = if differs {
        ["Row", "", "In your file", "Your table", "ClinVar"]
    } else {
        ["Row", "", "In your file", "What we found", ""]
    };
    for (x, heading) in places.into_iter().zip(headings) {
        page.put(x, 1, heading, QUIET);
    }
    let mut texts = Vec::new();
    for (y, row) in table.rows.iter().enumerate() {
        let y = y + 2;
        if y >= listed(page.room().height) + 2 {
            break;
        }
        let style = if row.status == "OK" { PLAIN } else { DOUBT };
        page.put(1, y, &count(row.row), PLAIN);
        page.put(10, y, row.status, style);
        page.put(places[2], y, &cut(&row.says, says), PLAIN);
        let found = table.found.as_ref();
        let mut differences = found.into_iter().flat_map(|found| &found.differences);
        let one = differences.find(|one| differs && one.row == row.row);
        let mut more = vec![(row.says.clone(), BOLD)];
        if let Some(one) = one {
            page.put(places[3], y, &cut(&one.own, half), PLAIN);
            page.put(places[4], y, &cut(&one.clinvar, half), PLAIN);
            more.push((format!("Your table: {}", one.own), PLAIN));
            let stars = match one.stars.as_str() {
                "" => String::new(),
                stars => format!(", {stars} of 4 stars"),
            };
            more.push((format!("ClinVar: {}{stars}", one.clinvar), PLAIN));
        } else {
            let room = wide.saturating_sub(places[3] + 1);
            page.put(places[3], y, &cut(&row.finds, room), PLAIN);
            more.push((row.finds.clone(), PLAIN));
        }
        if y == cursor.mark.saturating_sub(cursor.top) + 2 {
            page.mark(y);
            texts = more;
        }
    }
    if table.rows.is_empty() {
        page.put(1, 2, "No row is left here.", QUIET);
    }
    about(texts, page);
    let at = format!("{} of {}", count(cursor.mark + 1), count(table.total));
    let keys = [
        ("Enter", "open"),
        ("↑↓", "move"),
        ("n", "correct"),
        ("s", "save"),
        ("Esc", "back"),
        ("?", "help"),
        ("q", "quit"),
    ];
    page.keys(&keys, if table.total > 0 { &at } else { "" });
}

/// Everything about a row, as lines that can be scrolled.
pub(super) fn whole(row: &OneRow<'_>, plan: &Planned, room: usize) -> Vec<Line> {
    const START: usize = 20;
    let heading = |text: &str| vec![(1, text.to_owned(), BOLD)];
    let name = |text: &str| cut(text, START - 2);
    let mut lines = vec![heading("In your file")];
    let part = plan.parts.get(row.table);
    let used: Vec<_> = part.into_iter().flat_map(|part| &part.columns).collect();
    let label = |number: usize| {
        let known = part.and_then(|part| part.names.get(number - 1));
        known.map_or_else(|| format!("Column {number}"), |known| name(known))
    };
    let cell = |number: usize| {
        let cell = row.own.get(number - 1).map_or("", |cell| cell.trim());
        fact(
            &label(number),
            if cell.is_empty() { "–" } else { cell },
            START,
            room,
        )
    };
    for (_, number, _) in &used {
        lines.extend(cell(*number));
    }
    if let Some(text) = row.corrected {
        lines.extend(fact("Corrected to", text, START, room));
    }
    let mut notes = |title: &str, is_doubt: bool| {
        let texts = row.notes.iter().filter(|note| note.is_doubt == is_doubt);
        let texts: Vec<_> = texts.flat_map(|note| wrap(&note.text, room - 1)).collect();
        if !texts.is_empty() {
            lines.extend([Vec::new(), heading(title)]);
            lines.extend(texts.into_iter().map(|text| vec![(1, text, PLAIN)]));
        }
    };
    notes("Why to look at it", true);
    notes("How it was read", false);
    lines.extend([Vec::new(), heading("What we found")]);
    lines.extend(fact("Status", row.called, START, room));
    // In the order of the saved file.
    for one in hgvs_sh::table::HEADINGS {
        let says = row.ours.get(one).filter(|says| !says.is_empty());
        lines.extend(
            says.into_iter()
                .flat_map(|says| fact(words::heading(one), says, START, room)),
        );
    }
    let others = (1..=row.own.len()).filter(|number| used.iter().all(|used| used.1 != *number));
    let others: Vec<_> = others.collect();
    if !others.is_empty() {
        lines.extend([Vec::new(), heading("The other cells of your file")]);
        lines.extend(others.into_iter().flat_map(cell));
    }
    lines
}

fn draw_row(table: &Table, row: usize, scroll: usize, page: &mut Page<'_>) {
    page.title(&format!("Row {}", count(row)), &table.name);
    let rows = page.room().text();
    let whole = table.whole.as_ref().filter(|whole| whole.row == row);
    let lines = whole.map_or(&[][..], |whole| &whole.lines);
    for (y, line) in lines.iter().skip(scroll).take(rows).enumerate() {
        for (x, text, style) in line {
            page.put(*x, y + 2, text, *style);
        }
    }
    let y = rows + 2;
    if let Some(writing) = &table.writing {
        let name = format!("Row {} should say:", count(writing.row));
        page.put(1, y, &name, BOLD);
        let x = width(&name) + 2;
        let wide = page.width().saturating_sub(x + 1);
        writing.line.draw((x, y), wide, |_| false, page);
        let keys = [("Enter", "look it up"), ("Esc", "leave it as it was")];
        return page.keys(&keys, "Empty: what the file says");
    }
    if table.asks_for_row() {
        page.put(1, y, "Looking it up…", BOLD);
        return page.keys(&[("Esc", "stop"), ("q", "quit")], "");
    }
    let about = if lines.len() > rows {
        let last = lines.len().min(scroll + rows);
        format!("Lines {} to {} of {}", scroll + 1, last, lines.len())
    } else {
        String::new()
    };
    let is_own = table.listed(Group::Corrected).contains(&row);
    let mut keys = vec![("n", "correct it")];
    if is_own {
        keys.push(("x", "take it back"));
    }
    keys.extend([
        ("← →", "other rows"),
        ("↑↓", "scroll"),
        ("s", "save"),
        ("Esc", "back"),
        ("?", "help"),
        ("q", "quit"),
    ]);
    page.keys(&keys, &about);
}
