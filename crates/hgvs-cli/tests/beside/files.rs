//! A checked table and the output for a VCF go on to others without the page beside them. So both keep
//! what the service says beside an answer.

use super::super::elsewhere::{ask, asked_fields, leave_out, table};
use super::{RECORDED, answer};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Rows = Vec<BTreeMap<String, String>>;

/// The rows of a table, which outlive its text.
fn owned(told: &str) -> Rows {
    let own = |(name, cell): (&&str, &&str)| ((*name).to_owned(), (*cell).to_owned());
    let rows = table(told).into_iter();
    rows.map(|row| row.iter().map(own).collect()).collect()
}

/// The parts of a reply that a batch says once for all of its rows.
const SHARED: [&str; 2] = ["assembly", "canonical_set"];

/// A service that gives each name the answer that `find` has for it.
pub(super) fn serve_rows(
    has_names: bool,
    find: impl Fn(&str, &str) -> Value + Send + Sync,
) -> impl Fn(&Call) -> (u16, String, Vec<(String, String)>) + Send + Sync {
    move |call| {
        let mut info = super::super::elsewhere::RECORDED["info"].clone();
        info["clinvar_combinations"] = json!(has_names);
        if call.path == "/info" {
            return (200, info.to_string(), Vec::new());
        }
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let mut whole = json!({"assembly": asked.get("assembly").unwrap_or(&json!("GRCh38"))});
        let mut rows = Vec::new();
        for name in asked["variants"].as_array().unwrap() {
            let mut row = find(&call.path[1..], name.as_str().unwrap());
            let parts = row.as_object_mut().unwrap();
            for part in SHARED {
                if let Some(value) = parts.remove(part) {
                    whole[part] = value;
                }
            }
            for part in ["summary", "nothing_found", "not_held", "releases"] {
                parts.remove(part);
            }
            row["input"] = name.clone();
            rows.push(row);
        }
        // The answers were recorded on different days, and one service has one release of its data.
        let mut builds = info["assemblies"].as_array().unwrap().iter();
        let build = builds
            .find(|build| build["name"] == whole["assembly"])
            .unwrap();
        whole["releases"] = build["releases"].clone();
        whole["results"] = json!(rows);
        if call.path == "/annotate" {
            leave_out(&mut whole, &asked_fields(&asked));
        } else {
            whole["releases"].as_object_mut().unwrap().remove("gnomad");
        }
        (200, whole.to_string(), Vec::new())
    }
}

/// gnomAD's answer for a variant that it never saw, in the shape of an annotation.
fn unseen(reply: &Value) -> Value {
    let mut row = json!({"status": "ok", "gnomad": {"status": "not_seen"}});
    for part in ["assembly", "hgvs_g"] {
        row[part] = reply[part].clone();
    }
    row
}

/// The rows of `hgvs table` for this text. Each name that is sent gets the reply that `find` has.
pub(super) fn checked(build: &str, typed: &str, has_names: bool, find: fn(&str) -> Value) -> Rows {
    checked_with(&[], build, typed, has_names, find)
}

pub(super) fn checked_with(
    args: &[&str],
    build: &str,
    typed: &str,
    has_names: bool,
    find: fn(&str) -> Value,
) -> Rows {
    let service = serve_rows(has_names, move |part, name| {
        if part == "search" {
            return find(name);
        }
        unseen(&json!({"assembly": "GRCh38", "hgvs_g": name}))
    });
    let (out, _) = ask(
        service,
        &[&["table", "-", "--assembly", build], args].concat(),
        typed,
    );
    let told = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{told}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    owned(&told)
}

/// The same answers as the recording has them.
pub(super) fn by_name(name: &str) -> Value {
    let all = RECORDED["answers"].as_array().unwrap();
    if all.iter().any(|one| one["request"]["variant"] == name) {
        return answer("search", name);
    }
    json!({"status": "error", "error": {"code": "not_found", "message": "No."}, "assembly": "GRCh38"})
}

/// The row of a checked table with any change, if the service gives it this reply.
pub(super) fn row_with(reply: &Value) -> BTreeMap<String, String> {
    let build = reply["assembly"].as_str().unwrap();
    let reply = reply.clone();
    let service = serve_rows(true, move |part, _| {
        if part == "search" {
            return reply.clone();
        }
        let mut row = unseen(&reply);
        if reply["gnomad"].is_object() {
            row["gnomad"] = reply["gnomad"].clone();
        }
        row
    });
    let typed = "DNA\nNM_000001.1:c.1A>G\n";
    let (out, _) = ask(service, &["table", "-", "--assembly", build], typed);
    let told = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{told}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    owned(&told).remove(0)
}

