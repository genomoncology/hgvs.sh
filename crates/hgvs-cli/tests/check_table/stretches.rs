//! Changes on a chromosome without `g.` and genomic stretches written in one piece.

use super::{
    RECORDED, Reply, ask,
    book::{cells, rows as xlsx_rows, simple, text_of, unzipped},
    command, recording, refused, rows, sent, text,
};
use hgvs_loopback::{Call, serve};
use hgvs_sh::table::{Choices, Questions, Sheet, Use, Wish};
use serde_json::{Value, json};
use std::sync::LazyLock;

static NOTES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/notes/replies.json")).unwrap()
});

const CORE_ROWS: &[(&str, &str, &str, &str)] = &[
    (
        "BRAF",
        "chr7:140753336A>T",
        "chr7:g.140753336A>T",
        "NC_000007.14:g.140753336A>T",
    ),
    (
        "TP53",
        "chr17:7674220 C>T",
        "chr17:g.7674220C>T",
        "NC_000017.11:g.7674220C>T",
    ),
    (
        "BRAF",
        "NC_000007.14:140753336A>T",
        "NC_000007.14:g.140753336A>T",
        "NC_000007.14:g.140753336A>T",
    ),
    (
        "RHPN2",
        "chr19:33471512-33484890del",
        "chr19:g.33471512_33484890del",
        "NC_000019.10:g.33471512_33484890del",
    ),
    (
        "RHPN2",
        "chr19:33,471,512-33,484,890 del",
        "chr19:g.33471512_33484890del",
        "NC_000019.10:g.33471512_33484890del",
    ),
    (
        "RHPN2",
        "chr19:33471512\u{2013}33484890 deletion",
        "chr19:g.33471512_33484890del",
        "NC_000019.10:g.33471512_33484890del",
    ),
    (
        "RHPN2",
        "NC_000019.10:g.33471512-33484890del",
        "NC_000019.10:g.33471512_33484890del",
        "NC_000019.10:g.33471512_33484890del",
    ),
    (
        "",
        "chrM:3243A>G",
        "chrM:m.3243A>G",
        "NC_012920.1:m.3243A>G",
    ),
];

/// Real recorded replies where available, plus small made-up replies for stretches and forms that
/// aren't in the shared recordings. Panics if anything unexpected leaves the computer.
fn service(call: &Call) -> Reply {
    if call.path == "/info" {
        return (200, RECORDED["info"].to_string(), Vec::new());
    }
    let asked: Value = serde_json::from_str(&call.body).unwrap_or_default();
    let kind = recording(&call.path, &asked);
    let mut reply = RECORDED[kind].clone();
    let known = reply["results"].as_array().unwrap().clone();
    let assembly = asked["assembly"].as_str().unwrap_or("GRCh38");
    let answer = |name: &Value| {
        let key = name.as_str().unwrap();
        if let Some(row) = known.iter().find(|row| row["input"] == *name) {
            return row.clone();
        }
        if call.path == "/annotate" {
            return json!({
                "input": key,
                "status": "ok",
                "hgvs_g": key,
                "gnomad": {"status": "not_seen"},
            });
        }
        made_up(key, assembly, &known)
    };
    let variants = asked["variants"].as_array().unwrap().iter();
    reply["results"] = variants.map(answer).collect();
    (200, reply.to_string(), Vec::new())
}

