//! What a cell says about a person never leaves the computer. The service here keeps every byte
//! that it gets, and the people and numbers are made up.

use super::{
    RECORDED, Reply, ask,
    book::{parts, rows, zipped},
    recording, refused, text,
};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Texts that stand before a change in a cell: people, days, records, samples, families, and
/// numbers that look like genes or accessions.
const BEFORE: [&str; 40] = [
    "MRN004417",
    "SMITH",
    "H18-4411",
    "P1",
    "AB",
    "S12",
    "19630412",
    "1963-04-12",
    "12.04.1963",
    "04/12/1963",
    "Smith, John",
    "SMITH JOHN",
    "M\u{fc}ller",
    "O'BRIEN",
    "J.D.",
    "ID:556677",
    "DOB19630412",
    "22-10433",
    "WES0031",
    "NA12878",
    "FAM12_II-3",
    "II-3",
    "X1234",
    "T790",
    "E1001",
    "B2024",
    "AA0011223",
    "CASE7",
    "PT-0042",
    "HG00096",
    "LOC4417",
    "NM_19630412.1",
    "NM_4417",
    "ENST4417",
    "NC_004417.1",
    "chr44",
    "LRG_004417x",
    "C1orf19630412",
    "BRCA2SMITH",
    "SMITH-BRCA2",
];

/// Cells that hold more than a change. Whatever is sent of them is a name in `ALLOWED`.
const AROUND: [&str; 85] = [
    "c.35G>A p.Gly12_Gly15insSMITH",
    "c.35G>A p.Gly12insSMITH",
    "c.35G>A p.12_13insSMITH",
    "c.35G>A p.Gly12_13insSMITH",
    "c.35G>A p.Gly12_Gly13ins SMITH",
    "c.35G>A p.Gly12_Gly13ins(SMITH)",
    "c.35G>A p.Gly12_Gly13insSMITH4417",
    "c.35G>A p.12delinsKLEIN",
    "c.35G>A p.G12_G13insSMITHSMITHSMITHSMITHS",
    "c.35G>A p.Phe508del(SMITH)",
    "c.35G>A p.Phe508delSMITH",
    "c.35G>A F508del(KLEIN)",
    "p.Phe508del(SMITH)",
    "F508del(KLEIN)",
    "p.F508delKLEIN",
    "c.35G>A p.Gly12*SMITH",
    "c.35G>A p.Gly12fs*4417",
    "c.35G>A p.Gly12fs*SMITH",
    "c.35G>A p.Gly12dup(SL)",
    "c.35G>A p.Gly12dupSL",
    "c.35G>A p.Gly12_Gly13insVal(SMITH)",
    "c.35G>A p.Gly12_Gly13insValSMITH",
    "c.35G>A p.(Gly12)(SMITH)Asp",
    "c.35G>A p.Gly12Asp*4417",
    "c.35G>A p.Gly12Asp/SL",
    "c.35G>A p.Gly12Asp=4417",
    "c.35G>A p.Met1ext-4417",
    "c.35G>A p.Gly12AspextSMITH",
    "c.35dup[4417]",
    "c.35dup(4417)",
    "c.35dup4417",
    "c.35dup*4417",
    "c.35del4417",
    "c.35[4417]",
    "c.35CAT[4417]",
    "c.35_36ins4417",
    "c.35_36ins(4417)",
    "c.35_36insN[4417]",
    "c.35_36insANNA",
    "c.35delANNA",
    "c.35delCATTAN",
    "c.35_37delANN",
    "c.35G>ANATTA",
    "c.35G>ANNA",
    "c.35G>CATTAN",
    "c.35inv4417",
    "c.4417",
    "c.35G>A/T/SL",
    "c.35G>A=4417",
    "c.35G>A MRN004417",
    "c.35G>A;SMITH",
    "c.35G>A,SMITH",
    "c.35G>A (H18-4411)",
    "c.35G>A_SMITH",
    "c.35G>A-19630412",
    "c.35G>A19630412",
    "c.35G>A/NATTA",
    "c.35G>A_GUNN",
    "c.35G>A[SMITH]",
    "c.35G>A|H18-4411",
    "c.35G>A+SMITH",
    "c.35G>A=SMITH",
    "c.35delSMITH",
    "c.35delCATSMITH",
    "c.35del19630412",
    "c.35del 19630412",
    "c.35del (19630412)",
    "c.35insGUNN",
    "c.35_GUNNdel",
    "c.35+19630412G>A",
    "c.19630412G>A",
    "c.35G>A p.SMITH12",
    "c.35G>A p.(Gly12Asp) SMITH",
    "c.35G>A p.Gly12AspSMITH",
    "c.35G>A p.Gly12Asp_SMITH",
    "c.35G>A p.Gly12Asp-19630412",
    "c.35G>A p.19630412",
    "c.35G>A p.Smith12",
    "c.35G>A p.Gly12Asp/SMITH",
    "c.[35G>A;SMITH]",
    "c.[35G>A];[MRN004417]",
    "c.(35G>A_SMITH)",
    "c.(SMITH)",
    "c.SMITH",
    "c.35G>A SMITH p.Gly12Asp",
];

