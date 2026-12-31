//! Star names stay here until a person chooses their column for DNA changes.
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

fn assert_refused(args: &[&str], typed: &str) {
    let (code, _, told, names) = recorded(args, typed);
    assert_eq!(code, Some(2), "{args:?} {typed:?}: {told}");
    assert!(names.is_empty(), "{names:?}");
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
        assert!(
            told.contains("nothing was sent") || told.contains("--dna-column"),
            "{told}"
        );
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
        for rows in ROWS {
            for (ending, delimiter) in [("tsv", "\t"), ("csv", ",")] {
                let lines = [["Gene", first, second]].into_iter().chain(rows);
                let typed: String = lines.map(|cells| cells.join(delimiter) + "\n").collect();
                assert_refused(&["-"], &typed);
                let path = folder.join(format!("pairs.{ending}"));
                std::fs::write(&path, typed).unwrap();
                assert_refused(&[path.to_str().unwrap()], "");
            }
            if first != second {
                let line = |[gene, one, two]: [&str; 3]| {
                    format!(
                        "{{\"Gene\":\"{gene}\",\"{first}\":\"{one}\",\"{second}\":\"{two}\"}}\n"
                    )
                };
                let path = folder.join("pairs.jsonl");
                std::fs::write(&path, rows.map(line).concat()).unwrap();
                assert_refused(&[path.to_str().unwrap()], "");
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
            assert_refused(&args, "");
        }
    }
    let _ = std::fs::remove_dir_all(&folder);

    // Without usable headings, and with a gene column that a person names.
    let bare = "CYP2C9\t*2\t*3\nTPMT\t*1\t*3A\n";
    assert_eq!(recorded(&["-"], bare).0, Some(2));
    assert_eq!(recorded(&["-"], "CYP2C9*2\tCYP2C9*3\n").0, Some(2));
    assert_refused(&["-"], "Gene\t\t\nCYP2C9\t*2\t*3\n");
    let target = format!("Target\tAllele 1\tAllele 2\n{bare}");
    assert_refused(&["-", "--gene-column", "Target"], &target);
    let headed = target.replace("Target", "Gene");
    assert_refused(&["-", "--header-row", "1"], &headed);
    assert_refused(&["-"], "Allele 1\tAllele 2\nCYP2C9*2\t*3\n");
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
                assert_refused(&["-"], &typed);
            }
            let typed = format!("Allele 1\tAllele 2\nCYP2D6*4\t\"{second}\"\n");
            assert_refused(&["-"], &typed);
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
fn stars_stay_here_beside_proteins_and_footnotes() {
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
        assert!(!sent_bodies(&typed).contains("CYP2D6*4"), "{typed}");
    }
    // A single column with other forms of star names stays here too.
    let only = "Gene\tStar\nCYP2D6\t*4\nCYP2D6\t*1xN\nCYP2D6\t*36+*10\n";
    assert!(!sent_bodies(only).contains("CYP2D6*4"));

    // An asterisk in a DNA change is still part of that change.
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

/// The headings of a person's two copies.
const TWINS: [[&str; 2]; 19] = [
    ["Allele 1", "Allele 2"],
    ["Allele1", "Allele2"],
    ["Allele 1", "ALLELE_2"],
    ["allele-2", "Allele 1"],
    ["Haplotype A", "Haplotype B"],
    ["CYP2D6_1", "CYP2D6_2"],
    ["Hap1", "Hap2"],
    // HAP1 is a gene too.
    ["HAP1", "HAP2"],
    ["Maternal", "Paternal"],
    ["father", "Mother"],
    ["Allele maternal", "Allele paternal"],
    ["Maternal allele", "Paternal allele"],
    ["Father's allele", "Mother's allele"],
    ["Mat", "Pat"],
    ["Allele 1 (star)", "Allele 2 (star)"],
    ["First allele", "Second allele"],
    ["Allele I", "Allele II"],
    ["1", "2"],
    ["A", "B"],
];

