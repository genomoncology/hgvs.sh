//! Changes that ClinVar has only together with others or as a haplotype, and protein changes that
//! agree on another transcript than the default one. The replies are a real service's.

use super::command;
use hgvs_loopback::{Call, serve};
use hgvs_sh::wants_path;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Output, Stdio};
use std::sync::LazyLock;

pub(super) static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../conformance/elsewhere/replies.json"
    ))
    .unwrap()
});

type Reply = (u16, String, Vec<(String, String)>);

const TOGETHER: &str = "ClinVar has this change only together with NM_020919.4:c.1821_1825dup, and no classification of its own. ClinVar record 208553 for this change, record 42138 for both together.";
const HAPLOTYPE: &str = "ClinVar has this change as the haplotype CYP2C19*10, classified for drug response. ClinVar record 39353 for the haplotype.";
/// The two changes, one at the same place that ClinVar doesn't have, and one with a record.
pub(super) const VCF: &str = "##fileformat=VCFv4.2
##reference=GRCh38
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO
chr2\t201723425\ttogether\tC\tA,G\t.\t.\t.
chr7\t140753336\tknown\tA\tT\t.\t.\t.
chr10\t94781858\thaplotype\tC\tT\t.\t.\t.
";

const TO_VCF: [&str; 4] = ["vcf", "-", "--out-format", "vcf"];

/// What the service says about itself, for replies that were recorded without gnomAD's frequencies. So
/// nothing asks for them.
pub(super) fn info_without_gnomad(recorded: &Value) -> Reply {
    let mut info = recorded["info"].clone();
    for build in info["assemblies"].as_array_mut().unwrap() {
        for part in ["sources", "fields"] {
            let parts = build[part].as_array_mut().unwrap();
            parts.retain(|part| !part.as_str().unwrap().starts_with("gnomad"));
        }
        build["releases"].as_object_mut().unwrap().remove("gnomad");
    }
    (200, info.to_string(), Vec::new())
}

/// Answer as the service did, and with one variant alone if a client asks for one.
pub(super) fn recorded(call: &Call) -> Reply {
    if call.path == "/info" {
        return info_without_gnomad(&RECORDED);
    }
    let asked: Value = serde_json::from_str(&call.body).unwrap();
    let mut reply = match &*call.path {
        "/annotate" => RECORDED["annotate"].clone(),
        "/search" => RECORDED["search"][asked["assembly"].as_str().unwrap_or("GRCh38")].clone(),
        path => panic!("{path} isn't recorded"),
    };
    let rows = reply["results"].take();
    let rows = rows.as_array().unwrap();
    // The check of a table asks for a change by its place, after it has searched for the name.
    let build = asked["assembly"].as_str().unwrap_or("GRCh38");
    let searched = RECORDED["search"][build]["results"].as_array().unwrap();
    let row = |name: &Value| {
        let own = super::row_of(name.as_str().unwrap());
        let by_name = rows.iter().find(|row| row["input"] == own);
        let by_place = || searched.iter().find(|row| row["hgvs_g"] == *name);
        let row = by_name.or_else(by_place);
        let mut row = row
            .unwrap_or_else(|| panic!("{name} isn't recorded"))
            .clone();
        row["input"] = name.clone();
        if call.path == "/annotate" {
            row.as_object_mut().unwrap().remove("read_as");
        }
        row
    };
    if let Some(names) = asked["variants"].as_array() {
        reply["results"] = names.iter().map(row).collect();
    } else {
        reply.as_object_mut().unwrap().remove("results");
        let row = row(&asked["variant"]);
        for (key, value) in row.as_object().unwrap() {
            reply[key] = value.clone();
        }
    }
    if call.path == "/annotate" {
        leave_out(&mut reply, &asked_fields(&asked));
    }
    (200, reply.to_string(), Vec::new())
}

/// The fields of a request. One without them gets what a service without summaries answers.
pub(super) fn asked_fields(asked: &Value) -> Vec<String> {
    let fields = Some(&asked["fields"]).filter(|fields| fields.is_array());
    let fields = fields.map(|fields| serde_json::from_value(fields.clone()).unwrap());
    fields.unwrap_or_else(|| ["names", "clinvar"].map(str::to_owned).to_vec())
}

