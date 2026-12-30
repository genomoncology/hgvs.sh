//! Places on a chromosome mean another variant on another genome build.

use super::{answered, ask, recorded, refused, rows, text};

type Rows = Vec<std::collections::BTreeMap<String, String>>;

fn status(rows: &Rows) -> Vec<&str> {
    rows.iter().map(|row| row["hgvs_status"].as_str()).collect()
}

/// Real variants of DMD, BRCA2 and NF1 on GRCh37. On GRCh38 each of these places exists too.
const NO_BASES: &str =
    "DMD\tchrX:g.32466573del\nBRCA2\tchr13:g.32914438del\nNF1\tchr17:g.29553477dup\n";

#[test]
fn a_place_without_bases_is_to_check_until_the_build_is_known() {
    let typed = format!("Gene\tPosition\n{NO_BASES}");
    let found = answered(&[], &typed);
    assert_eq!(status(&found), ["check"; 3]);
    for row in &found {
        let note = &row["hgvs_note"];
        assert!(
            note.contains("nothing confirms GRCh38") && note.contains("--assembly"),
            "{note}"
        );
    }
    let typed = "Position\nchrX:g.32466573del\nchrX:g.32466573del\n";
    assert_eq!(
        status(&answered(&["--assembly", "GRCh38"], typed)),
        ["ok"; 2]
    );
}

#[test]
fn bases_in_other_rows_confirm_the_build_if_they_fit_only_this_one() {
    // BRAF V600E fits only GRCh38 here, and JAK2 V617F has the same place on both builds.
    let only = "Position\tn\nchr7:g.140753336A>T\t1\nchrX:g.32466573del\t2\n";
    assert_eq!(status(&answered(&[], only)), ["ok", "ok"]);
    let both = "Position\tn\nchr9:g.5073770G>T\t1\nchrX:g.32466573del\t2\n";
    assert_eq!(status(&answered(&[], both)), ["check", "check"]);
    // One that fits only the older build speaks against it.
    let mixed =
        "Position\tn\nchr7:g.140753336A>T\t1\nchr7:g.140453136A>T\t2\nchrX:g.32466573del\t3\n";
    let found = answered(&[], mixed);
    assert_eq!(status(&found), ["ok", "not_read", "check"]);
    assert!(
        found[1]["hgvs_note"]
            .contains("It fits GRCh37. If the table is on GRCh37, add --assembly GRCh37."),
        "{}",
        found[1]["hgvs_note"]
    );
}

#[test]
fn a_heading_with_the_other_build_stops_the_command() {
    for heading in [
        "Position (hg19)",
        "HGVS_Genomic_GRCh37",
        "g. position, build 37",
        "b37",
        "Genomic change hg 19",
        "Hg19Position",
        "VariantGRCh37",
    ] {
        let typed = format!("Gene\t{heading}\n{NO_BASES}");
        let said = refused(&["-"], typed.as_bytes());
        assert!(
            said.contains("names GRCh37, and GRCh38 would be read")
                && said.contains("Add --assembly GRCh37"),
            "{said}"
        );
    }
    // Nobody can have this column read on the build that it isn't on.
    let typed = b"Position (hg19)\tn\nchrX:g.32466573del\t1\n";
    for more in [&[][..], &["--dna-column", "1"]] {
        let said = refused(&[&["--assembly", "GRCh38", "-"], more].concat(), typed);
        assert!(
            said.contains("Add --assembly GRCh37, or correct the heading"),
            "{said}"
        );
    }
    // The service has no answer for places on these.
    for heading in ["Position hg18", "NCBI36 position", "T2T-CHM13 position"] {
        let typed = format!("Gene\t{heading}\n{NO_BASES}");
        let said = refused(&["--assembly", "GRCh38", "-"], typed.as_bytes());
        assert!(said.contains("Convert the places"), "{said}");
    }
    let typed = "Gene\tcDNA (hg18)\tProtein\nKRAS\tc.34G>A\tp.Gly12Ser\n";
    assert_eq!(status(&answered(&[], typed)), ["ok"]);
    // A person knows better than a title, but not better than most of the bases.
    let typed = "Table 1 (hg19)\t\nPosition\tn\nchrX:g.32466573del\t1\n";
    let args = ["--assembly", "GRCh38", "-"];
    let (out, _) = ask(recorded, &args, typed.as_bytes());
    assert!(
        text(&out.stdout).contains("\tok\t"),
        "{}",
        text(&out.stderr)
    );
    // A text above one column only is its heading.
    let typed = b"\thg19\nGene\tPosition\nDMD\tchrX:g.32466573del\n";
    assert!(refused(&args, typed).contains("Add --assembly GRCh37"));
    let typed = "Position\tn\nchr7:g.140453136A>T\t1\nchrX:g.32466573del\t2\n";
    let found = answered(&["--assembly", "GRCh38"], typed);
    assert_eq!(status(&found), ["not_read", "check"]);
    assert_eq!(
        found[1]["hgvs_note"],
        "This was read on GRCh38, but another change in the table fits only GRCh37. Check which build the table is on. gnomAD read too few people well enough here."
    );
    // A heading that says what is read anyway confirms it.
    let typed = "Position (hg38)\tn\nchrX:g.32466573del\t1\n";
    assert_eq!(status(&answered(&[], typed)), ["ok"]);
}