/// Each of the earlier privacy cases still sends nothing.
#[test]
fn a_star_name_beside_a_twin_heading_stays_here() {
    for [first, second] in TWINS {
        for other in [
            "wt", "WT", "normal", "Unknown", "*?", "*4 (x2)", "x2", "2", "-", "",
        ] {
            for typed in [
                format!("Gene\t{first}\t{second}\nCYP2D6\t*4\t{other}\n"),
                format!("Gene\t{first}\t{second}\nCYP2D6\t{other}\tCYP2D6*4\n"),
                format!("Gene\t{first}\t{second}\nTPMT\t{other}\t\nCYP2D6\t*4\t{other}\n"),
            ] {
                assert_refused(&["-"], &typed);
            }
        }
    }
    // The second of three columns, and no known heading beside them.
    let typed = "Gene\tStar 1\tComment\tStar 2\nCYP2D6\t*4\tok\twt\n";
    assert_refused(&["-"], typed);
    let typed = "Mother\tFather\nwt\twt\nCYP2D6*4\twt\n";
    let (code, _, told, names) = recorded(&["-"], typed);
    assert_eq!((code, names), (Some(2), vec![]), "{told}");
    // A row can still have an answer for another change.
    let typed = "Gene\tcDNA\tAllele 1\tAllele 2\nCYP2D6\tc.100C>T\t*4\twt\n";
    let (_, out, _, names) = recorded(&["-"], typed);
    assert_eq!(names, ["CYP2D6 c.100C>T"]);
    assert!(
        out.contains("The star name stayed on your computer"),
        "{out}"
    );
}