/// Leave out what a request for these fields doesn't get.
pub(super) fn leave_out(reply: &mut Value, fields: &[String]) {
    let wants = |path: &str| wants_path(fields, path);
    let releases = reply["releases"].as_object_mut().unwrap();
    releases.retain(|part, _| wants(part));
    if !wants("names") {
        reply.as_object_mut().unwrap().remove("canonical_set");
    }
    let mut rows = match reply["results"].as_array_mut() {
        Some(rows) => rows.iter_mut().collect(),
        None => vec![reply],
    };
    for row in &mut rows {
        let row = row.as_object_mut().unwrap();
        row.retain(|key, _| match key.as_str() {
            "names" | "names_available" | "genes_without_canonical" => wants("names"),
            "clinvar" => wants("clinvar"),
            "gnomad" => wants("gnomad"),
            _ => true,
        });
        let names = row.get_mut("names").and_then(Value::as_array_mut);
        for name in names.into_iter().flatten() {
            name.as_object_mut().unwrap().retain(|key, _| {
                let always = ["transcript", "gene", "canonical", "hgvs_c", "error", "note"];
                always.contains(&key.as_str())
                    || key == "gene_today"
                    || (key == "from_splice_site"
                        && (wants("names.consequence") || wants("names.protein")))
                    || wants(&format!("names.{key}"))
            });
        }
        let records = row.get_mut("clinvar").and_then(|of| of.get_mut("records"));
        for record in records.and_then(Value::as_array_mut).into_iter().flatten() {
            record.as_object_mut().unwrap().retain(|key, _| {
                key == "variant_id"
                    || (key == "somatic_only" && wants("clinvar.records.classifications"))
                    || wants(&format!("clinvar.records.{key}"))
            });
            let entries = record.get_mut("classifications");
            for entry in entries.and_then(Value::as_array_mut).into_iter().flatten() {
                entry.as_object_mut().unwrap().retain(|key, _| {
                    let always = ["kind", "text"];
                    let path = format!("clinvar.records.classifications.{key}");
                    always.contains(&key.as_str()) || wants(&path)
                });
            }
        }
    }
}

/// The same service before it had the new fields.
pub(super) fn older(call: &Call) -> Reply {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for newer in ["only_together", "as_haplotype", "protein_agrees_on"] {
                    fields.remove(newer);
                }
                fields.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let (status, body, headers) = recorded(call);
    let mut reply = serde_json::from_str(&body).unwrap();
    strip(&mut reply);
    (status, reply.to_string(), headers)
}

pub(super) fn ask(
    service: impl Fn(&Call) -> Reply + Send + Sync,
    args: &[&str],
    typed: &str,
) -> (Output, Vec<Call>) {
    serve(service, |url| {
        let mut child = command()
            .args(["--url", url])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(typed.as_bytes())?;
        }
        child.wait_with_output()
    })
    .unwrap()
}

fn said(
    service: impl Fn(&Call) -> Reply + Send + Sync,
    args: &[&str],
    typed: &str,
) -> (String, String) {
    let (out, _) = ask(service, args, typed);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let (told, noted) = (text(out.stdout), text(out.stderr));
    assert_eq!(out.status.code(), Some(0), "{noted}");
    (told, noted)
}

fn about_clinvar(told: &str) -> Vec<&str> {
    let lines = told.lines().filter(|line| line.contains("ClinVar"));
    lines.collect()
}

#[test]
fn a_lookup_says_where_clinvar_has_the_change_instead() {
    for (name, wanted) in [
        ("NM_020919.4:c.3529G>T", TOGETHER),
        ("NM_020919.4:c.3529G>C", "ClinVar no match"),
        ("NM_000769.4:c.680C>T", HAPLOTYPE),
        (
            "NM_002116.8:c.448C>T",
            "ClinVar has this change only together with NM_002116.8:c.302A>G, NM_002116.8:c.307G>C, NM_002116.8:c.311C>T and 39 others, and no classification of its own. ClinVar record 1727021 for this change, record 1723892 for all together.",
        ),
    ] {
        let (told, _) = said(recorded, &["annotate", name], "");
        let line = format!("{name}\t{wanted}");
        assert_eq!(about_clinvar(&told), ["ClinVar May 2026", &line]);
    }
}

