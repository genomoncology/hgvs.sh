//! The warning belongs to one record or transcript, even in a list of possible changes.

use super::elsewhere::{ask, table};
use super::notes;
use hgvs_loopback::Call;
use serde_json::Value;
use std::sync::LazyLock;

static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../conformance/warnings.json")).unwrap()
});

const TUMOR: &str = "28 of 44 submissions: somatic, not inherited";
/// The same where the ClinVar record isn't named beside it.
const OF_RECORD: &str = "ClinVar 13652: 28 of 44 submissions: somatic, not inherited";
const NEAR: &str = "2 bases from a splice site";
const DNA: &str = "NM_006218.4:c.3140A>G\nNM_000157.4:c.1226A>G\nNM_000116.5:c.590G>T\nNM_012203.2:c.866_867del\n";

fn recorded(call: &Call) -> (u16, String, Vec<(String, String)>) {
    if call.path == "/info" {
        return super::elsewhere::recorded(call);
    }
    notes::answer(&RECORDED, call)
}

fn told(args: &[&str], input: &str) -> String {
    let (out, _) = ask(recorded, &[args, &["--assembly", "GRCh37"]].concat(), input);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn warnings_travel_with_their_own_name_and_listing() {
    for command in ["annotate", "search"] {
        let text = told(&[command, "-"], DNA);
        for (name, expected) in DNA.lines().zip([
            TUMOR,
            NEAR,
            "TAZ is TAFAZZIN today",
            "1 base from a splice site",
        ]) {
            let mut lines = text.lines().filter(|line| line.contains(expected));
            assert!(
                lines.next().is_some_and(|line| line.starts_with(name)),
                "{text}"
            );
            assert_eq!(lines.next(), None);
        }
        let text = told(&["--tsv", command, "-"], DNA);
        let rows = table(&text);
        assert!(rows[0]["note"].contains(TUMOR));
        assert!(!text.lines().skip(2).any(|line| line.contains(TUMOR)));
        assert!(rows[1]["note"].contains(NEAR));
        assert!(rows[2]["note"].contains("TAZ is TAFAZZIN today"));
        assert!(rows[3]["note"].contains("1 base from a splice site"));
        assert!(rows[3]["note"].contains("162020"));
        assert_eq!(rows[3]["clinvar.records.variant_id"], "3359187");
    }
}

#[test]
fn warnings_belong_to_individual_dna_candidates() {
    let text = told(&["search", "PIK3CA p.H1047R"], "");
    assert!(
        text.lines()
            .any(|line| line.contains("c.3140A>G") && line.contains(TUMOR))
    );
    let text = told(
        &["--tsv", "search", "-"],
        "PIK3CA p.H1047R\nGBA1 p.N409S\nTAFAZZIN p.G197V\n",
    );
    let rows = table(&text);
    for row in &rows {
        assert_eq!(
            row["note"].contains(TUMOR),
            row["hgvs_c"] == "NM_006218.4:c.3140A>G"
        );
    }
    assert!(rows[6]["note"].contains(NEAR));
    assert!(rows[7]["note"].contains("1 base from a splice site"));
    assert!(rows[12]["note"].contains("TAZ is TAFAZZIN today"));
}

#[test]
fn warnings_do_not_change_the_verdict() {
    let text = told(
        &["table", "-"],
        "Variant\tACMG\nNM_006218.4:c.3140A>G\tPathogenic\nNM_006218.4:c.3140A>G\tBenign\n",
    );
    let rows = table(&text);
    for (row, differs) in rows.iter().zip(["no", "yes"]) {
        assert_eq!(row["clinvar_class"], "Pathogenic");
        assert_eq!(row["clinvar_differs"], differs);
        assert_eq!(row["hgvs_status"], "ok");
        assert!(row["hgvs_note"].contains(TUMOR), "{text}");
    }
    assert_eq!(rows.len(), 2);
}

const VCF: &str = "##fileformat=VCFv4.2\n##reference=GRCh37\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n3\t178952085\t.\tA\tG,C\t.\t.\t.\n1\t155205634\t.\tT\tC\t.\t.\t.\n9\t37436656\t.\tAGT\tA\t.\t.\t.\nX\t153648377\t.\tG\tT\t.\t.\t.\n";

const CHOSEN: &str = "gene,consequence,clinvar,clinvar.records.classifications,clinvar.status";

#[test]
fn warnings_leave_the_original_vcf_values_alone() {
    let plain = told(&["--tsv", "vcf", "-", "--columns", CHOSEN], VCF);
    // These five columns on the same replies before warnings were printed.
    assert_eq!(
        plain,
        concat!(
            "gene\tconsequence\tclinvar\tclinvar.records.classifications\tclinvar.status\n",
            "PIK3CA\tmissense\tPathogenic\tgermline:Pathogenic&somatic_clinical_impact:Tier I - Strong&oncogenicity:Oncogenic\t\n",
            "PIK3CA\tmissense\t\t\tno_match\n",
            "GBA\tmissense\tPathogenic/Likely pathogenic; risk factor\tgermline:Pathogenic/Likely pathogenic; risk factor\t\n",
            "GRHPR\tframeshift\tPathogenic\tgermline:Pathogenic\t\n",
            "TAZ\tmissense\t\t\tno_match\n"
        )
    );
    let full = told(&["--tsv", "vcf", "-"], VCF);
    assert!(full.lines().next().unwrap().ends_with("\twarnings"));
    let chosen = told(
        &[
            "--tsv",
            "vcf",
            "-",
            "--columns",
            &format!("{CHOSEN},warnings"),
        ],
        VCF,
    );
    let all = table(&full);
    let few = table(&chosen);
    let only = told(&["--tsv", "vcf", "-", "--columns", "warnings"], VCF);
    let notes = table(&only);
    assert_eq!(notes.len(), all.len());
    for (i, expected) in table(&plain).iter().enumerate() {
        for field in CHOSEN.split(',') {
            assert_eq!(few[i][field], expected[field]);
            if field != "clinvar" {
                assert_eq!(all[i][field], expected[field]);
            }
        }
        assert_eq!(few[i]["warnings"], all[i]["warnings"]);
        assert_eq!(notes[i]["warnings"], all[i]["warnings"]);
    }
    assert_eq!(all[0]["warnings"], OF_RECORD);
    assert_eq!(all[1]["warnings"], "");
    assert!(all[2]["warnings"].contains("GBA is GBA1 today."));
    assert!(all[2]["warnings"].contains(NEAR));
    assert!(all[3]["warnings"].contains("1 base from a splice site"));
    assert!(all[3]["warnings"].contains("162020"));
    assert_eq!(all[4]["warnings"], "TAZ is TAFAZZIN today.");
    let json = told(&["vcf", "-"], VCF);
    let alts: Vec<_> = json
        .lines()
        .flat_map(|line| {
            serde_json::from_str::<Value>(line).unwrap()["alts"]
                .as_array()
                .unwrap()
                .clone()
        })
        .collect();
    for (alt, row) in alts.iter().zip(&all) {
        assert_eq!(alt["warnings"], row["warnings"]);
    }
    assert_eq!(alts.len(), all.len());
}

#[test]
fn warnings_left_out_count_only_printed_lines() {
    for (columns, filter, count) in [
        ("clinvar", "clinvar = Pathogenic", 2),
        ("gene,consequence", "position = 155205634", 1),
        ("clinvar,warnings", "clinvar = Pathogenic", 0),
        ("clinvar", "alt = C and position = 178952085", 0),
    ] {
        let (out, calls) = ask(
            recorded,
            &[
                "vcf",
                "-",
                "--assembly",
                "GRCh37",
                "--out-format",
                "tsv",
                "--columns",
                columns,
                "--filter",
                filter,
                "--quiet",
            ],
            VCF,
        );
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        let mut batches = calls.iter().filter(|c| c.path == "/annotate");
        let body: Value = serde_json::from_str(&batches.next().unwrap().body).unwrap();
        assert!(batches.next().is_none());
        if columns == "gene,consequence" {
            assert_eq!(
                body["fields"],
                serde_json::json!(["names.gene", "names.consequence"])
            );
            assert_eq!(
                body["variants"],
                serde_json::json!(["chr1|155205634|T|C|GRCh37"])
            );
        }
        if count == 0 {
            assert!(!err.contains(",warnings"), "{err}");
            continue;
        }
        assert!(err.contains(&format!("{count} row")), "{err}");
        assert!(err.contains(if count == 1 { NEAR } else { TUMOR }), "{err}");
        assert_eq!(
            err.matches(&format!("--columns {columns},warnings"))
                .count(),
            1,
            "{err}"
        );
    }
}

#[test]
fn warnings_on_a_map_share_stderr_with_the_reading() {
    let mut reply: Value = serde_json::from_str(include_str!(
        "../../../../conformance/map/to-transcript.json"
    ))
    .unwrap();
    reply["from_splice_site"] = 2.into();
    reply["read_as"] = serde_json::json!({"name":reply["input"],"assembly":"GRCh38","assembly_from":"request","chose_default_transcript":false,"said":["X was read as a stop."]});
    let input = reply["input"].as_str().unwrap();
    let (out, _) = ask(|_| (200, reply.to_string(), vec![]), &["g-to-c", input], "");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{}\n", reply["hgvs_c"].as_str().unwrap())
    );
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("X was read as a stop.") && err.contains(NEAR),
        "{err}"
    );
}

