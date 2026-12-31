//! Several columns of star names can be both copies of a person's gene, so nothing of them is sent.
//! Each request that leaves is recorded whole.

use super::super::elsewhere::ask;
use super::files::{by_name, serve_rows};
use crate::check_table::book;

/// What the command writes, its status and the names that it sent. No request holds a star
/// but that of `c.*76A>G`.
fn recorded(args: &[&str], typed: &str) -> (Option<i32>, String, String, Vec<String>) {
    let service = serve_rows(true, |part, name| {
        if part == "search" {
            return by_name(name);
        }
        serde_json::json!({"status": "ok", "hgvs_g": name, "gnomad": {"status": "not_seen"}})
    });
    let args = [&["table"], args, &["--assembly", "GRCh38"]].concat();
    let (out, calls) = ask(service, &args, typed);
    let mut names = Vec::new();
    for call in &calls {
        assert!(
            !call.body.replace("c.*76A>G", "").contains('*') && !call.path.contains('*'),
            "{args:?} {typed:?}: {call:?}"
        );
        if call.path == "/search" {
            let asked: serde_json::Value = serde_json::from_str(&call.body).unwrap();
            let asked = asked["variants"].as_array().unwrap();
            names.extend(asked.iter().map(|name| name.as_str().unwrap().to_owned()));
        }
    }
    let [out_text, told] = [out.stdout, out.stderr].map(|text| String::from_utf8(text).unwrap());
    (out.status.code(), out_text, told, names)
}

fn assert_refused(args: &[&str], typed: &str, columns: &str) {
    let (code, _, told, names) = recorded(args, typed);
    assert_eq!(code, Some(2), "{args:?} {typed:?}: {told}");
    assert!(names.is_empty(), "{names:?}");
    let sentence = format!(
        "Columns {columns} hold star names. They can be a person's two copies of a gene, so nothing was sent. If each row is about one star name, keep one of the columns."
    );
    assert!(told.contains(&sentence), "{args:?} {typed:?}: {told}");
}

/// The cells of the tables below, in rows.
const ROWS: [[[&str; 3]; 3]; 4] = [
    [
        ["CYP2C9", "*2", "*3"],
        ["CYP2C19", "*2", "*17"],
        ["TPMT", "*1", "*3A"],
    ],
    [
        ["CYP2C9", "*1", "*3"],
        ["CYP2C19", "*1", "*1"],
        ["TPMT", "*3A", "*1"],
    ],
    [
        ["CYP2C9", "*2", ""],
        ["CYP2C19", "*2", "*1"],
        ["TPMT", "*3C", ""],
    ],
    [
        ["x", "CYP2C9*2", "CYP2C9*3"],
        ["y", "CYP2C19*1", "CYP2C19*2"],
        ["z", "TPMT*1", "TPMT*1"],
    ],
];

/// `*2` beside `*2/*3` is half of the pair that stays here.
#[test]
fn a_star_name_beside_a_column_of_pairs_stays_here() {
    for typed in [
        "Gene\tStar\tGenotype\nCYP2C9\t*2\t*2/*3\nCYP2C19\t*2\t*1/*2\n",
        "Gene\tStar\tDiplotype\nCYP2C9\t*2\t*1/*2\nTPMT\t*3A\t\n",
        "Star\tPair\nCYP2C9*2\tCYP2C9*2/*3\n",
    ] {
        let (code, _, told, names) = recorded(&["-"], typed);
        assert_eq!((code, names), (Some(2), vec![]), "{typed:?}: {told}");
        assert!(told.contains("so nothing was sent"), "{told}");
    }
    let typed = "Gene\tStar\tGenotype\trsID\nCYP2C9\t*2\t*2/*3\trs1799853\n";
    assert_eq!(recorded(&["-"], typed).3, ["rs1799853"]);
}

