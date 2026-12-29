//! Rows and tables that can't be read, and a service that fails.

use super::{PEOPLE, answered, ask, recorded, refused, rows, text};
use serde_json::{Value, json};

#[test]
fn a_transcript_that_we_chose_is_to_check_unless_the_protein_agrees() {
    let found = answered(
        &[],
        "Gene\tcDNA\tProtein\nKRAS\tc.34G>A\t\nKRAS\tc.34G>A\tp.Gly12Ser\nKRAS\tc.34G>A\tp.(Gly12Asp)\nKRAS\tc.34G>A\tp.?\n",
    );
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(status, ["check", "ok", "not_read", "check"]);
    assert_eq!(
        found[0]["hgvs_note"],
        "The table names no transcript, so this is on NM_004985.5, the gene's default one, and nothing confirms it."
    );
    assert_eq!(
        found[1]["hgvs_note"],
        "The table names no transcript, so this is on NM_004985.5, the gene's default one, and the protein change agrees."
    );
    assert!(
        found[2]["hgvs_note"]
            .starts_with("On NM_004985.5, this change gives p.(Gly12Ser), not p.(Gly12Asp).")
    );
}

/// In a real table with Ensembl transcripts, 7 of 10 answers that nothing confirmed were another
/// variant, and 1 of 52 whose protein change agreed. That gene repeats itself, and the same names
/// fit it twice.
#[test]
fn another_transcript_than_the_named_one_is_at_best_to_check() {
    let typed = "Gene\tTranscript\tcDNA\tProtein\nKRAS\tENST00000256078.10\tc.34G>A\t\nKRAS\tNM_004985\tc.34G>A\t\nKRAS\tNM_033360\tc.34G>A\t\nKRAS\tENST00000256078.10\tc.34G>A\tp.Gly12Ser\n";
    let found = answered(&[], typed);
    let expected = [
        (
            "not_read",
            "The table names ENST00000256078.10, which can't be looked up, and nothing confirms that NM_004985.5, the gene's default one, gives the same variant.",
            "",
        ),
        (
            "check",
            "The table names NM_004985 without a version, so this is on NM_004985.5, and nothing confirms it.",
            "12584",
        ),
        (
            "not_read",
            "The table names NM_033360 without a version, and nothing confirms that NM_004985.5, the gene's default one, gives the same variant.",
            "",
        ),
        (
            "check",
            "The table names ENST00000256078.10, which can't be looked up, so this is on NM_004985.5, the gene's default one, and the protein change agrees. Another variant can have the same names there.",
            "12584",
        ),
    ];
    for (row, (status, note, id)) in found.iter().zip(expected) {
        assert_eq!(
            (
                &*row["hgvs_status"],
                &*row["hgvs_note"],
                &*row["clinvar_id"]
            ),
            (status, note, id)
        );
        assert_eq!(row["hgvs_g"].is_empty(), id.is_empty());
    }
}

#[test]
fn a_gene_that_became_a_date_is_never_guessed() {
    let found = answered(
        &[],
        "Gene\tcDNA\nKRAS\tc.34G>A\n2-Sep\tc.35G>A\n2024-03-01 00:00:00\tc.35G>A\n",
    );
    for (row, date) in found.iter().skip(1).zip(["2-Sep", "2024-03-01 00:00:00"]) {
        assert_eq!(row["hgvs_status"], "not_read");
        assert_eq!(
            row["hgvs_note"],
            format!(
                "The gene is the date {date}, which a spreadsheet makes of names such as SEPT2 or MARCH1."
            )
        );
    }
}

#[test]
fn a_cell_without_a_change_says_so_and_so_does_an_empty_one() {
    let found = answered(
        &[],
        "Gene\tcDNA\nKRAS\tc.34G>A\nKRAS\texon 2 deletion\nKRAS\t\nKRAS\t-\nKRAS\tcDNA\n",
    );
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(
        status,
        [
            "check",
            "not_read",
            "no_variant",
            "no_variant",
            "no_variant"
        ]
    );
    assert_eq!(
        found[1]["hgvs_note"],
        "The cell holds no change such as c.76A>T."
    );
}