/// Letters and numbers that only look like a build when the spaces between them are gone, and
/// names of samples, genes and blood groups that are written like one.
#[test]
fn a_text_without_the_name_of_a_build_says_nothing() {
    let row = "DMD\tchrX:g.32466573del\n";
    for title in [
        "Patients aged 3 months\u{2013}38 years",
        "Supplement 2 Table 4",
        "Dataset 2. The deletions",
        "Cohort2_tumor",
        "Table 1. Births 37, deaths 38",
        "Patient2T2",
        "Event 2 type",
        "Sample B37",
        "HLA-B38",
        "Case HS37",
        "Systolic 120 mm Hg 19 patients",
        "120 mmHg 19 patients",
        "The rebuild 37",
        "SNHG19 carriers",
        "Neuropathy CMT2T",
        "hg190",
        "CMT2Tpos",
        "T2Tumor",
        "Lab37",
        "Thg19x",
        "Position (GRCh37/38)",
        "hg38/19",
    ] {
        for typed in [
            format!("{title}\t\nGene\tPosition\n{row}"),
            format!(
                "\t{title}\t\nGene\tPosition\tn\n{}",
                row.replace('\n', "\t1\n")
            ),
            format!("Gene\tPosition {title}\n{row}"),
            format!("Gene\tPosition\t{title}\n{}", row.replace('\n', "\t1\n")),
        ] {
            // A title over the table is fine. The same words in a heading
            // about a person or sample keep that column off the wire.
            if typed.starts_with("Gene\tPosition ")
                && matches!(
                    title,
                    "Patients aged 3 months\u{2013}38 years"
                        | "Sample B37"
                        | "Case HS37"
                        | "Systolic 120 mm Hg 19 patients"
                        | "120 mmHg 19 patients"
                        | "Patient2T2"
                )
            {
                refused(&["-"], typed.as_bytes());
                continue;
            }
            for (args, expected) in [
                (&["-"][..], "check"),
                (&["--assembly", "GRCh38", "-"], "ok"),
            ] {
                let (out, _) = ask(recorded, args, typed.as_bytes());
                assert_eq!(out.status.code(), Some(0), "{title}: {}", text(&out.stderr));
                let made = text(&out.stdout);
                let count = made.matches(&format!("\t{expected}\t")).count();
                assert_eq!(count, 1, "{title}: {made}");
            }
        }
    }
}