/// Texts in the column of the protein changes.
const BESIDE: [&str; 9] = [
    "SMITH",
    "F12M",
    "S12A",
    "F508del(KLEIN)",
    "p.Phe508del(SMITH)",
    "p.F508delKLEIN",
    "KLEIN F12M",
    "4417",
    "ANNA",
];

/// The names that these tables may send. Everything else is about a person.
const ALLOWED: [&str; 9] = [
    "KRAS c.35dup",
    "NM_004985.5:c.35dup",
    "KRAS c.35dup p.Gly12Asp",
    "NM_004985.5:c.35G>A p.(Gly12Asp)",
    "KRAS c.35G>A",
    "KRAS c.35G>A p.Gly12Asp",
    "KRAS c.35G>A p.(Gly12Asp)",
    "NM_004985.5:c.35G>A",
    "NM_004985.5:c.35G>A p.Gly12Asp",
];

/// Any name is KRAS c.35G>A for this service, so that nothing stops a table at its first request.
pub(super) fn agreeable(call: &Call) -> Reply {
    let reply = match &*call.path {
        "/info" => RECORDED["info"].clone(),
        path if path.starts_with("/gene/") => RECORDED["genes"]["KRAS"].clone(),
        path => {
            let asked: Value = serde_json::from_str(&call.body).unwrap();
            let mut reply = RECORDED[recording(path, &asked)].clone();
            let known = reply["results"].as_array().unwrap().iter();
            let known = known.map(|row| (row["input"].as_str().unwrap().to_owned(), row.clone()));
            let known: std::collections::BTreeMap<_, _> = known.collect();
            let row = |name: &Value| {
                let name = name.as_str().unwrap();
                let usual = if path == "/search" {
                    &known["KRAS c.35G>A p.Gly12Asp"]
                } else {
                    &known["NC_000012.12:g.25245350C>T"]
                };
                let mut row = known.get(name).unwrap_or(usual).clone();
                row["input"] = json!(name);
                row
            };
            reply["results"] = asked["variants"]
                .as_array()
                .unwrap()
                .iter()
                .map(row)
                .collect();
            reply
        }
    };
    (200, reply.to_string(), Vec::new())
}