/// No recorded reply has a combination without the names of the others, but an earlier service sent
/// them, and a later release of ClinVar can have one again. So this one is made from a recorded reply.
#[test]
fn a_part_of_a_record_that_names_no_others_is_said_too() {
    let unnamed = |call: &Call| {
        let (status, body, headers) = recorded(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        if let Some(found) = reply.pointer_mut("/clinvar/only_together/combinations/0/with") {
            *found = json!([]);
        }
        (status, reply.to_string(), headers)
    };
    let (told, _) = said(unnamed, &["annotate", "NM_020919.4:c.3529G>T"], "");
    let line = "NM_020919.4:c.3529G>T\tClinVar has this change only as a part of another record, and no classification of its own. ClinVar record 208553 for this change, record 42138 for the whole.";
    assert_eq!(about_clinvar(&told), ["ClinVar May 2026", line]);
}

#[test]
fn a_change_in_several_combinations_names_the_first_three() {
    let (told, _) = said(recorded, &["annotate", "chr9|133255801|C|T"], "");
    let line = about_clinvar(&told)[1];
    let (first, rest) = line.split_once("its own. ").unwrap();
    assert_eq!(
        first,
        "chr9|133255801|C|T\tClinVar has this change only together with others, in 4 combinations, and no classification of "
    );
    assert_eq!(rest.matches("With NC_000009.12:g.").count(), 3, "{rest}");
    assert!(
        rest.contains(" and 3 others: record 17736. With "),
        "{rest}"
    );
    assert!(
        rest.ends_with(" ClinVar record 1696776 for this change, which names 1 more."),
        "{rest}"
    );
}

#[test]
fn the_month_stands_once_above_a_list() {
    let list = "NM_020919.4:c.3529G>C\nNM_020919.4:c.3529G>T\nNM_000769.4:c.680C>T\n";
    for command in ["annotate", "search"] {
        let (told, _) = said(recorded, &[command, "-"], list);
        assert_eq!(told.lines().next(), Some("ClinVar May 2026"));
        assert_eq!(told.matches("2026").count(), 1, "{told}");
        assert!(
            told.contains(TOGETHER) && told.contains(HAPLOTYPE),
            "{told}"
        );
    }
    let names = ["annotate", "NM_020919.4:c.3529G>T", "--fields", "names"];
    assert_eq!(about_clinvar(&said(recorded, &names, "").0), [""; 0]);
}

#[test]
fn each_dna_change_of_a_protein_change_says_it() {
    let (told, _) = said(recorded, &["search", "TTN E4739D"], "");
    let lines: Vec<_> = told.lines().skip(1).collect();
    assert_eq!(lines.len(), 2, "{told}");
    assert!(
        lines[0].ends_with("\tClinVar has this change only together with NM_001267550.2:c.84105A>T, and no classification of its own. ClinVar record 242419 for this change, record 424838 for both together."),
        "{told}"
    );
    assert!(lines[1].ends_with("\tClinVar no match"), "{told}");
    let (told, _) = said(recorded, &["search", "CYP2C19 F448L"], "");
    assert_eq!(told.matches("as the haplotype CYP2C19*25").count(), 1);
}

#[test]
fn the_text_names_a_transcript_on_which_the_protein_change_agrees() {
    let name = "chr7:g.140753336A>T p.V640E";
    let (told, _) = said(recorded, &["search", name], "");
    let read = "read as NC_000007.14:g.140753336A>T on GRCh38\tp.V640E is what this change gives on NM_001374244.1\n";
    assert!(told.contains(read), "{told}");
    let (told, _) = said(recorded, &["search", "chr7:g.140753336A>T p.V600E"], "");
    assert!(told.contains("\tthe protein name agrees\n"), "{told}");
    let withheld = "chr8:g.145738770del p.Leu765fs";
    let (told, _) = said(recorded, &["search", withheld, "--assembly", "GRCh37"], "");
    assert!(told.contains("\tnot compared: p.Leu765fs\n"), "{told}");
}

pub(super) fn table(told: &str) -> Vec<BTreeMap<&str, &str>> {
    let mut lines = told.lines().map(|line| line.split('\t'));
    let heads: Vec<_> = lines.next().unwrap().collect();
    lines
        .map(|cells| heads.iter().copied().zip(cells).collect())
        .collect()
}

#[test]
fn a_table_has_the_short_words_in_the_status_of_clinvar() {
    let list = "NM_020919.4:c.3529G>T\nNM_020919.4:c.3529G>C\nNM_000769.4:c.680C>T\n";
    let wanted = [
        "Only together with others",
        "no_match",
        "As the haplotype CYP2C19*10",
    ];
    for command in ["annotate", "search"] {
        let (told, _) = said(recorded, &["--tsv", command, "-"], list);
        let status: Vec<_> = table(&told)
            .iter()
            .map(|row| row["clinvar.status"].to_owned())
            .collect();
        assert_eq!(status, wanted, "{command}");
    }
    let (told, _) = said(recorded, &["--tsv", "vcf", "-"], VCF);
    let status: Vec<_> = table(&told)
        .iter()
        .map(|row| row["clinvar.status"].to_owned())
        .collect();
    assert_eq!(status, [wanted[0], wanted[1], "", wanted[2]]);
    let agrees = |name| {
        let (told, _) = said(recorded, &["--tsv", "search", name], "");
        table(&told)[0]["read_as.protein_agrees"].to_owned()
    };
    assert_eq!(
        agrees("chr7:g.140753336A>T p.V640E"),
        "p.V640E is what this change gives on NM_001374244.1"
    );
    assert_eq!(agrees("chr7:g.140753336A>T p.V600E"), "true");
}

#[test]
fn chosen_columns_of_clinvar_say_it_and_the_others_stay_as_they_are() {
    let table_of = |service: fn(&Call) -> Reply, columns: &str| {
        let args = ["--tsv", "vcf", "-", "--columns", columns];
        said(service, &args, VCF).0
    };
    let told = table_of(
        recorded,
        "id,alt,clinvar,clinvar_tumor,clinvar_stars,clinvar_tumor_stars,clinvar_id,gene",
    );
    let words =
        |row: &BTreeMap<&str, &str>| ["clinvar", "clinvar_tumor"].map(|name| row[name].to_owned());
    let rows = table(&told);
    assert_eq!(words(&rows[0]), ["Only together with others"; 2]);
    assert_eq!(words(&rows[1]), [""; 2]);
    assert_eq!(rows[2]["clinvar_id"], "13961");
    assert_eq!(words(&rows[3]), ["As the haplotype CYP2C19*10"; 2]);
    // What a script keeps with `clinvar_stars >= 1`. Without a number on both sides, awk and R
    // compare the texts, and a word sorts after a digit.
    for (stars, least) in [("clinvar_stars", 1), ("clinvar_tumor_stars", 2)] {
        let kept = rows.iter().filter(|row| match row[stars].parse::<u8>() {
            Ok(stars) => stars >= least,
            Err(_) => row[stars] >= least.to_string().as_str(),
        });
        assert!(kept.clone().all(|row| row["id"] == "known"), "{told}");
        assert_eq!(kept.count(), 1, "{told}");
    }
    assert!(
        rows.iter()
            .all(|row| row["id"] == "known" || row["clinvar_id"].is_empty())
    );
    assert_eq!(rows[0]["gene"], "ALS2");
    let told = table_of(recorded, "id,clinvar.records.classifications");
    assert_eq!(
        table(&told)[0]["clinvar.records.classifications"],
        "Only together with others"
    );
    let told = table_of(older, "id,clinvar");
    assert_eq!(table(&told)[0]["clinvar"], "");
}

#[test]
fn a_filter_counts_the_rows_that_it_leaves_out_because_clinvar_has_them_elsewhere() {
    let noted = |line: &str, more: &[&str]| {
        let args = [&["vcf", "-", "--filter", line], more].concat();
        said(recorded, &args, VCF).1
    };
    let both = "2 rows left out are in ClinVar only in another record: 1 together with others and 1 as a haplotype. They have no classification of their own.";
    let one = "1 row left out is in ClinVar only together with others. It has no classification of its own.";
    let line = "clinvar has \"Pathogenic\"";
    for more in [&[][..], &["-q"]] {
        let told = noted(line, more);
        assert_eq!(told.matches(both).count(), 1, "{told}");
        // What the file or a gene rules out says nothing about ClinVar.
        let of_gene = format!("{line} and gene = ALS2");
        assert_eq!(noted(&of_gene, more).matches(one).count(), 1);
        for other in [
            "clinvar = missing",
            "not clinvar = \"Benign\"",
            "gene = BRAF",
        ] {
            assert!(!noted(other, more).contains("left out are in"), "{other}");
        }
    }
    let args = ["--json", "vcf", "-", "--filter", line, "-q"];
    let noted: Value = serde_json::from_str(&said(recorded, &args, VCF).1).unwrap();
    let counts = json!({"only_together": 1, "as_haplotype": 1});
    assert_eq!(noted["clinvar_elsewhere"], counts);
    let args = ["vcf", "-", "--filter", line];
    assert!(!said(older, &args, VCF).1.contains("left out are in"));
}

#[test]
fn json_holds_the_fields_as_the_service_gave_them() {
    for command in ["annotate", "search"] {
        for name in ["NM_020919.4:c.3529G>T", "NM_000769.4:c.680C>T"] {
            let (told, _) = said(recorded, &["--json", command, name], "");
            let told: Value = serde_json::from_str(&told).unwrap();
            let rows = RECORDED["annotate"]["results"].as_array().unwrap();
            let row = rows.iter().find(|row| row["input"] == name).unwrap();
            assert_eq!(told["clinvar"], row["clinvar"], "{command} {name}");
        }
    }
}

/// The recorded replies have these fields only beside `no_match`, so they are put together by hand.
#[test]
fn what_clinvar_has_elsewhere_comes_through_beside_a_record_and_changes_no_text() {
    let place = "chr7|140753336|A|T";
    let rows = RECORDED["annotate"]["results"].as_array().unwrap();
    let clinvar = |name| &rows.iter().find(|row| row["input"] == name).unwrap()["clinvar"];
    let mut beside = clinvar(place).clone();
    beside["only_together"] = clinvar("NM_020919.4:c.3529G>T")["only_together"].clone();
    beside["as_haplotype"] = clinvar("NM_000769.4:c.680C>T")["as_haplotype"].clone();
    let service = |call: &Call| {
        let (status, reply, heads) = recorded(call);
        let mut reply: Value = serde_json::from_str(&reply).unwrap();
        reply["clinvar"] = beside.clone();
        (status, reply.to_string(), heads)
    };
    let (told, _) = said(service, &["--json", "annotate", place], "");
    let told: Value = serde_json::from_str(&told).unwrap();
    assert_eq!(told["clinvar"], beside);
    for format in ["text", "tsv"] {
        let args = ["--format", format, "annotate", place];
        assert_eq!(said(service, &args, ""), said(recorded, &args, ""));
    }
}

#[test]
fn a_vcf_names_the_month_and_says_it_only_beside_such_a_change() {
    let (told, noted) = said(recorded, &TO_VCF, VCF);
    assert_eq!(told.matches("##HGVS_clinvar_release=2026_May\n").count(), 1);
    assert_eq!(
        told.matches("##INFO=<ID=HGVS_clinvar_status,Number=A,")
            .count(),
        1
    );
    assert!(!noted.contains("changed"), "{noted}");
    let rows: Vec<_> = told.lines().filter(|line| !line.starts_with('#')).collect();
    assert!(
        rows[0].ends_with(";HGVS_clinvar_status=Only%20together%20with%20others,."),
        "{}",
        rows[0]
    );
    assert!(!rows[1].contains("HGVS_clinvar_status"), "{}", rows[1]);
    assert!(
        rows[2].ends_with(";HGVS_clinvar_status=As%20the%20haplotype%20CYP2C19*10"),
        "{}",
        rows[2]
    );
}

#[test]
fn a_vcf_that_was_written_before_is_refreshed_and_nothing_stands_twice() {
    let (once, _) = said(recorded, &TO_VCF, VCF);
    let (twice, _) = said(recorded, &TO_VCF, &once);
    assert_eq!(twice, once);
    // ClinVar has a record of its own by now, and another release.
    let stale = once.replace("2026_May", "2025_March").replace(
        "chr7\t140753336\tknown\tA\tT\t.\t.\t",
        "chr7\t140753336\tknown\tA\tT\t.\t.\tHGVS_clinvar_status=Only%20together%20with%20others;",
    );
    assert_eq!(said(recorded, &TO_VCF, &stale).0, once);
    // Without ClinVar, what an earlier run said about it stays.
    let (kept, _) = said(
        recorded,
        &[&TO_VCF[..], &["--fields", "names"]].concat(),
        &once,
    );
    assert_eq!(kept.matches("##HGVS_clinvar_release=2026_May\n").count(), 1);
    assert_eq!(kept.matches("HGVS_clinvar_status=").count(), 2);
}

#[test]
fn the_header_waits_for_the_first_answer_and_asks_only_after_many_rows() {
    let info = |calls: &[Call]| calls.iter().filter(|call| call.path == "/info").count();
    let (_, calls) = ask(recorded, &TO_VCF, VCF);
    assert_eq!(info(&calls), 0);
    for (count, asks) in [(1, 0), (1001, 1)] {
        let first = "chr2\t100\tlong\tC\t<DEL>\t.\t.\t.\n".repeat(count);
        let vcf = VCF.replace("chr2\t201723425", &format!("{first}chr2\t201723425"));
        let (out, calls) = ask(recorded, &TO_VCF, &vcf);
        let told = String::from_utf8(out.stdout).unwrap();
        assert_eq!(info(&calls), asks);
        assert_eq!(told.matches("##HGVS_clinvar_release=2026_May\n").count(), 1);
        let (head, rows) = told.split_once("INFO\n").unwrap();
        assert!(!head.contains("<DEL>"));
        assert_eq!(rows.lines().count(), count + 3);
    }
    let (out, calls) = ask(recorded, &[&TO_VCF[..], &["--no-lookup"]].concat(), VCF);
    assert_eq!(
        (info(&calls), String::from_utf8(out.stdout).unwrap()),
        (0, VCF.to_owned())
    );
    let (rows, _) = VCF.split_once("chr2").unwrap();
    let (out, calls) = ask(recorded, &TO_VCF, rows);
    let told = String::from_utf8(out.stdout).unwrap();
    assert_eq!((calls.len(), told.contains("clinvar_release")), (0, false));
}

#[test]
fn another_release_in_the_middle_of_a_run_is_said_once() {
    let service = |call: &Call| {
        let (status, body, headers) = recorded(call);
        let is_later = !call.body.contains("chr2|");
        (
            status,
            if is_later {
                body.replace("2026_May", "2026_June")
            } else {
                body
            },
            headers,
        )
    };
    let wanted = "The header of the output says ClinVar May 2026, but later answers are from ClinVar June 2026, because the service changed its data meanwhile. Run this again to have one release.";
    let args = ["vcf", "-", "--batch-size", "1", "--parallel", "1"];
    let to_vcf = [&args[..], &TO_VCF[2..]].concat();
    for more in [&[][..], &["-q"]] {
        let (told, noted) = said(service, &[&to_vcf, more].concat(), VCF);
        assert_eq!(told.matches("##HGVS_clinvar_release=2026_May\n").count(), 1);
        assert_eq!(noted.matches(wanted).count(), 1, "{noted}");
    }
    let (_, noted) = said(service, &[&args[..], &["--tsv"]].concat(), VCF);
    assert!(!noted.contains(wanted), "{noted}");
}

#[test]
fn a_filter_finds_such_a_change_among_those_without_a_classification() {
    let kept = |line: &str| {
        let (told, _) = said(recorded, &["--json", "vcf", "-", "--filter", line], VCF);
        let rows = told.lines().map(|line| {
            let row: Value = serde_json::from_str(line).unwrap();
            format!("{} {}", row["id"].as_str().unwrap(), row["matched"])
        });
        rows.collect::<Vec<_>>()
    };
    let without = ["together [\"A\",\"G\"]", "haplotype [\"T\"]"];
    assert_eq!(kept("clinvar = missing"), without);
    assert_eq!(kept("not clinvar = \"Benign\"").len(), 3);
    assert_eq!(kept("clinvar_stars >= 0"), ["known [\"T\"]"]);
    let (told, _) = said(recorded, &["filter-fields"], "");
    assert!(
        told.contains("only together with others or as a haplotype"),
        "{told}"
    );
}

#[test]
fn an_older_service_changes_nothing_but_the_month_and_the_header() {
    let list = "NM_020919.4:c.3529G>T\nNM_000769.4:c.680C>T\nchr7|140753336|A|T\n";
    let (told, _) = said(older, &["annotate", "-"], list);
    assert_eq!(told.matches("\tClinVar no match\n").count(), 2, "{told}");
    let (told, _) = said(older, &["--tsv", "annotate", "-"], list);
    let status = |row: &BTreeMap<&str, &str>| row["clinvar.status"].to_owned();
    let status: Vec<_> = table(&told).iter().map(status).collect();
    assert_eq!(status, ["no_match", "no_match", ""]);
    let (told, _) = said(older, &TO_VCF, VCF);
    let rows: Vec<_> = told.lines().filter(|line| !line.starts_with('#')).collect();
    assert_eq!(rows.len(), 3);
    assert!(!rows.concat().contains("HGVS_clinvar_status"), "{told}");
    let (told, _) = said(older, &["search", "chr7:g.140753336A>T p.V640E"], "");
    assert!(told.contains("\tthe protein name agrees\n"), "{told}");
}