/// The names of a build as people write them.
#[test]
fn a_build_is_known_in_each_of_its_spellings() {
    for (build, texts) in [
        (
            "GRCh37",
            &[
                "GRCh 37",
                "GRCh-37",
                "GRCH37",
                "GRCh37.p13",
                "GRCh37p13",
                "GRCh37Start",
                "hg 19",
                "hg-19",
                "HG19",
                "hg19_pos",
                "hg19pos",
                "Hg19Position",
                "posHg19",
                "VariantGRCh37",
                "chr_hg19",
                "Table 2 (GRCh37/hg19)",
                "Genome build: 37",
                "NCBI37",
                "b37",
                "hs37d5",
            ][..],
        ),
        ("GRCh36", &["hg18", "NCBI 36", "b36"]),
        (
            "T2T-CHM13",
            &["T2T", "CHM13", "T2T-CHM13v2.0", "CHM13v2", "T2T_position"],
        ),
    ] {
        for text in texts {
            for typed in [
                format!("{text}\t\nGene\tPosition\n{NO_BASES}"),
                format!("Gene\t{text}\n{NO_BASES}"),
            ] {
                let said = refused(&["-"], typed.as_bytes());
                assert!(said.contains(&format!("names {build}")), "{text}: {said}");
            }
        }
    }
}

/// A build glued to other letters is enough to doubt that the column is on another one, and not
/// enough to confirm it.
#[test]
fn a_build_glued_to_other_letters_is_never_read_as_the_other_one() {
    for heading in [
        "POShg19",
        "poshg19",
        "POSHG19",
        "POSGRCh37",
        "hg19coords",
        "hg19loc",
        "HG19VAR",
        "chrhg19",
        "POShg19start",
        "POSGRCh 37",
        "POShg-19",
        "variantbuild37",
        "GRCh\u{2011}37",
        "GRCh\u{2013}37",
        "GRCh  37",
        "GRCh=37",
        "hg.19",
        "build #37",
        "b37pos",
        "POSb37",
        "varb37",
        "b37variant",
        "hg\u{ad}19",
        "hg1\u{ad}9",
        "Position GRCh\u{200b}37",
        "Position (POShg19)",
    ] {
        for (args, typed) in [
            (&["-"][..], format!("Gene\t{heading}\n{NO_BASES}")),
            (
                &["--assembly", "GRCh38", "-"],
                format!("Gene\t{heading}\n{NO_BASES}"),
            ),
            (
                &["--assembly", "GRCh38", "-"],
                format!("\t{heading}\t\nGene\tPosition\tn\nDMD\tchrX:g.32466573del\t1\n"),
            ),
        ] {
            let said = refused(args, typed.as_bytes());
            assert!(
                said.contains("names GRCh37, and GRCh38 would be read")
                    && said.contains("Add --assembly GRCh37"),
                "{heading}: {said}"
            );
        }
        // Of two columns, the one on the build that is asked for is read.
        let other = heading.replace("19", "38").replace("37", "38");
        let typed =
            format!("Gene\t{heading}\t{other}\nDMD\tchrX:g.32466573del\tchrX:g.32448456del\n");
        if other != heading && !heading.contains("1\u{ad}9") {
            let found = answered(&["--assembly", "GRCh38"], &typed);
            assert_eq!(status(&found), ["ok"], "{heading}");
            assert!(found[0]["hgvs_read_as"].contains("g.32448456del"));
        }
    }
    for heading in [
        "CHM13coords",
        "POST2T",
        "T2Tpos",
        "t2t",
        "vart2t",
        "POShg18",
    ] {
        let typed = format!("Gene\t{heading}\n{NO_BASES}");
        let said = refused(&["--assembly", "GRCh38", "-"], typed.as_bytes());
        assert!(said.contains("Convert the places"), "{heading}: {said}");
    }
    // It confirms nothing by itself, a person does.
    for heading in ["POShg38", "POSGRCh38", "hg38var"] {
        let typed = format!("Gene\t{heading}\nDMD\tchrX:g.32466573del\n");
        assert_eq!(status(&answered(&[], &typed)), ["check"], "{heading}");
        let args = ["--assembly", "GRCh38"];
        assert_eq!(status(&answered(&args, &typed)), ["ok"], "{heading}");
    }
    // Neither does a title, if another column seems to be on the other build.
    let row = "DMD\t1\tchrX:g.32466573del\n";
    for (start, expected) in [("Start", "ok"), ("STARThg19", "check")] {
        let typed = format!("Deletions on hg38\t\t\nGene\t{start}\tPosition\n{row}");
        let (out, _) = ask(recorded, &["-"], typed.as_bytes());
        let made = text(&out.stdout);
        assert!(made.contains(&format!("\t{expected}\t")), "{made}");
    }
}