/// Every byte of the requests is one that this program always sends, or part of an allowed name.
fn check(what: &str, calls: &[Call]) -> Vec<String> {
    let mut sent = Vec::new();
    for call in calls {
        let mut head: Vec<_> = call.head.lines().map(str::to_lowercase).collect();
        head.sort_unstable();
        for line in head {
            let name = line.split([':', ' ']).next().unwrap();
            let is_usual = [
                "get",
                "post",
                "host",
                "accept",
                "accept-encoding",
                "content-length",
                "content-type",
                "user-agent",
            ]
            .contains(&name);
            assert!(is_usual, "{what}: {line}");
            let agent = "user-agent: ureq/";
            assert!(
                name != "user-agent" || line.starts_with(agent),
                "{what}: {line}"
            );
        }
        let path = call.path.as_str();
        assert!(
            [
                "/info",
                "/search",
                "/annotate",
                "/gene/KRAS?assembly=GRCh38"
            ]
            .contains(&path),
            "{what}: {path}"
        );
        if path == "/info" || path.starts_with("/gene/") {
            assert_eq!(call.body, "", "{what}");
            continue;
        }
        let body: Value = serde_json::from_str(&call.body).unwrap();
        for (field, value) in body.as_object().unwrap() {
            match field.as_str() {
                "variants" => {}
                "assembly" => assert_eq!(value, "GRCh38"),
                "transcripts" => assert!(value == "canonical" || value == "all"),
                "fields" => assert!(*value == json!(["gnomad"]) || *value == json!(["names"])),
                _ => panic!("{what}: {field} was sent"),
            }
        }
        for name in body["variants"].as_array().unwrap() {
            let name = name.as_str().unwrap();
            if path == "/annotate" {
                assert!(name.starts_with("NC_0000"), "{what}: {name}");
            } else if !ALLOWED.contains(&name)
                && let Some((transcript, change)) = name.split_once(':')
                && ALLOWED.contains(&&*format!("KRAS {change}"))
                && KRAS.contains(transcript)
            {
                // The same change on the gene's other transcripts.
            } else {
                assert!(ALLOWED.contains(&name), "{name:?} was sent of {what}");
                sent.push(name.to_owned());
            }
        }
    }
    sent
}