#[test]
fn a_protein_change_alone_is_never_answered_with_one_dna_change() {
    let found = proteins(&["BRAF V600E"]);
    let row = &found[0];
    assert_eq!(
        (
            &*row["hgvs_status"],
            &*row["hgvs_c"],
            &*row["hgvs_g"],
            &*row["clinvar_id"]
        ),
        ("check", "", "", "")
    );
    assert_eq!(
        (&*row["hgvs_gene"], &*row["hgvs_p"]),
        ("BRAF", "NP_004324.2:p.(Val600Glu)")
    );
    assert_eq!(
        row["hgvs_note"],
        "The table gives only the protein change, and 2 DNA changes can give it: NM_004333.6:c.1799T>A, NM_004333.6:c.1799_1800delinsAA."
    );
}

/// The rows of a table of proteins, answered as the service answers each name.
fn proteins(names: &[&str]) -> Vec<std::collections::BTreeMap<String, String>> {
    let real: Value =
        serde_json::from_str(include_str!("../../../../conformance/search/replies.json")).unwrap();
    let service = |call: &hgvs_loopback::Call| {
        if call.path != "/search" {
            return recorded(call);
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let real = &real[asked["assembly"].as_str().unwrap_or("GRCh38")];
        let of = |name: &Value| {
            // The command writes `p.` before a change from a column of proteins.
            let recorded = name.as_str().unwrap().replace("p.", "");
            let mut row = real["single"][&recorded]["reply"].clone();
            // They stand once for the whole list.
            for once in ["assembly", "releases", "canonical_set"] {
                row.as_object_mut().unwrap().remove(once);
            }
            row["input"] = name.clone();
            row
        };
        let asked = asked["variants"].as_array().unwrap().iter();
        let mut reply = real["paper"]["reply"].clone();
        reply["results"] = asked.map(of).collect();
        // The two recordings are of different days.
        reply["releases"] = super::RECORDED["search"]["releases"].clone();
        (200, reply.to_string(), Vec::new())
    };
    let cells: Vec<_> = names.iter().map(|name| name.replace(' ', "\t")).collect();
    let typed = format!("Gene\tProtein\n{}\n", cells.join("\n"));
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    rows(&out, '\t')
}

#[test]
fn one_note_for_both_older_meanings_of_x() {
    let note = &proteins(&["SERPINA1 K217X"])[0]["hgvs_note"];
    assert_eq!(
        note.matches("A paper with an older count may mean").count(),
        1,
        "{note}"
    );
    assert!(
        note.contains("SERPINA1 K241* (ClinVar: germline:Pathogenic) or SERPINA1 K241."),
        "{note}"
    );
}

/// Every row of such a table is to check, so what is so for one alone has to come first.
#[test]
fn the_one_row_with_another_meaning_says_so_first() {
    const PLAIN: [&str; 5] = [
        "BRAF V600E",
        "SHOX R168W",
        "TP53 G187S",
        "CFTR F508del",
        "CRLF2 F232C",
    ];
    let usual = "The table gives only the protein change, and ";
    for (name, said, read_as) in [
        // It fits today, and ClinVar doesn't list it for the other one.
        (
            "SOD1 V119L",
            "A paper with an older count may mean SOD1 V120L (ClinVar: germline:Pathogenic/Likely pathogenic). ",
            "",
        ),
        (
            "HBB E6V",
            "This number isn't today's. Counted without the first amino acid, the name is HBB E7V, and ClinVar lists it so. ",
            "HBB E7V",
        ),
        (
            "SOD1 V148I",
            "ClinVar doesn't list that name, so check the number in your source. It isn't today's. Counted without the first amino acid, the name is SOD1 V149I. ",
            "SOD1 V149I",
        ),
        (
            "COL1A1 G85R",
            "This number isn't today's. ClinVar lists G85R as another name for COL1A1 G263R. ",
            "COL1A1 G263R",
        ),
    ] {
        let mut names: Vec<_> = PLAIN.iter().copied().cycle().take(19).collect();
        names.insert(12, name);
        let found = proteins(&names);
        assert_eq!(found.len(), 20);
        for (at, row) in found.iter().enumerate() {
            assert_eq!(row["hgvs_status"], "check");
            let note = &row["hgvs_note"];
            if at == 12 {
                assert!(note.starts_with(&format!("{said}{usual}")), "{note}");
                assert_eq!(row["hgvs_read_as"], read_as);
            } else {
                assert!(note.starts_with(usual), "{note}");
                assert_eq!(row["hgvs_read_as"], "");
            }
        }
    }
}

#[test]
fn many_wrong_bases_fail_the_command_and_still_give_the_table() {
    let typed = "Gene\tcDNA\nKRAS\tc.34T>A\nKRAS\tc.35T>A\nKRAS\tc.37T>A\nKRAS\tc.34G>A\n";
    let (out, _) = ask(recorded, &["-"], typed.as_bytes());
    assert_eq!((out.status.code(), rows(&out, '\t').len()), (Some(1), 4));
    assert!(
        text(&out.stderr).contains("3 of 4 variants don't have the reference's bases."),
        "{}",
        text(&out.stderr)
    );
    let one = "Gene\tcDNA\nKRAS\tc.34T>A\nKRAS\tc.34G>A\n";
    let code = |args: &[&str]| ask(recorded, args, one.as_bytes()).0.status.code();
    assert_eq!(
        (code(&["-"]), code(&["-", "--fail-on-item-error"])),
        (Some(0), Some(1))
    );
}

#[test]
fn a_service_that_fails_in_the_middle_leaves_no_half_table() {
    let service = |call: &hgvs_loopback::Call| match &*call.path {
        "/annotate" => (500, String::new(), Vec::new()),
        _ => recorded(call),
    };
    let (out, _) = ask(service, &["-", "--max-retries", "0"], PEOPLE.as_bytes());
    assert_eq!((out.status.code(), text(&out.stdout)), (Some(4), ""));
    assert!(
        text(&out.stderr).contains("No table was written."),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_service_without_gnomad_is_said() {
    let service = |call: &hgvs_loopback::Call| {
        let (status, body, head) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        for build in reply["assemblies"].as_array_mut().into_iter().flatten() {
            build["releases"].as_object_mut().unwrap().remove("gnomad");
            for list in ["sources", "fields"] {
                let list = build[list].as_array_mut().unwrap();
                list.retain(|name| !name.as_str().unwrap().starts_with("gnomad"));
            }
        }
        (status, reply.to_string(), head)
    };
    let (out, calls) = ask(service, &["-"], PEOPLE.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(calls.iter().all(|call| call.path != "/annotate"));
    assert!(text(&out.stderr).contains(
        "The service has no gnomAD frequencies for GRCh38, so that column says \"not available\"."
    ));
}

#[test]
fn a_frequency_of_nothing_seen_reads_differently_from_nothing_known() {
    let found = answered(
        &[],
        "Gene\tcDNA\nCFTR\tc.1521_1523del\nCFTR\tc.1521_1523delCTTinsA\n",
    );
    let shares: Vec<_> = found
        .iter()
        .map(|row| row["gnomad_frequency"].as_str())
        .collect();
    assert_eq!(shares, ["0.0123531", "not covered"]);
    let service = |call: &hgvs_loopback::Call| {
        let (status, body, head) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        if call.path == "/annotate" {
            reply["results"][0]["gnomad"] = json!({"status": "not_seen"});
        }
        (status, reply.to_string(), head)
    };
    let (out, _) = ask(service, &["-"], b"Gene\tcDNA\nKRAS\tc.34G>A\n");
    assert_eq!(rows(&out, '\t')[0]["gnomad_frequency"], "not seen");
}

#[test]
fn a_cell_of_ours_never_runs_as_a_formula() {
    let service = |call: &hgvs_loopback::Call| {
        let (status, body, head) = recorded(call);
        (status, body.replace("\"Benign\"", "\"=1+1\""), head)
    };
    let (out, _) = ask(
        service,
        &["-"],
        b"Gene\tcDNA\tNote\nBRCA2\tc.68-7T>A\t=2+2\n",
    );
    let row = &rows(&out, '\t')[0];
    assert_eq!((&*row["clinvar_class"], &*row["Note"]), ("'=1+1", "=2+2"));
}

#[test]
fn files_that_are_no_table_are_refused_with_what_to_do() {
    for (given, says) in [
        (&b""[..], "empty"),
        (
            b"Gene\tNote\nKRAS\tnew\n",
            "no column with DNA or protein changes",
        ),
        (b"\xff\xfeG\0e\0", "UTF-8"),
    ] {
        let said = refused(&["-"], given);
        assert!(said.contains(says), "{said}");
    }
    for args in [
        &["--json", "-"][..],
        &["--tsv", "-"],
        &["--format", "json", "-"],
        &["--format", "tsv", "-"],
        &["--format", "text", "-"],
    ] {
        assert!(
            refused(args, b"Gene\tcDNA\nKRAS\tc.34G>A\n").contains("same kind of table"),
            "{args:?}"
        );
    }
}

#[test]
fn old_transcript_versions_point_to_the_older_build() {
    let service = |call: &hgvs_loopback::Call| {
        let (status, body, head) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        if call.path == "/search" {
            reply["results"][0] = json!({"status": "error", "input": "NM_004985.5:c.34G>A", "error": {
                "code": "not_found",
                "message": "No matching transcript placement or protein was found on GRCh38."
            }});
        }
        (status, reply.to_string(), head)
    };
    let typed = "Transcript\tcDNA\nNM_004985.5\tc.34G>A\n";
    let (out, _) = ask(service, &["-"], typed.as_bytes());
    let said = text(&out.stderr);
    assert!(said.contains("1 change is on a transcript that the service doesn't have on GRCh38. Papers on GRCh37 use older versions, so try --assembly GRCh37."), "{said}");
}

#[test]
fn several_transcripts_in_one_cell_are_said() {
    let typed = "Gene\tTranscript\tcDNA\nKRAS\tNM_004985.5, NM_033360.4\tc.34G>A\nKRAS\tNM_033360.4, NM_001369786.1\tc.34G>A\n";
    let found = answered(&[], typed);
    let note = "The table names several transcripts, and this is on one of them, NM_004985.5, the gene's default one.";
    assert_eq!(
        (&*found[0]["hgvs_status"], &*found[0]["hgvs_note"]),
        ("check", note)
    );
    let note = "The table names several transcripts, NM_033360.4, NM_001369786.1, and nothing confirms that NM_004985.5, the gene's default one, gives the same variant.";
    assert_eq!(
        (&*found[1]["hgvs_status"], &*found[1]["hgvs_note"]),
        ("not_read", note)
    );
}

#[test]
fn oversized_reply_in_table_advises_hgvs_batch_size_not_cli_flag() {
    let oversized = format!("{{\"results\":[]}}{}", " ".repeat(8 * 1024 * 1024 + 512));
    let service = |call: &hgvs_loopback::Call| {
        if call.path == "/search" {
            return (200, oversized.clone(), Vec::new());
        }
        recorded(call)
    };
    let typed = b"Gene\tcDNA\nKRAS\tc.34G>A\nBRAF\tc.1799T>A\n";
    let dir = std::env::temp_dir().join(format!("hgvs-table-batch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("file.toml");
    std::fs::write(&cfg, "batch_size = 2\n").unwrap();
    let cfg_s = cfg.to_str().unwrap();
    // Separate profile-only file so profile batch_size cannot be masked by a base-file setting.
    let prof_cfg = dir.join("prof.toml");
    std::fs::write(&prof_cfg, "[profiles.small]\nbatch_size = 2\n").unwrap();
    let prof_s = prof_cfg.to_str().unwrap();

    for (label, extra, env_val, want_file) in [
        ("env", &[][..], Some("2"), false),
        ("file", &["--config", cfg_s][..], None, true),
        (
            "profile",
            &["--config", prof_s, "--profile", "small"][..],
            None,
            true,
        ),
        ("env_over_file", &["--config", cfg_s][..], Some("2"), false),
    ] {
        let (out, _) = hgvs_loopback::serve(service, |url| {
            let mut cmd = crate::command();
            cmd.args(["--url", url])
                .args(extra)
                .args(["table", "-"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            if let Some(v) = env_val {
                cmd.env("HGVS_BATCH_SIZE", v);
            }
            let mut child = cmd.spawn()?;
            std::io::Write::write_all(&mut child.stdin.take().unwrap(), typed)?;
            child.wait_with_output()
        })
        .unwrap();
        assert_eq!(out.status.code(), Some(4), "{label}");
        assert!(out.stdout.is_empty(), "{label}");
        let said = text(&out.stderr);
        let setting = if want_file {
            "batch_size or HGVS_BATCH_SIZE"
        } else {
            "HGVS_BATCH_SIZE"
        };
        let want_error = format!(
            "response_too_large: Service reply exceeded the 8388608-byte limit. \
             Send fewer variants at once (lower {setting}). No table was written."
        );
        let lines: Vec<_> = said.lines().collect();
        assert_eq!(
            lines,
            [
                "Headings: row 1. Gene: 'Gene' (1). DNA change: 'cDNA' (2).",
                want_error.as_str(),
            ],
            "{label}: unexpected stderr:\n{said}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn protein_alternatives_name_every_change_without_choosing_one() {
    let service = |call: &hgvs_loopback::Call| {
        if call.path != "/search" {
            return recorded(call);
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let mut reply = super::RECORDED["search"].clone();
        reply["results"] = asked["variants"].as_array().unwrap().iter().map(|input| {
            let reading = |name: &str, cdna: &str| {
                let changes = if cdna.is_empty() { json!([]) } else {
                    json!([{"canonical":true,"transcript":"NM_000125.4","hgvs_c":cdna,"hgvs_p":name,"bases_changed":1}])
                };
                json!({"means":if cdna.is_empty() {"no_codon"} else {"substitution"},"variant":name,"gene":"ESR1","changes":changes})
            };
            let second = if input == "ESR1 p.Y537C/U/S" {
                reading("ESR1 Y537U", "")
            } else {
                reading("ESR1 Y537N", "NM_000125.4:c.1609T>A")
            };
            json!({"input":input,"status":"ok","readings":[reading("ESR1 Y537C","NM_000125.4:c.1610A>G"), second, reading("ESR1 Y537S","NM_000125.4:c.1610A>C")]})
        }).collect();
        (200, reply.to_string(), vec![])
    };
    let (out, calls) = ask(
        service,
        &["-"],
        b"Gene\tProtein\nESR1\tY537C/N/S\nESR1\tp.Tyr537Cys/Asn/Ser\nESR1\tY537C/U/S\n",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let found = rows(&out, '\t');
    assert_eq!(
        super::sent(&calls),
        [
            "ESR1 p.Y537C/N/S",
            "ESR1 p.Tyr537Cys/Asn/Ser",
            "ESR1 p.Y537C/U/S"
        ],
        "{found:?}"
    );
    assert_eq!(found.len(), 3);
    for row in &found {
        assert_eq!(row["hgvs_status"], "check");
        assert_eq!(row["hgvs_read_as"], "");
        assert_eq!(row["hgvs_p"], "");
        let note = &row["hgvs_note"];
        if row["Protein"] == "Y537C/U/S" {
            assert!(note.starts_with("This name lists ESR1 Y537C, ESR1 Y537U and ESR1 Y537S. No codon gives ESR1 Y537U."), "{note}");
        } else {
            assert!(
                note.starts_with("This name lists ESR1 Y537C, ESR1 Y537N and ESR1 Y537S."),
                "{note}"
            );
        }
    }
}