fn made_up(key: &str, assembly: &str, known: &[Value]) -> Value {
    if key == "BRAF c.1799T>A" {
        let mut row = known
            .iter()
            .find(|row| row["input"] == "NM_004333.6:c.1799T>A")
            .unwrap()
            .clone();
        row["input"] = json!(key);
        row["read_as"]["chose_default_transcript"] = json!(true);
        return row;
    }
    if key == "chr17:g.7674220C>T" {
        let mut row = NOTES["search"][assembly]["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["input"] == "17:7674220 C>T")
            .unwrap()
            .clone();
        row["input"] = json!(key);
        if row["status"] == "ok" {
            row["read_as"]["name"] = json!("NC_000017.11:g.7674220C>T");
        }
        return row;
    }
    if matches!(key, "chrMT:m.3243A>G" | "NC_012920.1:m.3243A>G") {
        let mut row = known
            .iter()
            .find(|row| row["input"] == "chrM:m.3243A>G")
            .unwrap()
            .clone();
        row["input"] = json!(key);
        return row;
    }
    if matches!(
        key,
        "chr7:g.140753336A>T p.Val600Glu"
            | "chr7:g.140753335_140753336delinsAA"
            | "chr7:g.140753336delA"
            | "chr7:g.140753336_140753337insT"
    ) {
        let mut row = known
            .iter()
            .find(|row| row["input"] == "chr7:g.140753336A>T")
            .unwrap()
            .clone();
        row["input"] = json!(key);
        return row;
    }
    if let Some(op) = key
        .strip_prefix("chr19:g.33471512_33484890")
        .or_else(|| key.strip_prefix("NC_000019.10:g.33471512_33484890"))
        && matches!(op, "del" | "dup" | "inv")
    {
        let hgvs_g = format!("NC_000019.10:g.33471512_33484890{op}");
        return json!({
            "input": key,
            "status": "ok",
            "read_as": {
                "name": hgvs_g,
                "assembly": assembly,
                "assembly_from": "request",
                "chose_default_transcript": false,
            },
            "hgvs_g": hgvs_g,
            "address": format!("/variant/{assembly}-19-33471512-{op}"),
            "names": [{
                "canonical": true,
                "catalog": "refseq",
                "consequence": "deletion",
                "gene": "RHPN2",
                "hgvs_c": format!("NM_033103.5:c.1_100{op}"),
                "label": "mane_select",
                "so_terms": ["SO:0001572"],
                "strand": "-",
                "transcript": "NM_033103.5",
            }],
            "names_available": 1,
            "clinvar": {"status": "no_match"},
        });
    }
    if key == "BRCA2 c.68-69del" {
        return json!({
            "input": key,
            "status": "error",
            "error": {
                "code": "ambiguous_input",
                "message": "c.68-69del can be a range or one base in an intron. For the range write `c.68_69del`. For the base, name the transcript.",
            },
        });
    }
    panic!("unexpected variant sent to service: {key} on {assembly}");
}

/// Chromosome changes without `g.`, genomic stretches, and mitochondrial forms work end to end
/// and match hand-written `g.`/`m.` output.
#[test]
fn chromosome_changes_and_stretches_without_g_read_end_to_end() {
    let mut typed = String::from("Gene\tVariant\n");
    let mut hand = String::from("Gene\tVariant\n");
    for &(gene, short, with_g, _) in CORE_ROWS {
        typed.push_str(&format!("{gene}\t{short}\n"));
        hand.push_str(&format!("{gene}\t{with_g}\n"));
    }
    let (out, calls) = ask(service, &["-"], typed.as_bytes());
    let (out_hand, calls_hand) = ask(service, &["-"], hand.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(sent(&calls), sent(&calls_hand));
    assert_eq!(
        sent(&calls),
        [
            "chr7:g.140753336A>T",
            "chr17:g.7674220C>T",
            "chr19:g.33471512_33484890del",
            "chrM:m.3243A>G",
            "NC_000007.14:g.140753336A>T",
            "NC_000019.10:g.33471512_33484890del",
            "chr17:g.7674220C>T",
            "chr7:g.140753336A>T",
        ]
    );
    for ((row, row_hand), &(_, _, _, want_g)) in rows(&out, '\t')
        .iter()
        .zip(rows(&out_hand, '\t'))
        .zip(CORE_ROWS)
    {
        assert_eq!(row["hgvs_status"], "ok", "{row:?}");
        assert_eq!(row["hgvs_g"], want_g, "{row:?}");
        assert_eq!(row["hgvs_note"], row_hand["hgvs_note"], "{row:?}");
    }
}

const HANDWRITTEN_PAIRS: &[(&str, &str, &str)] = &[
    (
        "Variant\nChr19:33471512-33484890del\nCHR7:140753336A>T\n",
        "Variant\nchr19:g.33471512_33484890del\nchr7:g.140753336A>T\n",
        "chr19:g.33471512_33484890del",
    ),
    (
        "Gene\tg.HGVS\nBRAF\tchr7:140753336A>T\n",
        "Gene\tg.HGVS\nBRAF\tchr7:g.140753336A>T\n",
        "chr7:g.140753336A>T",
    ),
    (
        "variant\nchr7:140753336A>T\nchrM:3243A>G\nchrMT:3243A>G\nNC_012920.1:3243A>G\n",
        "variant\nchr7:g.140753336A>T\nchrM:m.3243A>G\nchrMT:m.3243A>G\nNC_012920.1:m.3243A>G\n",
        "chrM:m.3243A>G",
    ),
    // Two and three pieces apart by `; ` and `, `
    (
        "n\tVariant\n\
         1\tchr7:140753336A>T; chr17:7674220 C>T\n\
         2\tchr7:140753336A>T, chr19:33471512-33484890del\n\
         3\tchr7:140753336A>T; chr17:7674220C>T; chrM:3243A>G\n\
         4\tchr7:140753336A>T, chr17:7674220C>T, chr19:33,471,512-33,484,890 del\n",
        "n\tVariant\n\
         1\tchr7:g.140753336A>T; chr17:g.7674220C>T\n\
         2\tchr7:g.140753336A>T, chr19:g.33471512_33484890del\n\
         3\tchr7:g.140753336A>T; chr17:g.7674220C>T; chrM:m.3243A>G\n\
         4\tchr7:g.140753336A>T, chr17:g.7674220C>T, chr19:g.33471512_33484890del\n",
        "chr7:g.140753336A>T",
    ),
    // Surrounding context, parentheses, build notes, delins, delA, insT, special spaces, `Chromosome:` prefix
    (
        "n\tVariant\n\
         1\tchr7:140753336A>T (n.a.)\n\
         2\tchr7:140753336A>T (p.Val600Glu)\n\
         3\tBRAF chr7:140753336A>T\n\
         4\tchr7:140753336A>T het\n\
         5\t(chr7:140753336A>T)\n\
         6\tchr7:140453136A>T (hg19); chr7:140753336A>T (hg38)\n\
         7\tchr7:140753335_140753336delinsAA\n\
         8\tchr7:140753336delA\n\
         9\tchr7:140753336_140753337insT\n\
         10\tchr7:140753336\u{00a0}A>T\n\
         11\tchr7:14075\u{200b}3336A>T\n\
         12\tchr\u{200b}7:140753336\u{200b}A>T\n\
         13\tchr7:140,753,336 A>T\n\
         14\tChromosome: chr7:140753336A>T\n",
        "n\tVariant\n\
         1\tchr7:g.140753336A>T (n.a.)\n\
         2\tchr7:g.140753336A>T (p.Val600Glu)\n\
         3\tBRAF chr7:g.140753336A>T\n\
         4\tchr7:g.140753336A>T het\n\
         5\t(chr7:g.140753336A>T)\n\
         6\tchr7:g.140453136A>T (hg19); chr7:g.140753336A>T (hg38)\n\
         7\tchr7:g.140753335_140753336delinsAA\n\
         8\tchr7:g.140753336delA\n\
         9\tchr7:g.140753336_140753337insT\n\
         10\tchr7:g.140753336\u{00a0}A>T\n\
         11\tchr7:g.14075\u{200b}3336A>T\n\
         12\tchr\u{200b}7:g.140753336\u{200b}A>T\n\
         13\tchr7:g.140753336A>T\n\
         14\tChromosome: chr7:g.140753336A>T\n",
        "chr7:g.140753336A>T p.Val600Glu",
    ),
];

/// For every accepted cell, what is sent and answered equals what the same cell with `g.`/`m.`
/// written by hand sends and answers.
#[test]
fn every_accepted_form_matches_handwritten_g() {
    for &(without_g, with_g, must_send) in HANDWRITTEN_PAIRS {
        let (out_a, calls_a) = ask(service, &["-"], without_g.as_bytes());
        let (out_b, calls_b) = ask(service, &["-"], with_g.as_bytes());
        assert_eq!(out_a.status.code(), Some(0), "{}", text(&out_a.stderr));
        assert_eq!(out_b.status.code(), Some(0), "{}", text(&out_b.stderr));
        assert_eq!(sent(&calls_a), sent(&calls_b), "{without_g}");
        assert!(
            sent(&calls_a).iter().any(|s| s == must_send),
            "{must_send} not in {:?}",
            sent(&calls_a)
        );
        let sheet_a = Sheet::read(out_a.stdout, b'\t').unwrap();
        let sheet_b = Sheet::read(out_b.stdout, b'\t').unwrap();
        let start = sheet_a.row(0).len() - super::TABLE_HEADS.len();
        for r in 1..without_g.lines().count() {
            assert_eq!(
                &sheet_a.row(r)[start..start + 12],
                &sheet_b.row(r)[start..start + 12],
                "row {r} differed for {without_g}"
            );
        }
    }

    // Two and three pieces apart by a line break inside a quoted CSV cell.
    let newline_without = "n,Variant\n\
        1,chr7:140753336A>T\n\
        2,\"chr7:140753336A>T\nchr17:7674220 C>T\"\n\
        3,\"chr7:140753336A>T\nchr17:7674220C>T\nchrM:3243A>G\"\n";
    let newline_with = "n,Variant\n\
        1,chr7:g.140753336A>T\n\
        2,\"chr7:g.140753336A>T\nchr17:g.7674220C>T\"\n\
        3,\"chr7:g.140753336A>T\nchr17:g.7674220C>T\nchrM:m.3243A>G\"\n";
    let dir = std::env::temp_dir().join(format!("hgvs-newline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (out_file_a, out_file_b) = (dir.join("a.csv"), dir.join("b.csv"));
    let (out_a, calls_a) = ask(
        service,
        &["-", "-o", out_file_a.to_str().unwrap()],
        newline_without.as_bytes(),
    );
    let (out_b, calls_b) = ask(
        service,
        &["-", "-o", out_file_b.to_str().unwrap()],
        newline_with.as_bytes(),
    );
    assert_eq!(out_a.status.code(), Some(0), "{}", text(&out_a.stderr));
    assert_eq!(out_b.status.code(), Some(0), "{}", text(&out_b.stderr));
    assert_eq!(sent(&calls_a), sent(&calls_b));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every dash in `DASHES` plus `_`, `dup`/`duplication`, `inv`/`inversion`, build headings
/// `hg19`/`hg38`, and `--dna-column` match their hand-written `g.` equivalents.
#[test]
fn dashes_keywords_builds_and_dna_column_match_handwritten_g() {
    let dashes = ['-', '‐', '‑', '‒', '–', '—', '―', '−', '_'];
    let mut lines_a = vec!["Gene\tVariant".to_owned()];
    let mut lines_b = vec!["Gene\tVariant".to_owned()];
    for dash in dashes {
        lines_a.push(format!("RHPN2\tchr19:33471512{dash}33484890del"));
        lines_b.push("RHPN2\tchr19:g.33471512_33484890del".to_owned());
    }
    for (short, hand) in [
        (
            "chr19:33,471,512\u{2014}33,484,890 deletion",
            "chr19:g.33471512_33484890del",
        ),
        ("chr19:33471512-33484890dup", "chr19:g.33471512_33484890dup"),
        (
            "chr19:33471512-33484890 duplication",
            "chr19:g.33471512_33484890dup",
        ),
        ("chr19:33471512-33484890inv", "chr19:g.33471512_33484890inv"),
        (
            "chr19:33471512-33484890 inversion",
            "chr19:g.33471512_33484890inv",
        ),
        (
            "NC_000019.10:33471512-33484890del",
            "NC_000019.10:g.33471512_33484890del",
        ),
        ("chrX:32466573del", "chrX:g.32466573del"),
    ] {
        lines_a.push(format!("RHPN2\t{short}"));
        lines_b.push(format!("RHPN2\t{hand}"));
    }
    let dry_a = ask(
        service,
        &["--dry-run", "-"],
        format!("{}\n", lines_a.join("\n")).as_bytes(),
    );
    let dry_b = ask(
        service,
        &["--dry-run", "-"],
        format!("{}\n", lines_b.join("\n")).as_bytes(),
    );
    assert_eq!(dry_a.0.status.code(), Some(0), "{}", text(&dry_a.0.stderr));
    assert!(dry_a.1.is_empty());
    assert_eq!(text(&dry_a.0.stdout), text(&dry_b.0.stdout));

    let stretch_only = "Gene\tVariant\nRHPN2\tchr19:33471512-33484890del\n";
    let (out, _) = ask(service, &["-"], stretch_only.as_bytes());
    assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "check");
    let (out, _) = ask(
        service,
        &["--assembly", "GRCh38", "-"],
        stretch_only.as_bytes(),
    );
    assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "ok");

    let builds = "Gene\thg19\thg38\nDMD\tchrX:32466573del\tchrX:32448456del\n";
    let (out, calls) = ask(service, &["-"], builds.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        sent(&calls),
        ["chrX:g.32448456del", "NM_004006.3:c.3786del"]
    );
    assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "ok");
    assert!(refused(&["-"], b"Gene\tPosition (hg19)\nDMD\tchrX:32466573del\n").contains("GRCh37"));
    assert!(refused(&["-"], b"Gene\thg18\nDMD\tchrX:32466573del\n").contains("hg18"));
    assert!(
        refused(
            &["-"],
            b"hg19 variants\nGene\tVariant\nDMD\tchrX:32466573del\n"
        )
        .contains("GRCh37")
    );
    let (out, calls) = ask(
        service,
        &["--dna-column", "Place", "-"],
        b"Transcript\tcDNA\tPlace\nNM_004333.6\tc.1799T>A\tchr7:140753336A>T\n",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(sent(&calls).iter().any(|s| s == "chr7:g.140753336A>T"));
}

/// Non-variant text and close look-alikes leave nothing new: alone in a `Variant` column, in a
/// `Notes` column beside `Gene` and `Protein`, and mixed into a `Variant` column (default and
/// forced).
const TRAPS: &[&str] = &[
    "1:10000 N/A",
    "1:10000 = positive",
    "1:10000 dup",
    "chr7:140753336 T/N",
    "chr7:140753336 = normal",
    "del chr7:140753336 555123456",
    "del chr1:100000 20261230",
    "del chr1:100000:5551234",
    "del chr7:123,456,78",
    "chr7:1234,567del",
    "chr1:100000-chr2:200000del",
    "chr7:140753336",
    "chr7 (25 patients)",
    "7:30-8:15 del",
    "X-12345",
    "MRN 12:3456789 A>T",
    "617-555-1234",
    "chr19:33484890-33471512del",
    "(chr10:127371251-131978075)\u{d7}1",
    "arr[GRCh38] 7q11.23(73330452_74728172)x1",
    "7:140753336A>T",
    "del chr19:33471512-33484890",
    "NC_000007.14:140753335:A:T",
    "NC_000007:140753336A>T",
    "Smith: 140753336A>T",
    "Case7:140753336A>T",
    "chr44:140753336A>T",
    "chr7:140753336A>T_SMITH",
    "chr19:33471512-33484890 deletionSMITH",
    "chr7:14075\u{ad}3336A>T",
    "chr7:140753336A>T; chr7:140753336",
    "chr7:140753336A>T,SMITH",
];

#[test]
fn traps_leave_nothing_new_in_variant_or_notes() {
    for &trap in TRAPS {
        let alone = if trap.contains([',', ';']) {
            format!("Variant\n\"{trap}\"\n")
        } else {
            format!("Variant\n{trap}\n")
        };
        let (out, calls) = ask(service, &["-"], alone.as_bytes());
        assert_eq!(
            (out.status.code(), calls.len()),
            (Some(2), 0),
            "alone trap {trap:?} was not refused: {}",
            text(&out.stderr)
        );
    }

    let (out, calls) = ask(
        service,
        &["-"],
        b"Variant\nNC_000019.10:g.33484890-33471512del\n",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(sent(&calls).is_empty(), "{:?}", sent(&calls));
    assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "not_read");

    let mut notes = String::from("Gene\tProtein\tNotes\n");
    for &trap in TRAPS {
        notes.push_str(&format!("BRAF\tp.Val600Glu\t{trap}\n"));
    }
    let (out, calls) = ask(service, &["-"], notes.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(sent(&calls), ["BRAF p.Val600Glu"]);
    for call in &calls {
        for secret in [
            "555123456",
            "20261230",
            "5551234",
            "12345",
            "3456789",
            "617",
            "patients",
            "normal",
            "Smith",
            "SMITH",
        ] {
            assert!(!call.body.contains(secret), "{secret} in {}", call.body);
        }
    }

    let mut mixed = String::from("Gene\tVariant\nBRAF\tchr7:140753336A>T\n");
    for &trap in TRAPS {
        mixed.push_str(&format!("BRAF\t{trap}\n"));
    }
    for args in [&["-"][..], &["--dna-column", "Variant", "-"]] {
        let (out, calls) = ask(service, args, mixed.as_bytes());
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert_eq!(sent(&calls), ["chr7:g.140753336A>T", "chr7:g.140753336A>T"]);
        for (row, &trap) in rows(&out, '\t').iter().skip(1).zip(TRAPS) {
            assert_eq!(row["hgvs_status"], "not_read", "{trap}: {row:?}");
        }
    }

    let transcript = "Gene\tcDNA\n\
        BRCA2\tc.68-69del\n\
        BRCA2\tc.68+1-69+2del\n\
        BRCA2\tc.68\u{2014}69del\n\
        BRCA2\tc.68-69 deletion\n\
        BRCA2\tdel c.68-69\n";
    let (out, calls) = ask(service, &["-"], transcript.as_bytes());
    assert_eq!(sent(&calls), ["BRCA2 c.68-69del"]);
    for row in rows(&out, '\t') {
        assert_eq!(row["hgvs_status"], "not_read", "{row:?}");
    }
}

/// Transcript cells with parenthesised chromosome forms, transcript-m. cells, and multi-column
/// tables (stars, proteins, rs numbers, builds, headings with examples, and transposed tables)
/// keep their existing leading column, refusals, and output.
#[test]
fn existing_tables_and_cells_keep_their_output() {
    let (out, calls) = ask(
        service,
        &["-"],
        b"Variant\nNM_004333.6:c.1799T>A (chr7:140753336A>T)\n",
    );
    assert_eq!(sent(&calls), ["NM_004333.6:c.1799T>A"]);
    let found = rows(&out, '\t');
    assert_eq!(found[0]["hgvs_status"], "check", "{:?}", found[0]);
    assert!(found[0]["hgvs_note"].contains("'140753336A>T'"));

    let (out, calls) = ask(
        service,
        &["-"],
        b"Gene\tcDNA\nKRAS\tc. 35G>A (chr12:25245350C>T)\n",
    );
    assert_eq!(sent(&calls), ["KRAS c.35G>A"]);
    assert!(rows(&out, '\t')[0]["hgvs_note"].contains("'25245350C>T'"));

    let (out, calls) = ask(
        service,
        &["-"],
        b"Gene\tcDNA\nKRAS\tc.[34G>A];[35G>A] (chr12:25245351C>T)\n",
    );
    assert_eq!(sent(&calls), ["KRAS c.34G>A", "KRAS c.35G>A"]);
    assert_eq!(rows(&out, '\t')[0]["hgvs_status"], "check; check");

    let (out, calls) = ask(service, &["-"], b"Variant\nNM_004333.6:m.3243A>G\n");
    assert!(sent(&calls).is_empty(), "{:?}", sent(&calls));
    assert!(rows(&out, '\t')[0]["hgvs_note"].contains("A m. change needs its chromosome"));

    // Empty cDNA row beside g.-less Place stays empty (not misplaced `not_read`).
    let empty_row = "Gene\tcDNA\tPlace\n\
        BRAF\tc.1799T>A\tchr7:140753336A>T\n\
        KRAS\t\tchr12:25245351C>T\n";
    let (out, calls) = ask(service, &["-"], empty_row.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(sent(&calls), ["BRAF c.1799T>A"]);
    assert_eq!(rows(&out, '\t')[1]["hgvs_status"], "no_variant");
}

/// Rewritten cells never change column choice, refusals, or header detection when another column
/// already leads.
#[test]
fn leading_column_and_refusals_match_existing_behavior() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "Gene\tAllele\thg38\nCYP2C9\t*3\tchr10:94981296A>C\n",
            "Star name: 'Allele' (2).",
            "CYP2C9*3",
        ),
        (
            "Gene\tAllele\thg38\nCYP2C9\t*3\tchr10:g.94981296A>C\n",
            "DNA change: 'hg38' (3).",
            "chr10:g.94981296A>C",
        ),
        (
            "Gene\tAllele\tPlace\nCYP2C9\t*3\tchr10:94981296A>C\n",
            "Star name: 'Allele' (2).",
            "CYP2C9*3",
        ),
        (
            "Gene\tAllele\tPlace\nCYP2C9\t*3\tchr10:g.94981296A>C\n",
            "DNA change: 'Place' (3).",
            "chr10:g.94981296A>C",
        ),
        (
            "Gene\tAllele\tPlace\nCYP2C9\t*3\tchr10:g.94981296a>c\n",
            "DNA change: 'Place' (3).",
            "chr10:g.94981296a>c",
        ),
        (
            "Gene\tAllele\tPlace\nRHPN2\tCYP2C9*3\tNC_000019.10:g.33471512-33484890del\n",
            "DNA change: 'Place' (3).",
            "NC_000019.10:g.33471512_33484890del",
        ),
        (
            "Gene\tProtein\tPosition (hg19)\nBRAF\tp.Val600Glu\tchr7:140453136A>T\n",
            "Protein change: 'Protein' (2).",
            "BRAF p.Val600Glu",
        ),
        (
            "Gene\tProtein\tPlace\nBRAF\tp.Val600Glu\tchr7:140753336A>T\n",
            "Protein change: 'Protein' (2).",
            "BRAF p.Val600Glu",
        ),
        (
            "rsID\tPosition (hg19)\nrs113488022\tchr7:140453136A>T\n",
            "rs number: 'rsID' (1).",
            "rs113488022",
        ),
        (
            "Gene\tAllele\thg18\thg19\thg38\n\
             CYP2C9\t*3\tchr10:96731043A>C\tchr10:96741053A>C\tchr10:94981296A>C\n",
            "Star name: 'Allele' (2).",
            "CYP2C9*3",
        ),
        (
            "Gene\tVariant (e.g. chr7:140753336A>T)\nBRAF\tNM_004333.6:c.1799T>A\n",
            "DNA change: 'Variant (e.g. chr7:140753336A>T)' (2).",
            "NM_004333.6:c.1799T>A",
        ),
        (
            "Gene\tcDNA\thg19\thg38\n\
             BRAF\tc.1799T>A\tchr7:140453136A>T\tchr7:140753336A>T\n",
            "DNA change: 'cDNA' (2).",
            "BRAF c.1799T>A",
        ),
        (
            "Gene\tcDNA\thg19\thg38\n\
             BRAF\tc.1799T>A\tchr7:140453136A>T\tchr7:140753336A>T\n\
             KRAS\tc.34G>A\tchr12:25398285C>T\tchr12:25245351C>T\n",
            "DNA change: 'cDNA' (2).",
            "KRAS c.34G>A",
        ),
    ];
    for &(table, want_col, want_name) in cases {
        let (out, calls) = ask(service, &["--dry-run", "-"], table.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{table}: {}", text(&out.stderr));
        assert!(calls.is_empty());
        assert!(
            text(&out.stderr).contains(want_col),
            "{table}: stderr was {}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stdout).contains(want_name),
            "{table}: stdout was {}",
            text(&out.stdout)
        );
    }

    // `Gene, A, B, C` with a `c.` and two explicit `g.` columns stays refused as side by side,
    // and a short `Place` beside them is not counted in that refusal.
    let side = "Gene\tA\tB\tC\tPlace\n\
        KRAS\tc.34G>A\tchr7:g.140753336A>T\tchr17:g.7674220C>T\tchr10:94981296A>C\n";
    assert!(refused(&["-"], side.as_bytes()).contains("3 DNA changes side by side"));

    // A non-empty refusal such as star-name pairs stays refused beside a short `Place` column.
    let pair = "Gene\tAllele\tPlace\nCYP2C9\t*1/*3\tchr10:94981296A>C\n";
    assert!(refused(&["-"], pair.as_bytes()).contains("star-name pairs"));
}

fn leading(tsv: &str) -> Result<(usize, Vec<(Use, usize)>), String> {
    let sheet = Sheet::read(tsv.as_bytes().to_vec(), b'\t').unwrap();
    let questions = Questions::read(&sheet, &Choices::Whole(Wish::default()), "GRCh38");
    if let Some(r) = questions.refusal() {
        return Err(r.message);
    }
    let table = questions.tables(&sheet).next().unwrap();
    let cols = table
        .columns
        .iter()
        .filter(|(u, _, _)| matches!(u, Use::Dna | Use::Protein | Use::Rs | Use::Star))
        .map(|(u, _, n)| (*u, *n))
        .collect();
    Ok((table.header_row, cols))
}

const SMALL_HEADINGS: &[&str] = &[
    "Gene",
    "Variant",
    "g.HGVS",
    "cDNA",
    "Protein",
    "Allele",
    "rsID",
    "Position (hg19)",
    "hg38",
    "Place",
    "A",
    "Notes",
];

const SMALL_POOLS: &[(&[&str], bool)] = &[
    (&["BRAF", "CYP2C9", "KRAS"], false),
    (&["CYP2C9*3", "*3", "DPYD*2A"], false),
    (&["p.Val600Glu", "p.Gly12Asp", "p.Arg175His"], false),
    (&["rs113488022", "rs1057910", "rs121913529"], false),
    (
        &["DeltaF508", "BRAF gene region rs113488022", "FactorVLeiden"],
        false,
    ),
    (&["c.1799T>A", "NM_004333.6:c.1799T>A", "c.34G>A"], false),
    (
        &[
            "chr7:g.140753336A>T",
            "chr10:g.94981296A>C",
            "NC_000007.14:g.140753336A>T",
        ],
        false,
    ),
    (
        &[
            "chr7:140753336A>T",
            "chrM:3243A>G",
            "chr19:33471512-33484890del",
        ],
        true,
    ),
];

/// 300 small tables (1–4 columns, 1–3 rows) out of star names, proteins, rs numbers, whole names,
/// `c.`, and `g.` with and without `g.`, under 12 headings: replacing every short cell with a word
/// that means nothing keeps the same leading column, unless none led without it.
#[test]
fn three_hundred_small_tables_keep_the_same_leading_column() {
    let mut state: u64 = 0x1234_5678_9abc_def0;
    let mut next = || -> usize {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        usize::try_from(state >> 33).unwrap()
    };

    // Several columns of star names are never read, so a short cell can lead beside them.
    let has_none = |refusal: &str| {
        refusal.contains("no column with DNA or protein changes")
            || refusal.contains("hold star names. They can be a person's two copies of a gene")
    };
    let (mut kept, mut newly_read) = (0_usize, 0_usize);
    for case in 0..300 {
        let ncols = 1 + next() % 4;
        let nrows = 1 + next() % 3;
        let mut heads = Vec::with_capacity(ncols);
        let mut kinds = Vec::with_capacity(ncols);
        for _ in 0..ncols {
            heads.push(SMALL_HEADINGS[next() % SMALL_HEADINGS.len()]);
            kinds.push(next() % SMALL_POOLS.len());
        }
        // Ensure at least one short column so every case exercises the rule.
        let short_col = next() % ncols;
        kinds[short_col] = SMALL_POOLS.len() - 1;

        let (mut with_short, mut dummy) = (
            format!("{}\n", heads.join("\t")),
            format!("{}\n", heads.join("\t")),
        );
        for r in 0..nrows {
            let (mut row_s, mut row_d) = (Vec::with_capacity(ncols), Vec::with_capacity(ncols));
            for &kind in &kinds {
                let (items, is_short) = SMALL_POOLS[kind];
                let cell = items[(r + next()) % items.len()];
                row_s.push(cell);
                row_d.push(if is_short { "other" } else { cell });
            }
            with_short.push_str(&format!("{}\n", row_s.join("\t")));
            dummy.push_str(&format!("{}\n", row_d.join("\t")));
        }

        let got_short = leading(&with_short);
        let got_dummy = leading(&dummy);
        match (&got_dummy, &got_short) {
            (Ok(d), Ok(s)) => {
                assert_eq!(s, d, "case {case} flipped leading column:\n{with_short}");
                kept += 1;
            }
            (Ok(d), Err(e)) => {
                panic!("case {case} broke readable table ({d:?} -> {e}):\n{with_short}")
            }
            (Err(e), Ok(s)) => {
                assert!(
                    has_none(e),
                    "case {case} overrode non-empty refusal ({e} -> {s:?}):\n{with_short}"
                );
                newly_read += 1;
            }
            (Err(d), Err(s)) if !has_none(d) => {
                assert_eq!(s, d, "case {case} changed refusal:\n{with_short}");
            }
            (Err(_), Err(_)) => {}
        }
    }
    assert!(
        kept > 100 && newly_read > 20,
        "expected both kept ({kept}) and newly read ({newly_read}) tables among 300"
    );
}

/// Generated test: 2,000 cells of random text around a piece; the name that's sent never holds a
/// digit or letter from outside the piece.
#[test]
fn generated_random_text_around_a_piece_never_leaks_outside_signs() {
    let pieces: &[(&str, &str)] = &[
        ("chr7:140753336A>T", "chr7:g.140753336A>T"),
        ("chr17:7674220 C>T", "chr17:g.7674220C>T"),
        ("NC_000007.14:140753336A>T", "NC_000007.14:g.140753336A>T"),
        ("chr19:33471512-33484890del", "chr19:g.33471512_33484890del"),
        (
            "chr19:33,471,512-33,484,890 del",
            "chr19:g.33471512_33484890del",
        ),
        (
            "chr19:33471512\u{2013}33484890 deletion",
            "chr19:g.33471512_33484890del",
        ),
        (
            "NC_000019.10:g.33471512-33484890del",
            "NC_000019.10:g.33471512_33484890del",
        ),
        ("chrM:3243A>G", "chrM:m.3243A>G"),
        (
            "chr7:140753335_140753336delinsAA",
            "chr7:g.140753335_140753336delinsAA",
        ),
        ("chr7:140753336delA", "chr7:g.140753336delA"),
        (
            "chr7:140753336_140753337insT",
            "chr7:g.140753336_140753337insT",
        ),
    ];
    let left_seps = ["", " ", "(", "; ", ", ", "-", "_", ":", "/", "Q", "9"];
    let right_seps = ["", " ", ")", ";", ", ", "-", "_", ":", "/", "Z", "8", ","];
    let words = [
        "Smith",
        "MRN987654",
        "555-1234",
        "20261230",
        "del",
        "dup",
        "inv",
        "T/N",
        "= normal",
        "het",
        "VUS",
        "QZXJK",
        "888999",
        "chr2:999:888",
        "1:10000",
        "(n.a.)",
        "patient42",
        "617-555-1234",
    ];
    let mut state: u64 = 0x5eed_c0de_cafe_babe;
    let mut next = || -> usize {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        usize::try_from(state >> 33).unwrap()
    };

    let mut tsv = String::from("Variant\n");
    let mut expected = Vec::with_capacity(2000);
    for _ in 0..2000 {
        let (piece, want) = pieces[next() % pieces.len()];
        let mut left = String::new();
        for _ in 0..(next() % 3) {
            left.push_str(words[next() % words.len()]);
            left.push(' ');
        }
        left.push_str(left_seps[next() % left_seps.len()]);
        let mut right = String::from(right_seps[next() % right_seps.len()]);
        for _ in 0..(next() % 3) {
            right.push(' ');
            right.push_str(words[next() % words.len()]);
        }
        let cell = format!("{left}{piece}{right}").replace(['\t', '\n', '\r'], " ");
        tsv.push_str(&cell);
        tsv.push('\n');
        expected.push((cell, want));
    }

    let (out, calls) = ask(service, &["--dry-run", "-"], tsv.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(calls.is_empty());

    let (mut matched_rows, mut rejected_rows) = (0_usize, 0_usize);
    for line in text(&out.stdout).lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let row_num: usize = cols[0].parse().unwrap();
        let name = cols[1];
        if name.is_empty() {
            rejected_rows += 1;
            continue;
        }
        let (cell, want) = &expected[row_num - 2];
        assert_eq!(
            name, *want,
            "row {row_num} ({cell:?}) sent {name:?}, expected only {want:?}"
        );
        matched_rows += 1;
    }
    assert!(
        matched_rows > 200 && rejected_rows > 200,
        "expected both rewritten and rejected cells among 2,000, got {matched_rows} sent / {rejected_rows} rejected"
    );
}

/// Chromosome changes without `g.` and genomic stretches work identically in CSV, Excel (.xlsx),
/// and JSON Lines (.jsonl).
#[test]
fn chromosome_changes_and_stretches_work_in_csv_excel_and_jsonl() {
    let dir = std::env::temp_dir().join(format!("hgvs-stretches-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let mut csv = String::from("Gene,Variant\n");
    for &(gene, variant, _, _) in CORE_ROWS {
        if variant.contains(',') {
            csv.push_str(&format!("{gene},\"{variant}\"\n"));
        } else {
            csv.push_str(&format!("{gene},{variant}\n"));
        }
    }
    let (out, _) = ask(service, &["-"], csv.as_bytes());
    assert_eq!(out.status.code(), Some(0), "csv: {}", text(&out.stderr));
    let sheet = Sheet::read(out.stdout, b',').unwrap();
    for (i, &(_, _, _, want_g)) in CORE_ROWS.iter().enumerate() {
        let row = sheet.row(i + 1);
        assert_eq!(row[2], "ok", "csv row {i}: {row:?}");
        assert_eq!(row[8], want_g, "csv row {i}: {row:?}");
    }

    check_excel_and_jsonl(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

fn check_excel_and_jsonl(dir: &std::path::Path) {
    let mut table_rows: Vec<[&str; 2]> = vec![["Gene", "Variant"]];
    for &(gene, variant, _, _) in CORE_ROWS {
        table_rows.push([gene, variant]);
    }
    let slices: Vec<&[&str]> = table_rows.iter().map(|r| r.as_slice()).collect();
    let xlsx_in = dir.join("in.xlsx");
    let xlsx_out = dir.join("out.xlsx");
    std::fs::write(&xlsx_in, simple(&xlsx_rows(&slices))).unwrap();
    let (out, _) = ask(
        service,
        &[xlsx_in.to_str().unwrap(), "-o", xlsx_out.to_str().unwrap()],
        b"",
    );
    assert_eq!(out.status.code(), Some(0), "xlsx: {}", text(&out.stderr));
    let parts = unzipped(&std::fs::read(&xlsx_out).unwrap());
    let map: std::collections::BTreeMap<_, _> = cells(&text_of(&parts, "xl/worksheets/sheet1.xml"))
        .into_iter()
        .map(|(at, _, val)| (at, val.replace("&gt;", ">")))
        .collect();
    for (i, &(_, _, _, want_g)) in CORE_ROWS.iter().enumerate() {
        let r = i + 2;
        assert_eq!(map.get(&format!("C{r}")).map(String::as_str), Some("ok"));
        assert_eq!(map.get(&format!("I{r}")).map(String::as_str), Some(want_g));
    }

    let jsonl_in = dir.join("in.jsonl");
    let mut jsonl = String::new();
    for &(gene, variant, _, _) in CORE_ROWS {
        jsonl.push_str(&json!({"Gene": gene, "Variant": variant}).to_string());
        jsonl.push('\n');
    }
    std::fs::write(&jsonl_in, &jsonl).unwrap();
    let (out, _) = serve(service, |url| {
        command()
            .args(["--url", url, "table"])
            .arg(&jsonl_in)
            .output()
    })
    .unwrap();
    assert_eq!(out.status.code(), Some(0), "jsonl: {}", text(&out.stderr));
    let lines: Vec<Value> = text(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), CORE_ROWS.len());
    for (i, (row, &(_, _, _, want_g))) in lines.iter().zip(CORE_ROWS).enumerate() {
        assert_eq!(row["hgvs_status"], "ok", "jsonl row {i}: {row}");
        assert_eq!(row["hgvs_g"], want_g, "jsonl row {i}: {row}");
    }
}