/// Ask for a table with these rows and one that can be read. Every row must come back.
fn table(head: &str, lines: &[String], args: &[&str]) -> Vec<String> {
    let good = head
        .split('\t')
        .map(|name| match name.trim_end_matches(char::is_numeric) {
            "Gene" => "KRAS",
            "cDNA" => "NM_004985.5:c.35G>A",
            _ => "",
        });
    let good = good.collect::<Vec<_>>().join("\t");
    let typed = format!("{head}\n{good}\n{}\n", lines.join("\n"));
    let (out, calls) = ask(agreeable, &[args, &["-"]].concat(), typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{typed}{}", text(&out.stderr));
    let found = super::rows(&out, '\t');
    assert_eq!(found.len(), lines.len() + 1, "a row is missing");
    for (row, line) in found.iter().skip(1).zip(lines) {
        let status = row["hgvs_status"].as_str();
        assert!(
            status == "not_read" || !row["hgvs_c"].is_empty() || status.is_empty(),
            "{line}: {row:?}"
        );
        assert!(
            status != "not_read" || !row["hgvs_note"].is_empty(),
            "{line}: no reason"
        );
    }
    let sent = check(&lines.join(" and "), &calls);
    assert_eq!(sent[0], "NM_004985.5:c.35G>A");
    sent
}

#[test]
fn a_word_before_a_change_is_sent_only_if_it_is_a_gene() {
    for gap in [" ", ": ", ":", "; ", ", ", "/", " (", "\u{a0}"] {
        let lines: Vec<_> = BEFORE
            .iter()
            .map(|word| format!("{word}{gap}c.35G>A\t1"))
            .collect();
        table("cDNA\tn", &lines, &[]);
    }
    // One at a time, so that no other row makes a word suspicious.
    for word in BEFORE {
        table("cDNA\tn", &[format!("{word} c.35G>A\t1")], &[]);
    }
    assert_eq!(
        table("cDNA\tn", &["KRAS c.35G>A\t1".to_owned()], &[]).len(),
        2
    );
}

#[test]
fn the_same_words_stay_home_beside_a_gene() {
    let lines: Vec<_> = BEFORE
        .iter()
        .map(|word| format!("{word}: c.35G>A\t1"))
        .collect();
    assert_eq!(table("cDNA\tn", &lines, &["--on", "KRAS"]).len(), 2);
    let lines: Vec<_> = BEFORE
        .iter()
        .map(|word| format!("KRAS\t{word}: c.35G>A"))
        .collect();
    assert_eq!(table("Gene\tcDNA", &lines, &[]).len(), 2);
    // In columns of their own, also in ones that a gene, a transcript or a protein should be in.
    let lines: Vec<_> = BEFORE
        .iter()
        .map(|word| format!("{word}\tc.35G>A\t{word}"))
        .collect();
    for head in [
        "Patient\tcDNA\tDate of birth",
        "Gene\tcDNA\tn",
        "n\tcDNA\tTranscript",
        "n\tcDNA\tProtein",
        "Transcript\tcDNA\tGene",
    ] {
        table(head, &lines, &[]);
        table(head, &lines, &["--on", "KRAS"]);
    }
    table("Name\tcDNA\tn", &lines, &["--gene-column", "Name"]);
    table(
        "Name\tcDNA\tn",
        &lines,
        &["--transcript-column", "Name", "--protein-column", "n"],
    );
}

#[test]
fn what_stands_around_a_change_is_never_sent() {
    let lines: Vec<_> = AROUND.iter().map(|cell| format!("KRAS\t{cell}")).collect();
    table("Gene\tcDNA", &lines, &[]);
    table("Case\tcDNA", &lines, &["--on", "KRAS"]);
    table("Case\tcDNA", &lines, &["--on", "NM_004985.5"]);
    let lines: Vec<_> = AROUND
        .iter()
        .map(|cell| format!("KRAS\tc.35G>A\t{cell}"))
        .collect();
    table("Gene\tcDNA\tProtein", &lines, &[]);
}

#[test]
fn a_number_in_a_row_of_numbers_is_no_gene() {
    // C2, C3 and C5 are genes, and so are F8 and F9.
    let cells = |words: &[&str]| {
        words
            .iter()
            .map(|word| format!("{word} c.35G>A\t1"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        table("cDNA\tn", &cells(&["C1", "C2", "C3", "C4", "C5"]), &[]).len(),
        1
    );
}

#[test]
fn headings_and_the_name_of_the_file_stay_home() {
    let folder = std::env::temp_dir().join(format!("hgvs-SMITH-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (given, made) = (folder.join("MRN004417.csv"), folder.join("SMITH.csv"));
    let typed = "Gene,cDNA of MRN004417,SMITH c.35G>A\nKRAS,c.35G>A,1963-04-12\n";
    std::fs::write(&given, typed).unwrap();
    let args = [given.to_str().unwrap(), "-o", made.to_str().unwrap()];
    let (out, calls) = ask(agreeable, &args, b"");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(check("headings", &calls), ["KRAS c.35G>A"]);
    std::fs::remove_dir_all(folder).unwrap();
}

/// The same cells in a workbook. Its other sheet, its tabs, its hidden rows and the names of its
/// parts are about people too.
#[test]
fn a_workbook_sends_nothing_more_than_a_text() {
    let cells: Vec<String> = BEFORE
        .iter()
        .map(|word| format!("{word}: c.35G>A"))
        .chain(AROUND.iter().map(|cell| (*cell).to_owned()))
        .collect();
    let people = BEFORE.iter().chain(&BEFORE).chain(&BEFORE);
    let mut table = vec![vec!["Patient", "Gene", "cDNA", "Protein"]];
    for (cell, person) in cells.iter().zip(people.clone()) {
        table.push(vec![*person, "KRAS", cell, ""]);
        table.push(vec![*person, "", "c.35G>A", *person]);
    }
    let lines: Vec<&[&str]> = table.iter().map(Vec::as_slice).collect();
    let hidden = rows(&lines).replacen("<row r=\"4\"", "<row r=\"4\" hidden=\"1\"", 1);
    let notes: Vec<Vec<&str>> = people.map(|person| vec![*person, "KRAS c.35G>A"]).collect();
    let notes: Vec<&[&str]> = [&["Name", "cDNA"][..]]
        .into_iter()
        .chain(notes.iter().map(Vec::as_slice))
        .collect();
    let sheets = [
        ("SMITH 19630412", hidden.as_str()),
        ("MRN004417", &rows(&notes[..9])),
    ];
    let mut parts = parts(&sheets, "", "");
    parts.push(("docProps/SMITH.xml".to_owned(), b"<x>H18-4411</x>".to_vec()));
    let book = zipped(&parts);
    for args in [&["-"][..], &["-", "--sheet", "MRN004417", "--on", "KRAS"]] {
        let (out, calls) = ask(agreeable, args, &book);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(!check("a workbook", &calls).is_empty());
    }
}

#[test]
fn a_retry_and_a_failure_send_nothing_more() {
    let lines: Vec<_> = BEFORE
        .iter()
        .chain(&AROUND)
        .map(|cell| format!("{cell} c.35G>A\t1"))
        .collect();
    let typed = format!("cDNA\tn\nKRAS c.35G>A\t1\n{}\n", lines.join("\n"));
    let error = json!({"error": {"code": "service_unavailable", "message": "MRN004417 can't be asked", "details": {"input": "SMITH"}}}).to_string();
    for (fails, status, code) in [
        (1, 503, 0),
        (usize::MAX, 503, 4),
        (usize::MAX, 500, 4),
        (usize::MAX, 400, 2),
    ] {
        let count = AtomicUsize::new(0);
        let service = |call: &Call| {
            let is_early = call.path != "/info" && count.fetch_add(1, Ordering::Relaxed) < fails;
            if is_early {
                (
                    status,
                    error.clone(),
                    vec![("Retry-After".to_owned(), "0".to_owned())],
                )
            } else {
                agreeable(call)
            }
        };
        let (out, calls) = ask(service, &["--max-retries", "2", "-"], typed.as_bytes());
        assert!(
            code == 0 || out.status.code() != Some(0),
            "{status}: {}",
            text(&out.stderr)
        );
        let sent = check("retry", &calls);
        assert!(
            sent.len() > 1 || status == 400 || status == 500,
            "{status} wasn't tried again: {sent:?}"
        );
    }
}

#[test]
fn a_name_for_the_whole_table_has_to_be_one_too() {
    for name in BEFORE {
        let said = refused(&["--on", name, "-"], b"n\tcDNA\n1\tc.35G>A\n");
        assert!(said.contains("is no gene that we know"), "{name}: {said}");
    }
}

#[test]
fn a_gene_that_we_do_not_know_says_so_and_what_to_do() {
    let typed = b"Gene\tcDNA\nHER2\tc.35G>A\nKRAS\tc.35G>A\n";
    let (out, calls) = ask(agreeable, &["-"], typed);
    assert_eq!(check("HER2", &calls), ["KRAS c.35G>A"]);
    let found = super::rows(&out, '\t');
    assert_eq!(found[0]["hgvs_status"], "not_read");
    assert_eq!(
        found[0]["hgvs_note"],
        "'HER2' isn't an official gene name that we know, so it wasn't sent. Write the official one, which genenames.org finds, or a transcript such as NM_004333.6."
    );
    // An official name, an earlier one that the service still uses, and AR, which can also mean
    // autosomal recessive.
    let typed = b"Gene\tcDNA\nGBA1\tc.35G>A\nGBA\tc.35G>A\nAR\tc.35G>A\nC9orf72\tc.35G>A\n";
    let (out, _) = ask(agreeable, &["--dry-run", "-"], typed);
    let names: Vec<_> = text(&out.stdout)
        .lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "GBA1 c.35G>A",
            "GBA c.35G>A",
            "AR c.35G>A",
            "C9orf72 c.35G>A"
        ]
    );
}

/// The transcripts of the gene in these tests, as the service lists them.
static KRAS: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| RECORDED["genes"]["KRAS"].to_string());

#[test]
fn a_number_in_a_column_called_p_is_no_protein_change() {
    // P for person, and AA for anything.
    for head in ["P", "AA", "p", "Pt"] {
        for person in BESIDE {
            let lines = [format!("{person}\tc.35G>A")];
            let sent = table(&format!("{head}\tcDNA"), &lines, &["--on", "KRAS"]);
            assert_eq!(sent[1..], ["KRAS c.35G>A"], "{head}: {person}");
        }
        let typed = format!("{head}\tn\nF12M\t1\nF13P\t2\n");
        let said = refused(&["--on", "KRAS", "-"], typed.as_bytes());
        assert!(said.contains("--protein-column"), "{said}");
    }
}

#[test]
fn a_cell_that_was_not_read_to_its_end_is_never_ok() {
    let good = "NM_004985.5:c.35G>A p.Gly12Asp";
    for rest in ["SMITH", "MRN004417", "(H18-4411)", "4417", "; 19630412"] {
        let typed = format!("cDNA\tn\n{good} {rest}\t1\n{good} (het), exon2\t2\n");
        let (out, calls) = ask(agreeable, &["-"], typed.as_bytes());
        check(rest, &calls);
        let found = super::rows(&out, '\t');
        assert_eq!(found[0]["hgvs_status"], "check", "{rest}");
        assert!(
            found[0]["hgvs_note"].contains("wasn't read"),
            "{}",
            found[0]["hgvs_note"]
        );
        assert_eq!(found[1]["hgvs_status"], "ok", "{}", found[1]["hgvs_note"]);
    }
    let typed = "Transcript\tcDNA\tProtein\nNM_004985.5\tc.35G>A\tp.Gly12Asp SMITH\nNM_004985.5\tc.35G>A\tSMITH\nNM_004985.5\tc.35G>A\tsplicing\nNM_004985.5\tc.35G>A\tG12D\n";
    let (out, _) = ask(agreeable, &["-"], typed.as_bytes());
    let found = super::rows(&out, '\t');
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(status, ["check", "check", "ok", "ok"]);
}

/// Papers and reports on lung cancer write these with one letter for each amino acid.
#[test]
fn common_insertions_are_sent_as_papers_write_them() {
    let typed = "Gene\tProtein\nERBB2\tA775_G776insYVMA\nEGFR\tD770_N771insSVD\nEGFR\tV769_D770insASV\nEGFR\tH773_V774insNPH\n";
    let (out, _) = ask(agreeable, &["--dry-run", "-"], typed.as_bytes());
    let lines = text(&out.stdout).lines().skip(1);
    let names: Vec<_> = lines.map(|line| line.split('\t').nth(1).unwrap()).collect();
    assert_eq!(
        names,
        [
            "ERBB2 p.A775_G776insYVMA",
            "EGFR p.D770_N771insSVD",
            "EGFR p.V769_D770insASV",
            "EGFR p.H773_V774insNPH"
        ]
    );
}

#[test]
fn an_insertion_of_amino_acids_and_its_like_are_still_sent() {
    let cells = [
        ("p.D770_N771insG", "KRAS p.D770_N771insG"),
        ("p.D770_N771insSVD", "KRAS p.D770_N771insSVD"),
        ("p.A775_G776insYVMA", "KRAS p.A775_G776insYVMA"),
        ("p.V769_D770insASV", "KRAS p.V769_D770insASV"),
        ("p.(H773_V774insNPH)", "KRAS p.(H773_V774insNPH)"),
        ("p.L747_P753delinsVSH", "KRAS p.L747_P753delinsVSH"),
        ("p.D770_N773insSVD", ""),
        ("p.D770_N771insSVD-4417", ""),
        ("p.(Lys2_Met3insGlnSer)", "KRAS p.(Lys2_Met3insGlnSer)"),
        ("p.A767_V769dupASV", "KRAS p.A767_V769dup"),
        ("p.F508delF", "KRAS p.F508del"),
        ("p.Phe508delPhe", "KRAS p.Phe508del"),
        ("p.Ser1982ArgfsTer22", "KRAS p.Ser1982ArgfsTer22"),
        ("p.Ser1982Argfs*22", "KRAS p.Ser1982Argfs*22"),
        ("p.Asn357Term", "KRAS p.Asn357Ter"),
        ("c.35_37del3", "KRAS c.35_37del"),
        ("c.35\u{2192}", ""),
        ("c.35G\u{2192}A", "KRAS c.35G>A"),
        ("c.88\u{2013}2A>G", "KRAS c.88-2A>G"),
        ("c.35_36insTAT", "KRAS c.35_36insTAT"),
    ];
    let lines: String = cells
        .iter()
        .map(|(cell, _)| format!("KRAS\t{cell}\n"))
        .collect();
    let typed = format!("Gene\tcDNA\nKRAS\tc.35G>A\n{lines}");
    let (out, _) = ask(agreeable, &["--dry-run", "-"], typed.as_bytes());
    let shown = text(&out.stdout).lines().skip(2);
    for (line, (cell, name)) in shown.zip(cells) {
        assert_eq!(line.split('\t').nth(1), Some(name), "{cell}: {line}");
    }
}