/// What `hgvs vcf` writes for a file with one row for each of these recorded annotations.
fn of_file(replies: &[Value], args: &[&str]) -> String {
    let build = replies[0]["assembly"].as_str().unwrap().to_owned();
    let mut typed = format!(
        "##fileformat=VCFv4.2\n##reference={build}\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n"
    );
    for at in 0..replies.len() {
        typed += &format!("chr1\t{}\t.\tA\tG\t.\t.\t.\n", at + 1);
    }
    let replies = replies.to_vec();
    let service = serve_rows(true, move |_, name| {
        let at: usize = name.split('|').nth(1).unwrap().parse().unwrap();
        replies[at - 1].clone()
    });
    let args = [&["vcf", "-", "--assembly", &*build], args].concat();
    let (out, _) = ask(service, &args, &typed);
    let told = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{told}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    told
}

/// A text without its percent codes.
fn decoded(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut parts = text.split('%');
    bytes.extend(parts.next().unwrap().bytes());
    for part in parts {
        bytes.push(u8::from_str_radix(&part[..2], 16).unwrap());
        bytes.extend(part[2..].bytes());
    }
    String::from_utf8(bytes).unwrap()
}

/// The fields of each row of a VCF. The header has to describe each of them, once, and no value may
/// hold a sign that ends it, as bcftools demands.
fn infos(vcf: &str) -> Vec<BTreeMap<String, String>> {
    let described = |key: &str| {
        let start = format!("##INFO=<ID={key},Number=A,Type=String,Description=\"");
        let lines = vcf.lines().filter(|line| line.starts_with(&start));
        lines.filter(|line| line.ends_with("\">")).count()
    };
    let rows = vcf.lines().filter(|line| !line.starts_with('#'));
    let rows = rows.map(|line| {
        let cells: Vec<_> = line.split('\t').collect();
        assert_eq!(cells.len(), 8, "{line}");
        let fields = cells[7].split(';').map(|field| {
            let (key, value) = field.split_once('=').unwrap();
            assert_eq!(described(key), 1, "{key} in {vcf}");
            assert!(!value.contains([' ', ',', '=', '"']), "{field}");
            (key.to_owned(), decoded(value))
        });
        fields.collect()
    });
    rows.collect()
}