#[test]
fn nothing_of_two_star_columns_is_sent_in_any_format() {
    let folder = std::env::temp_dir().join(format!("hgvs-two-stars-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for [first, second] in [
        ["Allele 1", "Allele 2"],
        ["Allele1", "Allele2"],
        ["Maternal", "Paternal"],
        ["Haplotype 1", "Haplotype 2"],
        ["Allele", "Allele"],
        ["Variant", "Other"],
        ["Star name", "Old star name"],
        ["X", "Y"],
    ] {
        let columns = format!("'{first}' (2) and '{second}' (3)");
        for rows in ROWS {
            for (ending, delimiter) in [("tsv", "\t"), ("csv", ",")] {
                let lines = [["Gene", first, second]].into_iter().chain(rows);
                let typed: String = lines.map(|cells| cells.join(delimiter) + "\n").collect();
                assert_refused(&["-"], &typed, &columns);
                let path = folder.join(format!("pairs.{ending}"));
                std::fs::write(&path, typed).unwrap();
                assert_refused(&[path.to_str().unwrap()], "", &columns);
            }
            if first != second {
                let line = |[gene, one, two]: [&str; 3]| {
                    format!(
                        "{{\"Gene\":\"{gene}\",\"{first}\":\"{one}\",\"{second}\":\"{two}\"}}\n"
                    )
                };
                let path = folder.join("pairs.jsonl");
                std::fs::write(&path, rows.map(line).concat()).unwrap();
                assert_refused(&[path.to_str().unwrap()], "", &columns);
            }
            let heads = ["Gene", first, second];
            let cells: Vec<&[&str]> = std::iter::once(heads.as_slice())
                .chain(rows.iter().map(<[_; 3]>::as_slice))
                .collect();
            let about = book::rows(&[&["About"], &["Alleles of the group"]]);
            let sheets = [("About", &*about), ("Pairs", &*book::rows(&cells))];
            let path = folder.join("pairs.xlsx");
            std::fs::write(&path, book::zipped(&book::parts(&sheets, "", ""))).unwrap();
            let out = folder.join("out.xlsx");
            let args = [path.to_str().unwrap(), "-o", out.to_str().unwrap()];
            assert_refused(&args, "", &columns);
        }
    }
    let _ = std::fs::remove_dir_all(&folder);

    // Without usable headings, and with a gene column that a person names.
    let bare = "CYP2C9\t*2\t*3\nTPMT\t*1\t*3A\n";
    assert_eq!(recorded(&["-"], bare).0, Some(2));
    assert_eq!(recorded(&["-"], "CYP2C9*2\tCYP2C9*3\n").0, Some(2));
    assert_refused(&["-"], "Gene\t\t\nCYP2C9\t*2\t*3\n", "'' (2) and '' (3)");
    let target = format!("Target\tAllele 1\tAllele 2\n{bare}");
    let columns = "'Allele 1' (2) and 'Allele 2' (3)";
    assert_refused(&["-", "--gene-column", "Target"], &target, columns);
    let headed = target.replace("Target", "Gene");
    assert_refused(&["-", "--header-row", "1"], &headed, columns);
    assert_refused(
        &["-"],
        "Allele 1\tAllele 2\nCYP2C9*2\t*3\n",
        "'Allele 1' (1) and 'Allele 2' (2)",
    );
}

/// The second copy is often written in a form that we don't read. Then the first is still half of a
/// person's genotype.
#[test]
fn a_star_name_beside_a_form_that_we_do_not_read_stays_here() {
    for form in [
        "*1xN",
        "*2x2",
        "*2X2",
        "*2×2",
        "*1x≥3",
        "*4.001",
        "*1dup",
        "*36+*10",
        "*36 + *10",
        "*36+*10/*4",
        "*4, *5",
        "(*1)",
        "*57:01",
    ] {
        for gene in ["", "CYP2D6"] {
            if form.starts_with('(') && !gene.is_empty() {
                continue;
            }
            let second = format!("{gene}{form}");
            for typed in [
                format!("Gene\tAllele 1\tAllele 2\nCYP2D6\t*4\t\"{second}\"\n"),
                format!("Gene\tAllele 1\tAllele 2\nCYP2D6\tCYP2D6*4\t\"{second}\"\n"),
                format!("Gene\tMaternal\tPaternal\nTPMT\t*3A\t\nCYP2D6\t*4\t\"{second}\"\n"),
                format!("Gene\tX\tY\nCYP2D6\t\"{second}\"\t*4\n"),
            ] {
                let heads: Vec<_> = typed.lines().next().unwrap().split('\t').collect();
                let columns = format!("'{}' (2) and '{}' (3)", heads[1], heads[2]);
                assert_refused(&["-"], &typed, &columns);
            }
            let typed = format!("Allele 1\tAllele 2\nCYP2D6*4\t\"{second}\"\n");
            assert_refused(&["-"], &typed, "'Allele 1' (1) and 'Allele 2' (2)");
            // Among the DNA changes, a star name is one of the two as well.
            let typed =
                format!("Gene\tVariant\tAllele\nCYP2D6\tc.100C>T\t\nCYP2D6\t*4\t\"{second}\"\n");
            assert_eq!(recorded(&["-"], &typed).3, ["CYP2D6 c.100C>T"], "{typed:?}");
        }
    }
}

/// Everything that is asked for, also with a star.
fn sent_bodies(typed: &str) -> String {
    let service = serve_rows(true, |_, name| by_name(name));
    let args = ["table", "-", "--assembly", "GRCh38"];
    let (_, calls) = ask(service, &args, typed);
    calls.iter().map(|call| call.body.as_str()).collect()
}

/// Changes of the protein and of the end of a transcript, footnotes and words aren't star names.
#[test]
fn a_star_name_beside_what_only_looks_like_one_is_still_read() {
    for (heading, cell) in [
        ("Protein", "*143Q"),
        ("Protein", "*143Gln"),
        ("Protein", "*143GlnextTer17"),
        ("Protein", "R196*"),
        ("AA change", "*143Qext"),
        ("Note", "*"),
        ("Note", "**"),
        ("Note", "*76A>G"),
        ("Note", "*see below"),
        ("Note", "wt"),
    ] {
        let typed = format!("Gene\tStar\t{heading}\nCYP2D6\t*4\t{cell}\n");
        assert!(sent_bodies(&typed).contains("CYP2D6*4"), "{typed}");
    }
    // The only column of star names is read, however many of its cells are in other forms.
    let only = "Gene\tStar\nCYP2D6\t*4\nCYP2D6\t*1xN\nCYP2D6\t*36+*10\n";
    assert!(sent_bodies(only).contains("CYP2D6*4"));

    // Another column leads as before, and nothing more is said about the one with star names.
    for (cell, note) in [
        ("c.*76A>G", "*4"),
        ("c.76A>G", "*"),
        ("c.76A>G", "**"),
        ("c.76A>G", "*1"),
    ] {
        let typed = format!(
            "Gene\tcDNA\tNote\nCYP2D6\t{cell}\t{note}\nCYP2D6\tc.78A>G\t\nCYP2D6\t*76del\t\n"
        );
        let (_, _, told, names) = recorded(&["-"], &typed);
        assert_eq!(names, [format!("CYP2D6 {cell}"), "CYP2D6 c.78A>G".into()]);
        assert!(!told.contains("wasn't looked up"), "{typed}: {told}");
    }
}

/// What else names a change is asked for as before, and the star names are named as left out.
#[test]
fn another_column_leads_beside_two_star_columns() {
    let place = "NC_000010.11:g.94942290C>T";
    for (heads, cells, sent) in [
        ("cDNA", "c.430C>T", "CYP2C9 c.430C>T"),
        ("Protein", "p.Arg144Cys", "CYP2C9 p.Arg144Cys"),
        ("rsID", "rs1799853", "rs1799853"),
        ("Variant", place, place),
        (
            "Chr\tPos\tRef\tAlt",
            "10\t94942290\tC\tT",
            "10-94942290-C-T",
        ),
    ] {
        let typed = format!("Gene\tAllele 1\tAllele 2\t{heads}\nCYP2C9\t*2\t*1\t{cells}\n");
        let (code, _, told, names) = recorded(&["-"], &typed);
        assert_eq!(code, Some(0), "{typed:?}: {told}");
        assert_eq!(names[0], sent, "{typed:?}");
        for column in ["'Allele 1' (2)", "'Allele 2' (3)"] {
            let line = format!("{column} wasn't looked up or compared.");
            assert!(told.contains(&line), "{typed:?}: {told}");
        }
    }

    // A star name among the DNA changes is one of the two as well.
    let typed =
        "Gene\tVariant\tAllele\nCYP2C9\tc.430C>T\t*1\nCYP2C9\t*2\t*3\nCYP2C9\tCYP2C9*2\t*1\n";
    for args in [&["-"][..], &["-", "--on", "CYP2C9"]] {
        let (_, out, _, names) = recorded(args, typed);
        assert_eq!(names, ["CYP2C9 c.430C>T"]);
        assert_eq!(
            out.matches("two copies of a gene, so this one wasn't sent")
                .count(),
            2,
            "{out}"
        );
    }
    let (_, _, _, names) = recorded(
        &["-", "--on", "CYP2C9"],
        "Variant\tAllele\nc.430C>T\t*1\n*2\t*3\n",
    );
    assert_eq!(names, ["CYP2C9 c.430C>T"]);
}

/// Each section of a sheet is looked at, also one that is read with the columns of the one above.
#[test]
fn a_lower_section_keeps_its_two_star_columns_too() {
    let changes = "Gene\tVariant\nCYP2C9\tc.430C>T\n";
    for lower in [
        "Gene\tVariant 1\tVariant 2\nCYP2C9\t*2\t*3\nTPMT\t*1\t*3A\n",
        "Gene\tAllele 1\tAllele 2\nCYP2C9\t*2\t*3\n",
        "Gene\tAllele 1\tAllele 2\tVariant\nCYP2C9\t*2\t*3\tc.430C>T\n",
        "Gene\tAllele 1\tAllele 2\trsID\tProtein\nCYP2C9\t*2\t*3\trs1799853\t\n",
    ] {
        for typed in [format!("{changes}{lower}"), format!("{lower}{changes}")] {
            let (code, _, told, _) = recorded(&["-"], &typed);
            assert!(code.is_some(), "{told}");
        }
    }
    // The section with one column of star names is still read.
    let above = "Gene\tVariant\nCYP2C9\tCYP2C9*2\n";
    let lower = "Gene\tVariant 1\tVariant 2\nCYP2C9\t*3\t*5\n";
    let bodies = sent_bodies(&format!("{above}{lower}"));
    assert!(bodies.contains("CYP2C9*2"), "{bodies}");
    assert!(!bodies.contains("*3") && !bodies.contains("*5"), "{bodies}");
}