#[test]
fn a_title_with_the_other_build_stops_it_too() {
    let typed = b"Table S1. Deletions (GRCh37/hg19)\t\nGene\tPosition\nDMD\tchrX:g.32466573del\n";
    assert!(refused(&["-"], typed).contains("--assembly GRCh37"));
    // So does another column, but only if places are read, and not changes on a transcript.
    let typed = b"Gene\tStart (hg19)\tPosition\nDMD\t1\tchrX:g.32466573del\n";
    assert!(refused(&["-"], typed).contains("--assembly GRCh37"));
    let typed = "Gene\tStart (hg19)\tcDNA\tProtein\nKRAS\t1\tc.34G>A\tp.Gly12Ser\n";
    assert_eq!(status(&answered(&[], typed)), ["ok"]);
    // Two builds in two columns contradict nothing, as long as the one that is read is clear.
    let typed = "hg19\tPosition hg38\nx\tchrX:g.32466573del\n";
    assert_eq!(status(&answered(&[], typed)), ["ok"]);
}

/// The same two deletions on both builds. The one with a dash has no place on GRCh38.
#[test]
fn of_two_builds_in_two_columns_the_one_that_is_read_is_taken() {
    let tables = [
        "Gene\tHg19Variant\tHg38Variant\nDMD\tchrX:g.32466573del\tchrX:g.32448456del\nDMD\tchrX:g.32466573del\t\n",
        "Gene\tVariant hg19\tVariant hg38\nDMD\tchrX:g.32466573del\tchrX:g.32448456del\nDMD\tchrX:g.32466573del\t-\n",
        "Gene\tVariant hg38\tVariant hg19\nDMD\tchrX:g.32448456del\tchrX:g.32466573del\nDMD\t-\tchrX:g.32466573del\n",
        "Gene\tVariant\tVariant hg38\nDMD\tchrX:g.32466573del\tchrX:g.32448456del\nDMD\tchrX:g.32466573del\t\n",
        "\thg19\thg38\nGene\tVariant\tVariant\nDMD\tchrX:g.32466573del\tchrX:g.32448456del\nDMD\tchrX:g.32466573del\t\n",
        "\tOn hg19\t\tOn hg38\t\nGene\tn\tVariant\tn\tVariant\nDMD\t1\tchrX:g.32466573del\t1\tchrX:g.32448456del\nDMD\t1\tchrX:g.32466573del\t1\t\n",
    ];
    for typed in tables {
        for args in [&[][..], &["--assembly", "GRCh38"]] {
            let args = [args, &["-"]].concat();
            let (out, calls) = ask(recorded, &args, typed.as_bytes());
            assert_eq!(out.status.code(), Some(0), "{typed}{}", text(&out.stderr));
            // The place on the other build is only compared, by the name of the answer there.
            let sent = super::sent(&calls);
            assert_eq!(
                sent,
                ["chrX:g.32448456del", "NM_004006.3:c.3786del"],
                "{typed}"
            );
            let made = text(&out.stdout);
            let status = |line: &str| {
                line.contains("\tok\t") || line.contains("\tnot_read\t'g.32466573del' stands")
            };
            assert!(made.lines().rev().take(2).all(status), "{made}");
        }
    }
    // A build that the service doesn't have is passed over too.
    let typed = "Gene\tVariant hg18\tVariant\nDMD\tchrX:g.32466573del\tchrX:g.32448456del\n";
    let (out, calls) = ask(recorded, &["--assembly", "GRCh38", "-"], typed.as_bytes());
    assert_eq!(
        super::sent(&calls),
        ["chrX:g.32448456del"],
        "{}",
        text(&out.stderr)
    );
    let line = "What 'Variant hg18' holds wasn't compared with the answers.";
    assert!(text(&out.stderr).contains(line), "{}", text(&out.stderr));
    // The wrong one is refused, also if a person names it.
    let args = ["--dna-column", "2", "--assembly", "GRCh38", "-"];
    for typed in [tables[0], tables[1], tables[4]] {
        let said = refused(&args, typed.as_bytes());
        assert!(said.contains("names GRCh37"), "{said}");
    }
}