/// What stands beside an annotation in each output for a file. All of them say the same.
pub(super) fn warnings_of(reply: &Value) -> String {
    let mut reply = reply.clone();
    let mut fields = "names".to_owned();
    if reply["clinvar"].is_object() {
        fields += ",clinvar";
    }
    if reply["gnomad"].is_object() {
        fields += ",gnomad.status,gnomad.reason,gnomad.frequency";
        let gnomad = reply["gnomad"].as_object_mut().unwrap();
        let known = ["status", "reason", "frequency", "warnings", "counted_on"];
        gnomad.retain(|part, _| known.contains(&&**part));
        let counted = ["seen", "zero"].contains(&gnomad["status"].as_str().unwrap());
        if counted {
            gnomad.entry("warnings").or_insert(json!([]));
        } else {
            gnomad.retain(|part, _| ["status", "reason"].contains(&&**part));
        }
    }
    let fields = ["--fields", &fields];
    let replies = [reply];
    let vcf = of_file(&replies, &[&["--out-format", "vcf"], &fields[..]].concat());
    let info = infos(&vcf).remove(0);
    let said = info.get("HGVS_warnings").cloned().unwrap_or_default();
    let rows = owned(&of_file(
        &replies,
        &[&["--out-format", "tsv"], &fields[..]].concat(),
    ));
    let lines: Value = serde_json::from_str(&of_file(&replies, &fields)).unwrap();
    assert_eq!(lines["alts"][0]["warnings"], said);
    for row in &rows {
        assert_eq!(row["warnings"], said);
    }
    let own = [
        "HGVS_clinvar_status",
        "HGVS_gnomad_status",
        "HGVS_gnomad_reason",
    ];
    let own = own.iter().filter_map(|key| info.get(*key)).cloned();
    own.chain([said]).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_protein_change_says_how_many_changes_can_give_it_only_if_that_is_known() {
    let typed = "Gene\tProtein\nEGFR\tD770_N771insSVD\nTMEM230\tL88fs\nBRAF\tV640E\n";
    let rows = checked("GRCh38", typed, true, |name| {
        by_name(&name.replace("p.", ""))
    });
    let many = "Many DNA changes can give this insertion. We found 1 of them in ClinVar May 2026.";
    let another = "We found 1 DNA change in ClinVar May 2026 for this frameshift, but a report may mean another one.";
    for (row, note) in rows.iter().zip([many, another]) {
        assert!(row["hgvs_note"].contains(note), "{row:?}");
        assert!(!row["hgvs_note"].contains("can give it"), "{row:?}");
    }
    assert!(
        rows[2]["hgvs_note"].contains("DNA changes can give it: "),
        "{rows:?}"
    );
}

#[test]
fn a_protein_change_keeps_what_belongs_to_each_of_its_changes() {
    let typed = "Gene\tProtein\nNRG3\tR318L\n";
    let of = |name: &str| by_name(&name.replace("p.", ""));
    let rows = checked("GRCh37", typed, true, of);
    let long = "This change is too long. The limit is 300,000 genomic bases from one exon to another, introns included.";
    let note = &rows[0]["hgvs_note"];
    let change = "NM_001010848.4:c.952_954delinsTTA";
    assert!(note.contains(&format!("{change}: {long}")), "{note}");
    assert_eq!(note.matches(long).count(), 1, "{note}");
    // The sixth change isn't in the list, and its warning is.
    let rows = checked("GRCh38", "Gene\tProtein\nGBA1\tN409S\n", true, of);
    let note = &rows[0]["hgvs_note"];
    let sixth = by_name("GBA1 N409S")["changes"][5]["hgvs_c"].clone();
    let sixth = format!("{}: 1 base from a splice site", sixth.as_str().unwrap());
    assert!(note.contains(&sixth), "{note}");
}

#[test]
fn classes_for_a_tumor_stand_in_the_note_where_the_cell_has_the_inherited_one() {
    let rows = checked("GRCh38", "DNA\nNM_004333.6:c.1799T>A\n", true, by_name);
    let row = &rows[0];
    assert_eq!(
        row["clinvar_class"],
        "Conflicting classifications of pathogenicity"
    );
    let start = "ClinVar 13961 for tumors: somatic_clinical_impact: Tier I - Strong (for ";
    assert!(row["hgvs_note"].contains(start), "{row:?}");
    assert!(row["hgvs_note"].contains("oncogenicity: Oncogenic."));
    assert_eq!(row["hgvs_status"], "ok");
}

/// The recorded service has the list. The reply without a record is made by hand.
#[test]
fn a_service_without_clinvars_names_cannot_say_that_there_is_no_record() {
    let typed = "DNA\nNC_000007.14:g.117498313_117519392del\n";
    let none = |name: &str| {
        let mut reply = by_name(name);
        reply["clinvar"] = json!({"status": "no_match"});
        reply
    };
    let maybe = "We found no record of this change. This service doesn't have ClinVar's list of names, so there may be one.";
    for (has_names, class) in [(false, "not found in ClinVar"), (true, "not in ClinVar")] {
        let rows = checked("GRCh38", typed, has_names, none);
        assert_eq!(rows[0]["clinvar_class"], class);
        assert_eq!(rows[0]["hgvs_note"].contains(maybe), !has_names, "{rows:?}");
        assert_eq!(rows[0]["hgvs_status"], "ok");
    }
}

#[test]
fn a_row_keeps_gnomads_own_doubt() {
    let row = row_with(&answer("annotate", "chr17|7676154|G|A|GRCh38"));
    assert_eq!(row["gnomad_frequency"], "0.000000684196");
    assert!(
        row["hgvs_note"].contains("gnomAD's quality warning: AS_VQSR."),
        "{row:?}"
    );
    // It's about the frequency, and not about which variant the row means.
    assert!(!row["hgvs_note"].starts_with("gnomAD"));
}

#[test]
fn a_row_says_how_an_older_protein_name_counts() {
    let typed = "Gene\tDNA\tProtein\nHBB\tc.20A>T\tp.E6V\nF5\tc.1601G>A\tp.R506Q\n";
    let rows = checked("GRCh38", typed, true, by_name);
    for (row, sentence) in rows.iter().zip([
        "A protein name in the text counts without the first amino acid. Today it's p.(Glu7Val).",
        "A protein name in the text counts without the first 28 amino acids. Today it's p.(Arg534Gln).",
    ]) {
        assert!(row["hgvs_note"].contains(sentence), "{row:?}");
        assert_eq!(row["hgvs_status"], "ok");
    }
}

#[test]
fn a_record_filed_as_a_haplotype_says_so_in_a_table_and_in_a_vcf() {
    let filed = "classified as a haplotype of this change alone";
    for (name, id) in [
        ("NM_000448.3:c.987del", 624_577),
        ("NM_024996.7:c.1922C>A", 812_089),
    ] {
        let rows = checked("GRCh38", &format!("DNA\n{name}\n"), true, |name| {
            by_name(&name.replace("NM_000448.3:", "RAG1 "))
        });
        let note = format!("ClinVar {id}: {filed}");
        assert!(rows[0]["hgvs_note"].contains(&note), "{rows:?}");
        assert_eq!(rows[0]["hgvs_note"].matches(filed).count(), 1);
    }
    let said = warnings_of(&answer("annotate", "chr3|158690175|C|A|GRCh38"));
    assert_eq!(said, format!("ClinVar 812089: {filed}"));
}

#[test]
fn a_saved_vcf_tells_response_from_resistance() {
    let replies = ["chr7|55191822|T|G|GRCh38", "chr9|130872201|G|C|GRCh38"];
    let replies = replies.map(|name| answer("annotate", name));
    let fields = [
        "--out-format",
        "vcf",
        "--fields",
        "clinvar.records.classifications",
    ];
    let rows = infos(&of_file(&replies, &fields));
    let class = |row: usize| &rows[row]["HGVS_clinvar_records_classifications"];
    let tier = "somatic_clinical_impact:Tier I - Strong, for ";
    assert!(
        class(0).contains(&format!("&{tier}response to a drug (3)&")),
        "{}",
        class(0)
    );
    assert_eq!(*class(1), format!("{tier}resistance to a drug (1)"));
    // The text alone comes without the statements, so the command asks for more.
    let fields = [
        "--out-format",
        "vcf",
        "--fields",
        "clinvar.records.classifications.text",
    ];
    let rows = infos(&of_file(&replies, &fields));
    let class = &rows[1]["HGVS_clinvar_records_classifications_text"];
    assert_eq!(class, "Tier I - Strong, for resistance to a drug (1)");
    let ours = rows[1].keys().filter(|key| key.starts_with("HGVS_clinvar"));
    assert_eq!(ours.count(), 1, "{rows:?}");
}

#[test]
fn a_file_keeps_what_belongs_to_a_transcript() {
    let said = warnings_of(&answer("annotate", "chr8|145738769|GC|G|GRCh37"));
    let bases = "On GRCh37 the genome has other bases here than NM_004260.4, so a paper can have another name for this change.";
    assert!(said.starts_with(bases) || said.contains(bases), "{said}");
    assert!(
        said.contains("so our protein name could be wrong."),
        "{said}"
    );
    // The service that was recorded doesn't send this one yet, so it's put in by hand.
    let extra = "Predicted. The copy makes an extra exon of 6 letters, which a cell may skip.";
    let mut reply = answer("annotate", "NM_000448.3:c.987del");
    reply["names"][0]["note"] = json!({"code": "extra_exon", "message": extra});
    assert!(warnings_of(&reply).contains(extra));
    let mut found = by_name("RAG1 c.987del");
    found["names"][0]["note"] = reply["names"][0]["note"].clone();
    let row = row_with(&found);
    assert!(row["hgvs_note"].contains(extra), "{row:?}");
}

/// Who reads a line of one transcript must not take the note on another for its own.
#[test]
fn a_note_on_some_transcripts_names_each_of_them() {
    let extra = "Predicted. The copy makes an extra exon of 6 letters, which a cell may skip.";
    let mut reply = answer("annotate", "chr7|55191822|T|G|GRCh38");
    let first = reply["names"][0].to_string();
    let names = ["NM_005228.5", "NM_005228.4", "NM_005228.3"];
    let names = names.map(|name| {
        let mut one: Value = serde_json::from_str(&first.replace("NM_005228.5", name)).unwrap();
        one["canonical"] = json!(name == "NM_005228.5");
        one
    });
    reply["names"] = json!(names);
    let note = json!({"code": "extra_exon", "message": extra});
    reply["names"][1]["note"] = note.clone();
    let said = warnings_of(&reply);
    assert!(said.contains(&format!("NM_005228.4: {extra}")), "{said}");
    reply["names"][2]["note"] = note.clone();
    let said = warnings_of(&reply);
    let both = format!("NM_005228.4 and NM_005228.3: {extra}");
    assert!(said.contains(&both), "{said}");
    // It's true of all that are shown, so nobody can take it wrong.
    reply["names"][0]["note"] = note;
    let said = warnings_of(&reply);
    assert!(
        said.ends_with(extra) && !said.contains(&format!(": {extra}")),
        "{said}"
    );
    assert!(!said.contains("The same for"), "{said}");
    // An error stands there in place of the names.
    let message = "This change is too long.";
    let error = json!({"code": "too_long", "message": message});
    let mut refused = json!({"gene": "EGFR", "transcript": "NM_005228.4", "canonical": false});
    refused["catalog"] = json!("refseq");
    refused["strand"] = json!("+");
    refused["error"] = error;
    reply["names"][1] = refused;
    let said = warnings_of(&reply);
    assert!(said.contains(&format!("NM_005228.4: {message}")), "{said}");
}

/// Several transcripts of one allele share its warnings, so each says whose it is.
#[test]
fn a_warning_of_one_transcript_names_it_beside_others() {
    let mut reply = answer("annotate", "chr7|55191822|T|G|GRCh38");
    let mut others = [reply["names"][0].clone(), reply["names"][0].clone()];
    for (at, other) in others.iter_mut().enumerate() {
        let name = format!("NM_90000{at}.1");
        let text = other.to_string().replace("NM_005228.5", &name);
        *other = serde_json::from_str(&text).unwrap();
        other["canonical"] = json!(false);
        other["from_splice_site"] = json!(2);
        reply["names"].as_array_mut().unwrap().push(other.clone());
    }
    let said = warnings_of(&reply);
    let near =
        "NM_900000.1 and NM_900001.1: 2 bases from a splice site, so it may affect splicing.";
    assert!(said.ends_with(near), "{said}");
    assert!(!said.contains("NM_005228.5"), "{said}");
}

/// Who asks for a frequency alone gets the doubt about it too.
#[test]
fn a_frequency_brings_its_doubt_along() {
    let doubt = "gnomAD's quality warning: AS_VQSR.";
    let reply = [answer("annotate", "chr17|7676154|G|A|GRCh38")];
    let mut reply = reply;
    let gnomad = reply[0]["gnomad"].as_object_mut().unwrap();
    gnomad.retain(|part, _| ["status", "frequency", "warnings"].contains(&&**part));
    let only = ["--fields", "gnomad.frequency"];
    let vcf = of_file(&reply, &[&["--out-format", "vcf"], &only[..]].concat());
    let row = infos(&vcf).remove(0);
    assert_eq!(row["HGVS_warnings"], doubt);
    let keys: Vec<_> = row.keys().map(String::as_str).collect();
    let fields = [
        "HGVS_gnomad_frequency",
        "HGVS_gnomad_status",
        "HGVS_status",
        "HGVS_warnings",
    ];
    assert_eq!(keys, fields);
    let chosen = ["--out-format", "tsv", "--columns", "gnomad_af,warnings"];
    let rows = owned(&of_file(&reply, &chosen));
    assert_eq!(rows[0]["warnings"], doubt);
}

/// A row without anything to say has no field for it, and one that was saved before gets a new one.
#[test]
fn a_vcf_that_was_annotated_before_is_annotated_again() {
    let reply = [
        answer("annotate", "chr3|158690175|C|A|GRCh38"),
        answer("annotate", "chr9|130872201|G|C|GRCh38"),
    ];
    let once = of_file(&reply, &["--out-format", "vcf"]);
    let rows = infos(&once);
    assert!(rows[0].contains_key("HGVS_warnings") && !rows[1].contains_key("HGVS_warnings"));
    let replies = reply.clone();
    let service = serve_rows(true, move |_, name| {
        let at: usize = name.split('|').nth(1).unwrap().parse().unwrap();
        replies[2 - at].clone()
    });
    let args = ["vcf", "-", "--out-format", "vcf"];
    let (out, _) = ask(service, &args, &once);
    let rows = infos(std::str::from_utf8(&out.stdout).unwrap());
    assert!(!rows[0].contains_key("HGVS_warnings") && rows[1].contains_key("HGVS_warnings"));
}

/// A doubt goes only with the value that it is about.
#[test]
fn a_second_lookup_keeps_the_doubt_about_a_value_that_stays() {
    let doubt = "gnomAD's quality warning: AS_VQSR.";
    let filed = "ClinVar 812089: classified as a haplotype of this change alone";
    let mut reply = answer("annotate", "chr17|7676154|G|A|GRCh38");
    let gnomad = reply["gnomad"].as_object_mut().unwrap();
    gnomad.retain(|part, _| ["status", "frequency", "warnings"].contains(&&**part));
    let share = ["--out-format", "vcf", "--fields", "gnomad.frequency"];
    let first = of_file(&[reply.clone()], &share);
    let again = |typed: &str, reply: &Value, fields: &str| {
        let reply = reply.clone();
        let service = serve_rows(true, move |_, _| reply.clone());
        let args = ["vcf", "-", "--out-format", "vcf", "--fields", fields];
        let (out, _) = ask(service, &args, typed);
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let haplotype = answer("annotate", "chr3|158690175|C|A|GRCh38");
    let second = again(&first, &haplotype, "clinvar");
    let row = infos(&second).remove(0);
    assert_eq!(row["HGVS_gnomad_frequency"], "0.000000684196");
    assert_eq!(row["HGVS_warnings"], format!("{doubt} {filed}"));
    // Each stands there once, however often somebody asks.
    let third = again(&second, &haplotype, "clinvar");
    assert_eq!(infos(&third), infos(&second));
    // With all values new, so are the doubts.
    let mut plain = haplotype.clone();
    plain["gnomad"] = json!({"status": "not_seen"});
    plain["clinvar"] = json!({"status": "no_match"});
    let all = "names,clinvar,clinvar.records,gnomad.frequency";
    let last = infos(&again(&second, &plain, all)).remove(0);
    assert!(!last.contains_key("HGVS_warnings"), "{last:?}");
    // The field of somebody else is no doubt of ours.
    let theirs = first.replace(
        "##INFO=<ID=HGVS_warnings,Number=A,",
        "##INFO=<ID=HGVS_warnings,Number=1,",
    );
    assert_ne!(theirs, first);
    let row = infos(&again(&theirs, &haplotype, "clinvar")).remove(0);
    assert_eq!(row["HGVS_warnings"], filed);
}

/// Every text field of ours, and not only the newest.
#[test]
fn no_sign_that_steers_a_terminal_gets_into_a_vcf() {
    let mut reply = answer("annotate", "chr17|7676154|G|A|GRCh38");
    let harmful = "bad \u{1b}[31m\0\u{85}";
    reply["names"][0]["note"] = json!({"code": "extra_exon", "message": harmful});
    reply["names"][0]["label"] = json!(harmful);
    reply["clinvar"]["records"][0]["classifications"][0]["review_status"] = json!(harmful);
    let fields = "names,names.label,clinvar.records.classifications.review_status";
    let vcf = of_file(&[reply], &["--out-format", "vcf", "--fields", fields]);
    let steers = |sign: char| sign.is_control() && !matches!(sign, '\t' | '\n');
    assert!(!vcf.contains(steers), "{vcf:?}");
    assert_eq!(vcf.matches("%1B[31m%00%C2%85").count(), 3, "{vcf}");
    assert!(infos(&vcf)[0]["HGVS_warnings"].ends_with(harmful));
}

/// A tier without its use says nothing about whether a drug helps.
#[test]
fn a_tumor_tier_keeps_its_use_in_every_format() {
    let use_of = "for resistance to a drug (1)";
    let reply = [answer("annotate", "chr9|130872201|G|C|GRCh38")];
    let only = ["--fields", "clinvar.records.classifications.text"];
    let rows = owned(&of_file(&reply, &[&["--tsv"], &only[..]].concat()));
    assert!(rows[0].values().any(|cell| cell == use_of), "{rows:?}");
    let line: Value = serde_json::from_str(&of_file(&reply, &only)).unwrap();
    let class = &line["alts"][0]["result"]["clinvar"]["records"][0]["classifications"][0];
    assert_eq!(class["text"], "Tier I - Strong", "{line}");
    assert_eq!(
        class["statements"][0]["clinical_significance"],
        "resistance"
    );
}

/// No recorded name with an older count has a tier, so one is put in by hand.
#[test]
fn a_tier_of_an_older_name_says_what_it_is_for() {
    let rows = checked("GRCh38", "Gene\tProtein\nSOD1\tV119L\n", true, |name| {
        let mut reply = by_name(&name.replace("p.", ""));
        let tier = answer("annotate", "chr9|130872201|G|C|GRCh38");
        let tier = tier["clinvar"]["records"][0]["classifications"][0].clone();
        reply["older_count"][0]["clinvar"]["records"][0]["classifications"] = json!([tier]);
        reply
    });
    let note = &rows[0]["hgvs_note"];
    let class = "somatic_clinical_impact:Tier I - Strong, for resistance to a drug (1)";
    assert!(note.contains(class), "{note}");
}