#[test]
fn warnings_on_a_transcript_do_not_spread_to_its_neighbour() {
    let mut reply = RECORDED["annotate"]["GRCh37"].clone();
    let mut one = reply["results"][1].clone();
    let quiet = reply["results"][0]["names"][0].clone();
    one["names"].as_array_mut().unwrap().push(quiet);
    reply.as_object_mut().unwrap().remove("results");
    reply
        .as_object_mut()
        .unwrap()
        .extend(one.as_object().unwrap().clone());
    let input = one["input"].as_str().unwrap();
    let (out, _) = ask(
        |_| (200, reply.to_string(), vec![]),
        &["--tsv", "annotate", input, "--assembly", "GRCh37"],
        "",
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let rows = table(&text);
    assert!(rows[0]["note"].contains(NEAR) && rows[0]["note"].contains("GBA1"));
    assert_eq!(rows[1]["note"], "");
}

#[test]
fn warnings_requested_by_field_are_kept_in_vcf_output() {
    let vcf = VCF;
    let fields = "names.gene_today,names.from_splice_site,clinvar.records.somatic_only,clinvar.listed_by_name";
    let text = told(
        &["vcf", "-", "--out-format", "vcf", "--fields", fields],
        vcf,
    );
    let rows: Vec<_> = text.lines().filter(|line| !line.starts_with('#')).collect();
    assert!(rows[0].contains("HGVS_clinvar_records_somatic_only=28%20of%2044%20submissions:%20somatic%2C%20not%20inherited,."), "{text}");
    assert!(rows[1].contains("HGVS_names_gene_today=GBA1"));
    assert!(rows[1].contains("HGVS_names_from_splice_site=2"));
    assert!(rows[2].contains("162020") && rows[2].contains("c.866_867del"));
    let only = told(
        &[
            "--tsv",
            "vcf",
            "-",
            "--fields",
            "clinvar.records.somatic_only",
        ],
        vcf,
    );
    assert_eq!(table(&only)[0]["warnings"], OF_RECORD);
    assert_eq!(table(&only)[0]["clinvar.status"], "");
}

#[test]
fn warnings_in_a_protein_table_name_the_candidate_without_picking_it() {
    let text = told(
        &["table", "-"],
        "Gene\tProtein\nPIK3CA\tH1047R\nGBA1\tN409S\nTAFAZZIN\tG197V\n",
    );
    let rows = table(&text);
    assert!(
        rows[0]["hgvs_note"].contains(&format!("NM_006218.4:c.3140A>G: {OF_RECORD}.")),
        "{text}"
    );
    assert_eq!(text.matches(TUMOR).count(), 1);
    assert!(rows[1]["hgvs_note"].contains(&format!(
        "NM_000157.4:c.1226A>G and NM_000157.4:c.1226_1227inv: {NEAR}"
    )));
    assert!(rows[2]["hgvs_note"].contains("TAZ is TAFAZZIN today"));
    for row in rows {
        assert_eq!(row["clinvar_class"], "");
        assert_eq!(row["hgvs_status"], "check");
    }
}

fn filtered(line: &str) -> String {
    told(
        &[
            "--tsv",
            "vcf",
            "-",
            "--columns",
            "gene,consequence",
            "--filter",
            line,
        ],
        VCF,
    )
}

#[test]
fn both_gene_names_find_the_same_unchanged_rows() {
    let rows = "gene\tconsequence\nGBA\tmissense\nTAZ\tmissense\n";
    for line in [
        "gene in (GBA, TAZ)",
        "gene in (gba1, TAFAZZIN)",
        "gene = GBA1 or gene = TAZ",
    ] {
        assert_eq!(filtered(line), rows, "{line}");
    }
    assert_eq!(
        filtered("gene = GBA1 and gene != GBA"),
        "gene\tconsequence\n"
    );
}

#[test]
fn only_absent_genes_are_reported() {
    let (out, _) = ask(
        recorded,
        &[
            "--json",
            "vcf",
            "-",
            "--assembly",
            "GRCh37",
            "--filter",
            "gene in (GBA, GBA1, TAFAZZIN, TP53)",
        ],
        VCF,
    );
    let summary: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(summary["genes_not_found"], serde_json::json!(["TP53"]));
}

#[test]
fn why_finds_the_row_by_todays_name() {
    let data: Value =
        serde_json::from_str(&told(&["--json", "vcf", "-", "--why", "GBA1"], VCF)).unwrap();
    assert_eq!(data["variants"][0]["row"], 2, "{data}");
}

#[test]
fn the_gene_in_the_table_can_be_todays() {
    let text = told(
        &["table", "-"],
        "Gene\tVariant\nGBA1\tNM_000157.4:c.1226A>G\nGBA\tNM_000157.4:c.1226A>G\nGBAP1\tNM_000157.4:c.1226A>G\n",
    );
    let rows = table(&text);
    assert_eq!(rows[0]["hgvs_status"], "ok", "{text}");
    assert_eq!(rows[0]["hgvs_note"], rows[1]["hgvs_note"]);
    assert!(rows[0]["hgvs_note"].contains("GBA is GBA1 today."));
    assert_eq!(rows[2]["hgvs_status"], "check");
    assert!(rows[2]["hgvs_note"].contains("The table says GBAP1, but this is in GBA."));
}

#[test]
fn a_second_effect_matches_by_word_name_and_code() {
    for term in ["splice_region", "splice_region_variant", "SO:0001630"] {
        assert_eq!(
            filtered(&format!("consequence = \"{term}\"")),
            "gene\tconsequence\nGBA\tmissense\nGRHPR\tframeshift\n"
        );
    }
    assert_eq!(
        filtered("consequence = splice_region and consequence = missense"),
        "gene\tconsequence\nGBA\tmissense\n"
    );
}

#[test]
fn counts_use_the_main_effect_within_a_filter() {
    let text = told(
        &[
            "--json",
            "vcf",
            "-",
            "--counts",
            "--filter",
            "gene = GBA1 or consequence = splice_region",
        ],
        VCF,
    );
    let charts: Vec<Value> = serde_json::from_str(&text).unwrap();
    let counts: Vec<_> = charts
        .iter()
        .filter(|row| row["group"] == "effects")
        .map(|row| {
            (
                row["part"].as_str().unwrap(),
                row["count"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        [
            ("total", 2),
            ("missense", 1),
            ("frameshift", 1),
            ("nonsense", 0),
            ("splice_site", 0),
            ("synonymous", 0),
            ("other", 0),
            ("notCounted", 0),
            ("unknown", 0)
        ]
    );
}

fn effects(terms: &[&str], retained: bool, expected: &str) {
    let batch: Value =
        serde_json::from_str(include_str!("../../../../conformance/effects.json")).unwrap();
    let mut replies = serde_json::json!({"annotate":{"GRCh37": batch}});
    let mut input = VCF.lines().take(3).collect::<Vec<_>>().join("\n");
    input.push('\n');
    for row in replies["annotate"]["GRCh37"]["results"]
        .as_array_mut()
        .unwrap()
    {
        let parts: Vec<_> = row["input"].as_str().unwrap().split('|').collect();
        input += &format!(
            "{}\t{}\t.\t{}\t{}\t.\t.\t.\n",
            &parts[0][3..],
            parts[1],
            parts[2],
            parts[3]
        );
        if retained && row["names"][0]["gene"] == "TP53" {
            row["names"][0]["so_terms"] = serde_json::json!(["SO:0001567"]);
        }
    }
    for term in terms {
        let (out, _) = ask(
            |call| notes::answer(&replies, call),
            &[
                "--tsv",
                "vcf",
                "-",
                "--assembly",
                "GRCh37",
                "--columns",
                "gene,consequence",
                "--filter",
                &format!("consequence = {term}"),
            ],
            &input,
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("gene\tconsequence\n{expected}")
        );
    }
}

#[test]
fn a_retained_stop_is_distinct_from_other_synonymous_changes() {
    let terms = ["SO:0001567", "stop_retained_variant", "stop_retained"];
    effects(&terms, true, "TP53\tsynonymous\n");
    effects(&terms, false, "");
    effects(
        &["synonymous"],
        true,
        "TP53\tsynonymous\nBRAF\tsynonymous\n",
    );
}

#[test]
fn protein_altering_matches_only_an_explicit_term() {
    effects(
        &["protein_altering_variant", "SO:0001818"],
        false,
        "BRAF\tcomplex_insertion\n",
    );
}

#[test]
fn a_gene_elsewhere_on_the_row_can_be_todays() {
    let text = told(
        &["table", "-", "--on", "NM_000157.4"],
        "cDNA\tComment\nc.1226A>G\tGBA1\nc.1226A>G\tTP53\n",
    );
    let rows = table(&text);
    assert_eq!(rows[0]["hgvs_status"], "ok", "{text}");
    assert_eq!(rows[1]["hgvs_status"], "check", "{text}");
}

#[test]
fn the_viewers_count_both_gene_names_and_one_effect() {
    use hgvs_sh::vcf::{Column, Held};
    let batch = &RECORDED["annotate"]["GRCh37"];
    let mut row = batch["results"][6].clone();
    row["assembly"] = batch["assembly"].clone();
    row["releases"] = batch["releases"].clone();
    let reply = serde_json::from_value(row).unwrap();
    assert_eq!(
        Held::in_reply(Column::Gene, &reply, false).texts,
        ["GBA", "GBA1"]
    );
    assert_eq!(
        Held::in_reply(Column::Consequence, &reply, false).texts,
        ["missense"]
    );
}