#[test]
fn merged_headings_above_say_nothing_about_a_change_on_a_transcript() {
    let typed = b"\tPosition (hg19)\t\t\t\nGene\tStart\tEnd\tcDNA\tProtein\nKRAS\t1\t2\tc.34G>A\tp.Gly12Ser\n";
    let (out, _) = ask(recorded, &["-"], typed);
    assert!(
        text(&out.stdout).contains("\tok\t"),
        "{}",
        text(&out.stderr)
    );
}

/// The build above a table counts for that table, also if it isn't the first one.
#[test]
fn a_table_below_another_one_has_its_own_build() {
    let first = "Gene\tVariant\tcDNA (old)\nBRAF\tchr7:g.140753336A>T\t\n\t\t\n";
    let row = "DMD\tchrX:g.32466573del\tchrX:g.32448456del\n";
    let two = format!("{first}\thg19\thg38\nGene\tVariant\tVariant\n{row}");
    for args in [&["-"][..], &["--assembly", "GRCh38", "-"]] {
        let (out, calls) = ask(recorded, args, two.as_bytes());
        let sent = super::sent(&calls);
        assert!(
            sent.contains(&"chrX:g.32448456del".to_owned()),
            "{}",
            text(&out.stderr)
        );
        assert!(!sent.contains(&"chrX:g.32466573del".to_owned()), "{sent:?}");
    }
    let title =
        format!("{first}Table 2 (hg19)\t\t\nGene\tVariant\tn\nDMD\tchrX:g.32466573del\t1\n");
    assert!(refused(&["-"], title.as_bytes()).contains("names GRCh37"));
    let own = format!("{first}Gene\tVariant hg19\tn\nDMD\tchrX:g.32466573del\t1\n");
    for more in [&[][..], &["--dna-column", "2"]] {
        let args = [&["--assembly", "GRCh38", "-"], more].concat();
        assert!(refused(&args, own.as_bytes()).contains("names GRCh37"));
    }
}

#[test]
fn a_gene_that_does_not_lie_there_is_said() {
    let typed = "Gene\tPosition\nBRCA2\tchr13:g.32914438del\n";
    let found = answered(&["--assembly", "GRCh38"], typed);
    assert_eq!(found[0]["hgvs_status"], "check");
    assert!(
        found[0]["hgvs_note"]
            .contains("The table says BRCA2, but no transcript that the service has lies there."),
        "{}",
        found[0]["hgvs_note"]
    );
}

#[test]
fn mitochondrial_places_are_the_same_on_both_builds() {
    let typed = "Position\tn\nchrM:m.3243A>G\t1\n";
    assert_eq!(status(&answered(&[], typed)), ["ok"]);
}

#[test]
fn an_accession_of_the_other_build_says_which_option_helps() {
    let typed = "Variant\tn\nNC_000007.13:g.140453136A>T\t1\nNC_000007.14:g.140753336A>T\t2\n";
    let (out, _) = ask(recorded, &["--assembly", "GRCh38", "-"], typed.as_bytes());
    let found = rows(&out, '\t');
    assert_eq!(status(&found), ["not_read", "ok"], "{}", text(&out.stderr));
    assert!(found[0]["hgvs_note"].contains("--assembly GRCh37"));
}

#[test]
fn chromosome_accessions_keep_the_build_of_each_row() {
    let names = [
        "NC_000007.13:g.140453136A>T",
        "NM_004333.6:c.1799T>A",
        "NC_000007.14:g.140753336A>T",
        "NC_000007.13(NM_004333.6):c.1799T>A",
    ];
    let typed = format!("Variant\n{}\n", names.join("\n"));
    let (out, _) = ask(recorded, &["--dry-run", "-"], typed.as_bytes());
    let expected = names
        .iter()
        .enumerate()
        .map(|(i, name)| format!("{}\t{name}\t\n", i + 2))
        .collect::<String>();
    assert_eq!(text(&out.stdout), format!("row\tname\tnote\n{expected}"));
}