/// Excel, JSON Lines and a lower section keep a star name beside a twin too.
#[test]
fn a_star_name_beside_a_twin_heading_stays_here_in_any_format() {
    let folder = std::env::temp_dir().join(format!("hgvs-twins-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("twins.jsonl");
    let line = r#"{"Gene":"CYP2D6","Allele 1":"*4","Allele 2":"wt"}"#;
    std::fs::write(&path, format!("{line}\n")).unwrap();
    assert_refused(&[path.to_str().unwrap()], "");
    let cells: [&[&str]; 2] = [&["Gene", "Allele 1", "Allele 2"], &["CYP2D6", "*4", "wt"]];
    let sheets = [("Pairs", &*book::rows(&cells))];
    let path = folder.join("twins.xlsx");
    std::fs::write(&path, book::zipped(&book::parts(&sheets, "", ""))).unwrap();
    let out = folder.join("out.xlsx");
    let args = [path.to_str().unwrap(), "-o", out.to_str().unwrap()];
    assert_refused(&args, "");
    let _ = std::fs::remove_dir_all(&folder);

    let changes = "Gene\tVariant\nCYP2C9\tc.430C>T\n";
    for heads in ["Variant 1\tVariant 2", "Allele 1\tAllele 2"] {
        let twins = format!("Gene\t{heads}\nCYP2D6\t*4\twt\n");
        for typed in [format!("{changes}{twins}"), format!("{twins}{changes}")] {
            let (_, _, told, names) = recorded(&["-"], &typed);
            assert_eq!(names, ["CYP2C9 c.430C>T"], "{typed}: {told}");
        }
    }
}

/// Only the column choice lets a star name out.
#[test]
fn a_star_name_alone_needs_a_choice_too() {
    for typed in [
        "Gene\tStar 1\tScore 2\nCYP2D6\t*4\twt\n",
        "Gene\tStar\tCopies\nCYP2D6\t*1\t2\nCYP2D6\t*4\t2\n",
        "Sample\tCYP2D6\tCYP2D7\nx\tCYP2D6*4\twt\n",
        "Sample\tNAT1\tNAT2\nx\tNAT1*4\twt\n",
        "Column 1\tColumn 2\nCYP2D6\tCYP2D6*4\n",
    ] {
        assert!(!sent_bodies(typed).contains("*4"), "{typed}");
    }
    let service = serve_rows(true, |_, name| by_name(name));
    let args = [
        "table",
        "-",
        "--assembly",
        "GRCh38",
        "--dna-column",
        "Allele 1",
    ];
    let typed = "Gene\tAllele 1\tAllele 2\nCYP2D6\t*4\twt\n";
    let (_, calls) = ask(service, &args, typed);
    assert!(calls.iter().any(|call| call.body.contains("CYP2D6*4")));
    let typed = "Gene\tcDNA 1\tcDNA 2\nCYP2D6\tc.100C>T\twt\n";
    let (_, _, told, names) = recorded(&["-"], typed);
    assert_eq!(names, ["CYP2D6 c.100C>T"]);
    assert!(!told.contains("wasn't looked up"), "{told}");
}

/// Other changes still get answers, with a note about the star names.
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
        let (code, out, told, names) = recorded(&["-"], &typed);
        assert_eq!(code, Some(0), "{typed:?}: {told}");
        assert_eq!(names[0], sent, "{typed:?}");
        assert!(
            out.contains("The star name stayed on your computer"),
            "{out}"
        );
    }

    // A star name among the DNA changes is one of the two as well.
    let typed =
        "Gene\tVariant\tAllele\nCYP2C9\tc.430C>T\t*1\nCYP2C9\t*2\t*3\nCYP2C9\tCYP2C9*2\t*1\n";
    for args in [&["-"][..], &["-", "--on", "CYP2C9"]] {
        let (_, out, _, names) = recorded(args, typed);
        assert_eq!(names, ["CYP2C9 c.430C>T"]);
        assert_eq!(
            out.matches("The star name stayed on your computer").count(),
            3,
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
    // The section with one column of star names stays here too.
    let above = "Gene\tVariant\nCYP2C9\tCYP2C9*2\n";
    let lower = "Gene\tVariant 1\tVariant 2\nCYP2C9\t*3\t*5\n";
    let bodies = sent_bodies(&format!("{above}{lower}"));
    assert!(!bodies.contains("CYP2C9*2"), "{bodies}");
    assert!(!bodies.contains("*3") && !bodies.contains("*5"), "{bodies}");
}

/// A single symbol anywhere in the second column used to release the first column for every row.
#[test]
fn gene_symbols_under_paired_headings_never_release_a_star() {
    let folder = std::env::temp_dir().join(format!("hgvs-copies-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for table in [
        "Gene,Allele 1,Allele 2\nCYP2D6,*4,MUT\n",
        "Gene,Allele 1,Allele 2\nCYP2D6,*4,REST\nCYP2C19,*2,wt\n",
        "Gene,Maternal allele,Paternal allele\nCYP2D6,*4,MUT\n",
        "Gene,Allele 1,Allele 2\nCYP2D6,*4,wt\nCYP2C19,*2,wt\n",
    ] {
        let rows: Vec<Vec<_>> = table
            .lines()
            .map(|line| line.split(',').collect())
            .collect();
        let cells: Vec<_> = rows.iter().map(Vec::as_slice).collect();
        let path = folder.join("copies.xlsx");
        std::fs::write(&path, book::simple(&book::rows(&cells))).unwrap();
        let csv = folder.join("copies.csv");
        std::fs::write(&csv, table).unwrap();
        for file in [&csv, &path] {
            nothing_sent(file.to_str().unwrap(), "", "--dna-column");
        }
        nothing_sent("-", &table.replace(',', "\t"), "--dna-column");
    }
}

fn nothing_sent(file: &str, typed: &str, reason: &str) {
    let service = serve_rows(true, |_, name| by_name(name));
    let (out, calls) = ask(service, &["table", file], typed);
    let told = String::from_utf8_lossy(&out.stderr);
    assert!(calls.is_empty(), "{file}: {calls:?}");
    assert!(told.contains(reason), "{file}: {told}");
}

#[test]
fn gene_symbols_cannot_overrule_copy_numbers_or_parents() {
    for [one, two] in TWINS.into_iter().chain([
        ["Copy 1", "Copy 2"],
        ["Chromosome A", "Chromosome B"],
        ["CYP2A6 allele 1", "CYP2A6 allele 2"],
        ["NAT1 allele 1", "NAT1 allele 2"],
    ]) {
        let typed = format!("{one}\t{two}\nCYP2D6\tCYP2D6*4\n");
        assert_refused(&["-"], &typed);
    }
    let typed = "Gene\tAllele 1\tAllele 2\trsID\nCYP2D6\t*4\tMUT\trs334\n";
    assert_eq!(recorded(&["-"], typed).3, ["rs334"]);
}

#[test]
fn numbered_columns_cannot_release_a_star() {
    let heads = "Column 1\tColumn 2\n";
    for other in [
        "MUT", "REST", "MAX", "CAT", "SET", "wt", "?", "NA", "Plate7",
    ] {
        for rows in [
            format!("CYP2D6\tCYP2D6*4\n{other}\tCYP2C19*2\n"),
            format!("{other}\tCYP2C19*2\nCYP2D6\tCYP2D6*4\n"),
        ] {
            nothing_sent("-", &format!("{heads}{rows}"), "--dna-column");
        }
    }
    nothing_sent("-", &format!("{heads}\tCYP2D6*4\n"), "--dna-column");
    let typed = format!("{heads}CYP2D6\tCYP2D6*4\n\tCYP2D6*2\n");
    assert!(!sent_bodies(&typed).contains("CYP2D6*4"), "{typed}");
}

#[test]
fn gene_symbols_that_differ_in_the_headings_are_two_genes() {
    for (one, two) in [("CYP2A6", "CYP2B6"), ("NAT1", "NAT2"), ("HLA-A", "HLA-B")] {
        let heads = format!("{one} allele\t{two} allele");
        let typed = format!("{heads}\n{one}*4\twt\n");
        nothing_sent("-", &typed, "--dna-column");
        let both = format!("{heads}\n{one}*4\t{two}*2\n");
        nothing_sent("-", &both, "--dna-column");
    }
}

#[test]
fn gene_symbols_all_stay_here_beside_a_star() {
    use std::fmt::Write;
    let genes = include_str!("../../../hgvs-sdk/src/core/table/genes.txt");
    for (one, two) in [
        ("Allele 1", "Allele 2"),
        ("Paternal allele", "Maternal allele"),
        ("Haplotype 1", "Haplotype 2"),
    ] {
        let mut typed = format!("Gene\t{one}\t{two}\n");
        for line in genes.lines().filter(|line| !line.starts_with('#')) {
            let symbol = line.split_whitespace().next().unwrap();
            writeln!(typed, "CYP2D6\t*4\t{symbol}").unwrap();
        }
        nothing_sent("-", &typed, "--dna-column");
    }
}

/// A spreadsheet can number a repeated heading or leave both headings the same.
#[test]
fn ordinary_copy_headings_keep_both_rows_here() {
    for (first, second) in [
        ("Allele", "Allele.1"),
        ("Allele", "Allele"),
        ("Allele", "Other allele"),
        ("Left allele", "Right allele"),
        ("Copy one", "Copy two"),
        ("Star", "Second star"),
        ("Haplotype", "Haplotype...2"),
        ("Variant", "otherAllele"),
        ("Allele", "Allele1 (call)"),
        // STAR and HAP1 are gene symbols too.
        ("Star allele", "Hap1 allele"),
        ("Allele", "Allele 2"),
        ("Allele 2", "Allele 3"),
    ] {
        let heads = format!("Patient,Gene,{first},{second}");
        for (a, b) in [
            ("wt", "normal"),
            ("wt", "wt"),
            ("normal", "normal"),
            ("MUT", "MUT"),
            ("", ""),
            ("*1", "*17"),
        ] {
            let table = format!("{heads}\nAnn,CYP2D6,*4,{a}\nBob,CYP2C19,*2,{b}\n");
            nothing_sent("-", &table, "--dna-column");
        }
    }
    for table in [
        "Gene\tAllele 2\tAllele 3\nCYP2D6\t*4\twt\n",
        "Gene\tAllele\tAllele 2\nCYP2D6\t*4\twt\n",
    ] {
        nothing_sent("-", table, "--dna-column");
    }
    let table = "Gene\tAllele.1\tAllele\nCYP2D6\t*4\twt\n";
    nothing_sent("-", table, "--dna-column");
    let table = "Gene\tAllele\tAllele.1\trsID\nCYP2D6\t*4\twt\trs334\n";
    assert_eq!(recorded(&["-"], table).3, ["rs334"]);
}

/// A column of counts, frequencies or bases gives no permission.
#[test]
fn numbers_and_bases_cannot_release_a_star() {
    for (other, a, b) in [
        ("Copies", "1", "2"),
        ("Allele frequency", "0.4", "0.08"),
        ("effect_allele", "A", "T"),
    ] {
        let table = |value: &str| format!("Gene,Star,{other}\nCYP2D6,*4,{a}\nCYP2C19,*2,{value}\n");
        let sent = sent_bodies(&table(b));
        for name in ["CYP2D6*4", "CYP2C19*2"] {
            assert!(!sent.contains(name), "{other}: {sent}");
        }
        for unclear in ["MUT", "normal", "wt", "", if b == "T" { "2" } else { "A" }] {
            nothing_sent("-", &table(unclear), "--dna-column");
        }
    }
    for word in ["CAT", "SET", "MAX", "REST", "NaN"] {
        let table = format!("Gene,Allele,Allele.1\nCYP2D6,*4,{word}\n");
        nothing_sent("-", &table, "--dna-column");
    }
}

#[test]
fn ordinary_copy_headings_can_name_different_genes() {
    let typed = "NAT1 allele\tNAT2 haplotype\nNAT1*4\twt\n";
    assert!(!sent_bodies(typed).contains("NAT1*4"), "{typed}");
    let typed = "NAT1 allele\tNAT1 haplotype\nNAT1*4\twt\n";
    nothing_sent("-", typed, "--dna-column");
}

#[test]
fn only_a_dna_choice_releases_star_names() {
    let typed = "Patient,Gene,Allele\nA,CYP2D6,*4\nA,CYP2D6,*41\n";
    for args in [
        &["-"][..],
        &["-", "--gene-column", "2"],
        &["-", "--header-row", "1"],
        &["-", "--on", "CYP2D6"],
    ] {
        let (code, _, told, names) = recorded(args, typed);
        assert_eq!((code, names), (Some(2), vec![]));
        assert!(
            told.contains("Column 'Allele' (3) holds star names."),
            "{told}"
        );
        assert!(told.contains("choose it with --dna-column 3"), "{told}");
    }
    for column in ["Allele", "3", "C"] {
        let service = serve_rows(true, |_, name| by_name(name));
        let (_, calls) = ask(
            service,
            &["table", "-", "--dna-column", column, "--assembly", "GRCh38"],
            typed,
        );
        let asked: Vec<_> = calls
            .iter()
            .filter(|c| c.path == "/search")
            .map(|c| {
                serde_json::from_str::<serde_json::Value>(&c.body).unwrap()["variants"].clone()
            })
            .collect();
        assert_eq!(asked, [serde_json::json!(["CYP2D6*4", "CYP2D6*41"])]);
    }
}

#[test]
fn only_a_dna_choice_releases_stars_among_changes_or_proteins() {
    for args in [&["-"][..], &["-", "--protein-column", "Protein"]] {
        let typed = "Gene,Variant,Protein\nCYP2D6,c.100C>T,*4A\nCYP2D6,*4,\nCYP2D6,CYP2D6*41,\n";
        let (_, out, _, names) = recorded(args, typed);
        assert_eq!(names, ["CYP2D6 c.100C>T"]);
        assert_eq!(
            out.matches("The star name stayed on your computer").count(),
            3,
            "{out}"
        );
    }
    nothing_sent("-", "Gene,Protein\nCYP2D6,*4A\n", "--dna-column 2");
    for value in ["*4A", "*41A", "*004A", "CYP2D6 *4A", "*4A, *4B"] {
        let typed = format!("Gene,Protein\nCYP2D6,\"{value}\"\nCYP2D6,R144C\n");
        assert_eq!(
            recorded(&["-", "--protein-column", "Protein"], &typed).3,
            ["CYP2D6 p.R144C"]
        );
    }
    assert_refused(
        &["-", "--protein-column", "Protein"],
        "Gene,Protein\nCYP2D6,*4A\n",
    );
    let typed = "Gene,Variant,Protein\nCYP2D6,c.100C>T,\nCYP2D6,*4,R144C\n";
    assert_eq!(
        recorded(&["-"], typed).3,
        ["CYP2D6 c.100C>T", "CYP2D6 p.R144C"]
    );
    let stop = "Gene,Protein\nHBA2,*143Q\n";
    assert!(sent_bodies(stop).contains("HBA2 p.*143Q"));
}

#[test]
fn neither_headings_nor_another_cell_can_authorize_a_star_name() {
    use std::fmt::Write;
    let first = [
        "Allele",
        "CYP2D6",
        "Variant",
        "Erstes Allel",
        "Premier allèle",
        "1st",
        "Mom",
        "Star",
        "Copy one",
        "Left allele",
        "Haplotype",
        "Protein",
        "",
    ];
    let second = [
        "",
        "CYP2D6",
        "Variant.1",
        "Zweites Allel",
        "Deuxième allèle",
        "2nd",
        "Dad",
        "Genotype",
        "Allele.1",
        "Allele",
        "Other allele",
    ];
    for a in first {
        for b in second {
            let mut typed = format!("Patient\tGene\t{a}\t{b}\n");
            for cell in [
                "",
                "wt",
                "normal",
                "MUT",
                "1",
                "*41",
                "CYP2D6*41",
                "*4A",
                "*1/*4",
                "*1xN",
                "*4.001",
                "*1dup",
                "*36+*10",
                "(*1)",
                "*57:01",
                "*4 (x2)",
                "*?",
                "-",
                "2",
                "A",
                "0.2",
                "Unknown",
            ] {
                writeln!(typed, "A\tCYP2D6\t*4\t{cell}").unwrap();
            }
            assert_refused(&["-"], &typed);
        }
    }
    // Use random headings in a mixed table so an early refusal can't hide a leak.
    let mut state = 184_u64;
    for _ in 0..20 {
        let mut heads = "Gene\tcDNA".to_owned();
        for _ in 0..100 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            write!(heads, "\t{state:x}").unwrap();
        }
        let typed = format!(
            "{heads}\nCYP2D6\tc.100C>T{}\n",
            "\t*4A\tCYP2D6*4".repeat(50)
        );
        assert_eq!(recorded(&["-"], &typed).3, ["CYP2D6 c.100C>T"]);
    }
}

#[test]
fn the_star_choice_still_helps_when_no_other_column_can_be_read() {
    for (table, number) in [
        ("Allele\tProtein\nCYP2C9*3\tp.Ile359Leu\n", "1"),
        (
            "Gene\tAllele\thg18\thg19\thg38\nCYP2C9\t*3\tchr10:96731043A>C\tchr10:96741053A>C\tchr10:94981296A>C\n",
            "2",
        ),
    ] {
        nothing_sent("-", table, &format!("--dna-column {number}"));
    }
}
