//! Every kind of sentence and flag that the service describes, in every way out.
//!
//! The fields come from the service's own description of its replies. Each is either said or a plain fact,
//! so a new one turns this red until somebody decides. For each that is said, the words that it takes have
//! to stand in every way out of every recorded answer that has it, with all that the answer has beside it,
//! and in a table in the rows that it is about. A way out that has no room says why in the core.

use super::{
    RECORDED, answer, column,
    files::{row_with, warnings_of},
    notes, told,
};
use hgvs_sh::{
    AnnotationResult, Apart, SearchResult, Way,
    vcf::{Record, Shown},
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, ops::Range};

type Words = fn(&Value) -> Vec<String>;

fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// The value itself, or each one of a list.
fn same(value: &Value) -> Vec<String> {
    match value {
        Value::Array(list) => list.iter().map(text).collect(),
        one => vec![text(one)],
    }
}

fn words(one: &str) -> Vec<String> {
    vec![one.to_owned()]
}

fn left_out(count: &Value) -> Vec<String> {
    match count.as_u64() {
        Some(1) => {
            words("ounts without the first amino acid.|ounted without the first amino acid,")
        }
        _ => vec![format!("without the first {count} amino acids")],
    }
}

fn splice_site(bases: &Value) -> Vec<String> {
    vec![format!(
        "{bases} base from a splice site|{bases} bases from a splice site"
    )]
}

fn renamed(today: &Value) -> Vec<String> {
    vec![format!(" is {0} today.|{0}, called ", text(today))]
}

fn gene_name(name: &Value) -> Vec<String> {
    let (typed, today) = (text(&name["typed"]), text(&name["today"]));
    let mut said = Vec::new();
    if typed != today {
        said.push(format!("{typed} is {today} today."));
    }
    for (part, start) in [
        ("also_of", format!("{typed} is also ")),
        ("once_of", format!("{today} was once ")),
    ] {
        for gene in name[part].as_array().into_iter().flatten() {
            said.extend([format!("{start}a name of "), text(gene)]);
        }
    }
    said
}

/// The fields as the service describes them, the place in an answer, and the words that have to be there.
/// `|` stands between two ways to say it.
const SAID: &[(&str, &str, Words)] = &[
    (
        "Annotated.genes_without_canonical TranscriptList.genes_without_canonical",
        "genes_without_canonical",
        same,
    ),
    ("Line.finding", "summary.finding", same),
    ("Line.warnings", "summary.warnings", same),
    ("NotHeld.finding", "not_held.finding", same),
    (
        "SameNumber.message",
        "same_number_on_other_build.message",
        same,
    ),
    ("AsHaplotype.name", "clinvar.as_haplotype.name", same),
    ("OnlyTogether.combinations", "clinvar.only_together", |_| {
        words("ogether with others|only together with")
    }),
    ("ClinVar.at_place", "clinvar.at_place.message", same),
    (
        "ListedByName.variant_id",
        "clinvar.listed_by_name.variant_id",
        |id| vec![format!("ClinVar record {id}")],
    ),
    (
        "ClinVar.records.filed_as",
        "clinvar.records.filed_as",
        |_| {
            words(
                "classified as a haplotype of this change alone|ClinVar classifies this change as a haplotype of its own.",
            )
        },
    ),
    (
        "SomaticOnly.message",
        "clinvar.records.somatic_only.message",
        same,
    ),
    (
        "Counted.readings.clinvar_lists",
        "readings.clinvar_lists",
        |_| words("This number isn't today's."),
    ),
    (
        "Counted.readings.left_out OlderCount.left_out",
        "readings.left_out",
        left_out,
    ),
    (
        "ReadAs.older_count.left_out",
        "read_as.older_count.left_out",
        left_out,
    ),
    (
        "ReadAs.older_count.protein",
        "read_as.older_count.protein",
        same,
    ),
    (
        "Counted.readings.x_read_as_stop ReadAs.x_read_as_stop",
        "x_read_as_stop",
        |_| words("X was read as a stop."),
    ),
    (
        "DnaChange.bases_in_reference",
        "changes.bases_in_reference",
        same,
    ),
    ("DnaChange.error", "changes.error.message", same),
    (
        "DnaChange.from_splice_site",
        "changes.from_splice_site",
        splice_site,
    ),
    (
        "OnProtein.from_splice_site OnTranscript.from_splice_site",
        "from_splice_site",
        splice_site,
    ),
    (
        "TranscriptName.from_splice_site",
        "names.from_splice_site",
        splice_site,
    ),
    ("AlsoListed.variant", "also_listed.variant", same),
    ("AlsoListed.name", "also_listed.name", same),
    ("ReadAs.also_listed", "read_as.also_listed.variant", same),
    ("StandsOut.because", "answer.because", same),
    (
        "Found.by_todays_rules ReadAs.by_todays_rules Either.readings.by_todays_rules",
        "by_todays_rules",
        same,
    ),
    (
        "Found.canonical_has.transcript",
        "canonical_has.transcript",
        same,
    ),
    (
        "TypedGene.typed TypedGene.today TypedGene.also_of TypedGene.once_of",
        "gene_name",
        gene_name,
    ),
    (
        "Found.gene_today OnTranscript.gene_today",
        "gene_today",
        renamed,
    ),
    ("TranscriptName.gene_today", "names.gene_today", renamed),
    ("RowNote.message", "note.message", same),
    ("RowNote.message", "names.note.message", same),
    ("NumberBeside.number", "numbers_beside.number", |number| {
        vec![format!(
            "ClinVar lists {} for |ClinVar doesn't hold {},",
            text(number),
            text(number)
        )]
    }),
    ("NumberBeside.listed_for", "numbers_beside.listed_for", same),
    ("OlderCount.variant", "older_count.variant", same),
    ("Frequency.counted_on", "gnomad.counted_on", |on| {
        vec![format!("gnomAD counts this part on {}.", text(on))]
    }),
    ("Frequency.reason", "gnomad.reason", same),
    ("Frequency.warnings", "gnomad.warnings", same),
    ("Numbered.combinations", "combinations", |all| {
        vec![format!(
            "{} ClinVar records of several",
            all.as_array().unwrap().len()
        )]
    }),
    (
        "Numbered.variants.clinvar_name",
        "variants.clinvar_name",
        same,
    ),
    ("Numbered.variants.only_on", "variants.only_on", |on| {
        vec![format!("Only on {}.", text(on))]
    }),
    ("Protein.error", "names.protein.error.message", same),
    ("TranscriptName.error", "names.error.message", same),
    ("ReadAs.also_fits", "read_as.also_fits", same),
    (
        "ReadAs.by_todays_numbers",
        "read_as.by_todays_numbers",
        same,
    ),
    ("ReadAs.not_compared", "read_as.not_compared", same),
    (
        "ReadAs.number_above_todays",
        "read_as.number_above_todays",
        |by| vec![format!("The DNA number in the text is {by} above")],
    ),
    ("ReadAs.old_name", "read_as.old_name", same),
    (
        "ReadAs.other_places.first.name",
        "read_as.other_places.first.name",
        same,
    ),
    (
        "ReadAs.protein_agrees_on",
        "read_as.protein_agrees_on",
        same,
    ),
    ("ReadAs.said", "read_as.said", same),
    ("Validation.matching_assembly", "matching_assembly", same),
    ("Validation.matching_name", "matching_name", same),
    ("Validation.meaning", "meaning", same),
    ("Validation.here", "here", same),
    ("Validation.near", "near", same),
    ("Validation.other_strand", "other_strand", same),
];

/// The flags, which have words of their own only when they aren't as one expects.
const FLAGS: &[(&str, &str)] = &[
    ("ReadAs.chose_default_transcript", "default transcript"),
    (
        "ReadAs.protein_agrees",
        "The protein name in the text differs.",
    ),
    (
        "ReadAs.rsid_agrees",
        "not for this change.|ClinVar gives another rs number.",
    ),
];

/// The fields that are the answer itself, its source or its address, or a part of one above.
const FACTS: &[(&str, &str)] = &[
    ("AlleleKey", "alt chrom pos ref"),
    ("AlsoListed", "clinvar protein"),
    (
        "Annotated",
        "address clinvar gnomad hgvs_g input names names_available nothing_found read_as same_number_on_other_build status summary",
    ),
    ("AsHaplotype", "classified_for variant_id"),
    (
        "ClinVar",
        "as_haplotype listed_by_name only_together records records.classifications records.classifications.kind records.classifications.review_status records.classifications.statements records.classifications.text records.conditions records.conditions.accession records.conditions.kinds records.conditions.names records.somatic_only records.submission_count records.submissions records.submissions.classifications records.submissions.classifications.assertion_type records.submissions.classifications.clinical_significance records.submissions.classifications.kind records.submissions.classifications.review_status records.submissions.classifications.text records.submissions.conditions records.submissions.origins records.submissions.submitter records.variant_id status",
    ),
    (
        "Counted",
        "answer input readings readings.also_listed readings.canonical_has readings.changes readings.fits_canonical readings.gene readings.gene_name readings.means readings.variant status",
    ),
    (
        "DnaChange",
        "address address_on_y bases_changed canonical clinvar hgvs_c hgvs_g hgvs_g_on_y hgvs_p transcript",
    ),
    (
        "Either",
        "input readings readings.also_listed readings.canonical_has readings.changes readings.clinvar_lists readings.fits_canonical readings.gene readings.gene_name readings.means readings.numbers_beside readings.older_count readings.variant status",
    ),
    (
        "Found",
        "also_listed answer canonical_has canonical_has.amino_acid changes fits_canonical gene gene_name input note numbers_beside older_count status",
    ),
    (
        "Frequency",
        "allele_count allele_number frequency groups hemizygotes highest homozygotes status",
    ),
    (
        "Line",
        "about more open open.address open.fields open.transcripts other_build other_genes source status",
    ),
    ("ListedByName", "bases change name place"),
    ("Location", "number region total"),
    ("Nearby", "address label"),
    (
        "Normalized",
        "address allele_key edit_kind hgvs_g input left_bound moved_by read_as right_bound shift status",
    ),
    ("NotHeld", "about"),
    (
        "Numbered",
        "input number status variants variants.address variants.address_on_y variants.clinvar variants.gene variants.hgvs_c variants.hgvs_g variants.hgvs_g_on_y variants.hgvs_p variants.variant_id",
    ),
    ("OlderCount", "clinvar"),
    ("OnGenome", "address allele_key hgvs_g input read_as status"),
    (
        "OnProtein",
        "codon consequence input location note protein protein.hgvs_p protein.prediction read_as so_terms status transcript",
    ),
    (
        "OnTranscript",
        "address canonical catalog gene hgvs_c hgvs_g input label location mane_ensembl note read_as status strand transcript",
    ),
    (
        "OnlyTogether",
        "combinations.variant_id combinations.with combinations.with.address combinations.with.name combinations.with.variant combinations.with.variant_id variant_id",
    ),
    (
        "PopulationCount",
        "allele_count allele_number frequency group hemizygotes homozygotes",
    ),
    ("Problem", "code details docs_url message"),
    ("Protein", "hgvs_p prediction"),
    (
        "ReadAs",
        "assembly assembly_from gene_name name number numbers_beside older_count other_places other_places.count other_places.first other_places.first.address other_places.first.classification other_places.first.hgvs_g variant_id",
    ),
    (
        "ReferenceOffer",
        "edit matching_assembly matching_name meaning near",
    ),
    ("RefusedRow", "error input status"),
    ("Releases", "clinvar gnomad names"),
    ("RowNote", "code"),
    ("SameNumber", "assembly gene hgvs_c hgvs_g"),
    ("Shared", "assembly canonical_set not_held releases"),
    ("SomaticOnly", "count total"),
    ("StandsOut", "address"),
    (
        "TranscriptList",
        "address hgvs_g input names names_available read_as status",
    ),
    (
        "TranscriptName",
        "canonical catalog consequence gene hgvs_c label location mane_ensembl note protein so_terms strand transcript",
    ),
    (
        "TumorStatements",
        "assertion_type clinical_significance submissions text",
    ),
    (
        "Validation",
        "expected_ref input issues issues.code issues.message observed_ref read_as reference_ok status syntax_ok valid",
    ),
    ("Written", "read_as"),
];

/// The replies about a gene, about a name's parts and about the service, which have commands of their own.
const OTHER_REPLIES: &[(&str, &str)] = &[
    (
        "GeneGroup",
        "counts counts.kind counts.text counts.uses counts.uses.assertion_type counts.uses.clinical_significance counts.uses.variants counts.variants top",
    ),
    ("GeneNotListed", "reason variants"),
    (
        "GenePage",
        "assembly canonical_set classification gene gene_name next page pages per_page previous releases rows status variants",
    ),
    (
        "GeneRow",
        "address clinvar clinvar.classifications clinvar.classifications.kind clinvar.classifications.review_status clinvar.classifications.statements clinvar.classifications.submissions clinvar.classifications.text clinvar.listed_by_name clinvar.somatic_only clinvar.submissions clinvar.variant_id gene_from hgvs_g hgvs_g_on_y lies_in name name.canonical name.consequence name.from_splice_site name.hgvs_c name.location name.protein name.so_terms name.transcript position",
    ),
    (
        "GeneTotals",
        "all assembly by_classification canonical_set clinvar_names earlier_names gene gene_from gene_from.clinvar gene_from.transcripts gene_name in_other_genes in_other_genes.genes in_other_genes.pathogenic in_other_genes.variants inherited not_listed other_names pages releases status transcripts transcripts.canonical transcripts.catalog transcripts.label transcripts.mane_ensembl transcripts.protein transcripts.strand transcripts.transcript tumor variants without_classification without_gene",
    ),
    ("Health", "status"),
    (
        "Info",
        "assemblies assemblies.catalogs assemblies.fields assemblies.name assemblies.releases assemblies.sequences assemblies.sources assemblies.transcript_ranking assemblies.transcript_sources assemblies.transcript_sources.alignments assemblies.transcript_sources.genes assemblies.transcript_sources.mane clinvar_combinations fields gene_lists hgvs_version limits transports version",
    ),
    (
        "Parsed",
        "accession edit hgvs input location molecule predicted status syntax",
    ),
];

#[test]
fn every_field_that_the_service_describes_is_said_or_a_plain_fact() {
    let mut known = BTreeSet::new();
    for (part, fields) in FACTS.iter().chain(OTHER_REPLIES) {
        known.extend(fields.split(' ').map(|field| format!("{part}.{field}")));
    }
    let said = SAID.iter().map(|(fields, ..)| fields);
    for field in said.chain(FLAGS.iter().map(|(field, _)| field)) {
        known.extend(field.split(' ').map(str::to_owned));
    }
    let described = RECORDED["described"].as_object().unwrap();
    for (part, fields) in described {
        for (field, about) in fields.as_object().unwrap() {
            let name = format!("{part}.{field}");
            assert!(
                known.remove(&name),
                "The service says something new. Decide what the client does with {name}: {about}"
            );
        }
    }
    // The service that was recorded doesn't describe this field yet, and sends it.
    assert_eq!(known.into_iter().collect::<Vec<_>>(), ["ClinVar.at_place"]);
}

/// The recorded answers, and those with a field that none of them has.
fn answers() -> Vec<(String, Value)> {
    let all = RECORDED["answers"].as_array().unwrap().iter();
    let all = all.map(|one| {
        (
            one["operation"].as_str().unwrap().to_owned(),
            one["reply"].clone(),
        )
    });
    let mut all: Vec<_> = all.collect();
    let mut change = |operation: &str, name: &str, at: &str, value: Value| {
        let mut reply = answer(operation, name);
        let (parent, field) = at.rsplit_once('/').unwrap();
        reply.pointer_mut(parent).unwrap()[field] = value;
        all.push((operation.to_owned(), reply));
    };
    change("search", "rs334", "/variants/0/only_on", json!("GRCh37"));
    // A service from before says so in the answer. Today it refuses the name.
    let differs = "CFTR c.1521_1523del F508del";
    change("search", differs, "/read_as/protein_agrees", json!(false));
    // The same for the table of an annotation, which has a list of its own.
    let read = "BRCA2 6174delT rs80359550";
    change("annotate", read, "/read_as/rsid_agrees", json!(false));
    let kept = json!({"code": "extra_exon", "message": "Predicted. The copy makes an extra exon of 6 letters, which a cell may skip."});
    change("c-to-p", "NM_000157.4:c.1226A>G", "/note", kept.clone());
    change("annotate", "NM_000448.3:c.987del", "/names/0/note", kept);
    let gnomad = "NC_000024.10:g.1196876G>A";
    let unread =
        json!({"status": "not_covered", "reason": "gnomAD read too few people well enough here"});
    change("annotate", gnomad, "/gnomad", unread);
    change("annotate", gnomad, "/gnomad/warnings", json!(["AS_VQSR"]));
    let valid = "NC_012920.1(MT-ND5):m.12706T>C (p.Phe124Leu)";
    for (field, value) in [
        ("matching_assembly", json!("GRCh37")),
        ("meaning", json!("NM_000001.1:c.1A>G")),
        ("other_strand", json!("NM_000001.1:c.1A>G")),
        ("here", json!({"matching_name": "NM_000001.1:c.1A>G"})),
        ("near", json!([{"address": "/gene/BRAF", "label": "BRAF"}])),
    ] {
        change("validate", valid, &format!("/{field}"), value);
    }
    let mut both = answer("validate", valid);
    both["matching_assembly"] = json!("GRCh37");
    both["matching_name"] = json!("NC_000001.10:g.1A>G");
    all.push(("validate".to_owned(), both));
    let split: Value =
        serde_json::from_str(include_str!("../../../../conformance/search/replies.json")).unwrap();
    let split = split["GRCh38"]["single"]["TP53 G187S"]["reply"].clone();
    all.push(("search".to_owned(), split));
    // Changes with a record at their place for another change, and one without a name on its transcript.
    for (recorded, name) in [
        (
            include_str!("../../../../conformance/at-place.json"),
            "NM_000130.5:c.1600_1601delinsTA",
        ),
        (
            include_str!("../../../../conformance/notes/replies.json"),
            "NC_000011.9:g.108183167dup",
        ),
    ] {
        let recorded: Value = serde_json::from_str(recorded).unwrap();
        let found = &recorded["search"]["GRCh37"];
        let mut rows = found["results"].as_array().unwrap().iter();
        let mut reply = rows.find(|row| row["input"] == name).unwrap().clone();
        for field in ["assembly", "canonical_set", "releases"] {
            reply[field] = found[field].clone();
        }
        all.push(("search".to_owned(), reply));
    }
    // An annotation of the same variant holds the same, apart from how the name was read.
    let variants = all
        .iter()
        .filter(|(operation, reply)| operation == "search" && reply["hgvs_g"].is_string());
    let mut annotated: Vec<_> = variants.cloned().collect();
    for (operation, reply) in &mut annotated {
        "annotate".clone_into(operation);
        reply.as_object_mut().unwrap().remove("read_as");
    }
    all.extend(annotated);
    all
}

/// What each way out shows of an answer.
fn shown(operation: &str, reply: &Value) -> Vec<(Way, String)> {
    let (text, table) = match operation {
        "annotate" => (Way::Text, Way::Table),
        "search" => (Way::Text, Way::Rows),
        _ => (Way::Name, Way::Name),
    };
    let mut all = vec![
        (text, told(operation, "text", reply)),
        (table, told(operation, "tsv", reply)),
    ];
    let record: Option<AnnotationResult> = match operation {
        "annotate" => serde_json::from_value(reply.clone()).ok(),
        "search" => serde_json::from_value::<SearchResult>(reply.clone())
            .ok()
            .and_then(|found| found.record()),
        _ => None,
    };
    if let Some(record) = record {
        let row = Shown {
            partners: None,
            row: 1,
            alt: String::new(),
            name: None,
            note: String::new(),
            saved: true,
            lines: Vec::new(),
            answers: None,
            elsewhere: Vec::new(),
        };
        let page = Record::new(&record, &row, true);
        all.push((Way::Viewer, serde_json::to_string(&page).unwrap()));
    }
    // A table never asks for a number alone.
    if operation == "search" && !reply["variants"].is_array() {
        let row = row_with(reply);
        all.push((
            Way::Checked,
            row.values().cloned().collect::<Vec<_>>().join("\n"),
        ));
    }
    if operation == "annotate" && reply["names"].is_array() {
        all.push((Way::File, warnings_of(reply)));
    }
    all
}

/// Which row a person has to look at follows from the answer's fields. A sentence of the service that says
/// the same takes only our words away.
#[test]
fn a_sentence_of_the_service_changes_no_status() {
    let base = answer("search", "NM_004333.6:c.1799T>A");
    let mut all = Vec::new();
    for (operation, reply) in answers() {
        let Some(read) = reply["read_as"].as_object() else {
            continue;
        };
        if operation != "search" || !reply["hgvs_g"].is_string() {
            continue;
        }
        // Each field alone too, because one can hide what another does.
        for (field, value) in read {
            let mut one = base.clone();
            one["read_as"][field] = value.clone();
            all.push((field.clone(), one));
        }
        all.push(("all".to_owned(), reply.clone()));
    }
    let mut to_check = BTreeSet::new();
    for (field, mut reply) in all {
        reply["read_as"].as_object_mut().unwrap().remove("said");
        let row = row_with(&reply);
        let status = &row["hgvs_status"];
        // One sentence that names everything, and our own again.
        let note = row["hgvs_note"].clone();
        let own = note.split_inclusive(". ").map(str::trim);
        let own: Vec<_> = own.filter(|text| !text.is_empty()).collect();
        for said in [json!([format!("In short: {note}")]), json!(own)] {
            reply["read_as"]["said"] = said;
            assert_eq!(row_with(&reply)["hgvs_status"], *status, "{field}: {reply}");
        }
        if status == "check" {
            to_check.insert(field);
        }
    }
    for field in [
        "not_compared",
        "also_fits",
        "by_todays_numbers",
        "also_listed",
    ] {
        assert!(to_check.contains(field), "{field} in {to_check:?}");
    }
}

/// Each transcript in the opened row of a VCF has its own sentence, and in full.
#[test]
fn the_opened_row_gives_the_whole_sentence_on_every_transcript() {
    let recorded = include_str!("../../../../conformance/annotate/protein-refused.json");
    let reply: Value = serde_json::from_str(recorded).unwrap();
    let (_, page) = shown("annotate", &reply).swap_remove(2);
    let names = reply["names"].as_array().unwrap();
    let noted: Vec<_> = names
        .iter()
        .filter(|name| name["note"].is_object())
        .collect();
    assert!(noted.iter().any(|name| name["canonical"] == false));
    for name in noted {
        let sentence = name["note"]["message"].as_str().unwrap();
        assert!(page.contains(sentence), "{sentence} missing in {page}");
    }
}

/// The sentence about no copies explains `AC0` and nothing else.
#[test]
fn the_opened_row_names_every_warning_of_gnomad() {
    let mut reply = answer("annotate", "NC_000024.10:g.1196876G>A");
    reply["gnomad"]["status"] = json!("zero");
    reply["gnomad"]["allele_count"] = json!(0);
    for (warnings, is_named) in [(json!(["AC0"]), false), (json!(["AC0", "AS_VQSR"]), true)] {
        reply["gnomad"]["warnings"] = warnings;
        let (_, page) = shown("annotate", &reply).swap_remove(2);
        assert!(page.contains("no reading of it passed"), "{page}");
        assert_eq!(
            page.contains("quality warning: AS_VQSR"),
            is_named,
            "{page}"
        );
    }
}

/// Each field of an answer by its path, with the rows of a table that it is about.
fn fields<'a>(
    node: &'a Value,
    path: &str,
    rows: &Range<usize>,
    found: &mut Vec<(String, &'a Value, Range<usize>)>,
) {
    match node {
        Value::Object(parts) => {
            for (name, value) in parts {
                let path = format!("{path}.{name}");
                let path = path.trim_start_matches('.');
                found.push((path.to_owned(), value, rows.clone()));
                fields(value, path, rows, found);
            }
        }
        Value::Array(list) => {
            let mut next = rows.start;
            for one in list {
                let count = match path {
                    "names" | "changes" | "variants" | "readings.changes" => 1,
                    "readings" => one["changes"].as_array().unwrap().len().max(1),
                    _ => {
                        fields(one, path, rows, found);
                        continue;
                    }
                };
                fields(one, path, &(next..next + count), found);
                next += count;
            }
        }
        _ => {}
    }
}

/// Whether a field at `path` is the one that the list means. ClinVar's stand under several others.
fn is_at(path: &str, field: &str) -> bool {
    let within = path.strip_prefix("readings.").unwrap_or(path);
    let within = within
        .strip_prefix("read_as.")
        .filter(|_| !field.contains("read_as.") && !field.starts_with("older_count"));
    let within = within.or(path.strip_prefix("readings.")).unwrap_or(path);
    path == field
        || within == field
        || field.starts_with("clinvar.") && path.ends_with(&format!(".{field}"))
}

fn has(shown: &str, words: &str) -> bool {
    words.split('|').any(|words| shown.contains(words))
}

#[test]
fn every_way_out_says_what_the_service_says_or_why_not() {
    let mut lost = BTreeSet::new();
    let mut tried = BTreeSet::new();
    for (operation, reply) in answers() {
        let all = shown(&operation, &reply);
        let count = |part: &str| reply[part].as_array().map_or(0, Vec::len);
        let rows = count("names") + count("changes") + count("variants");
        let mut found = Vec::new();
        fields(&reply, "", &(0..rows.max(1)), &mut found);
        for (path, value, rows) in found {
            for (_, field, words) in SAID.iter().filter(|(_, field, _)| is_at(&path, field)) {
                tried.insert(*field);
                for words in words(value) {
                    for (at, (way, shown)) in all.iter().enumerate() {
                        let key = field
                            .trim_end_matches(".message")
                            .trim_end_matches(".because");
                        let key = if path.starts_with("read_as.") {
                            &*path
                        } else {
                            key
                        };
                        let part = key.split('.').next().unwrap();
                        let apart = way.apart(key).or_else(|| way.apart(part));
                        if let Some(Apart::NoRoom(why)) = apart {
                            assert!(why.len() > 10, "{way:?} says why it leaves out {key}");
                            continue;
                        }
                        let input = &reply["input"];
                        let mut lose = |what: &str| {
                            let what =
                                format!("{way:?} {what} {path} of {operation} {input}: {words}");
                            lost.insert(what);
                        };
                        if at != 1 {
                            // The same about several transcripts is one sentence, which names them all.
                            let on = |name: &Value| {
                                name["note"]["message"] == words && {
                                    let (_, others) =
                                        shown.split_once("The same for ").unwrap_or_default();
                                    others.contains(name["transcript"].as_str().unwrap())
                                }
                            };
                            let mut names = reply["names"].as_array().into_iter().flatten();
                            if !has(shown, &words) && !names.any(on) {
                                lose("loses");
                            }
                            continue;
                        }
                        for (row, line) in shown.lines().skip(1).enumerate() {
                            // Only what names its transcript can't be true of another row.
                            let is_of_name =
                                path.starts_with("names.") && path.ends_with(".message");
                            if rows.contains(&row) && !has(line, &words) {
                                lose(&format!("loses in row {row}"));
                            } else if !rows.contains(&row) && is_of_name && has(line, &words) {
                                lose(&format!("puts into row {row}"));
                            }
                        }
                    }
                }
            }
        }
        for (field, words) in FLAGS {
            let path = field.split_once('.').unwrap().1;
            let usual = path != "chose_default_transcript";
            let value = &reply["read_as"][path];
            if value.is_null()
                || *value == usual
                || !reply["read_as"]["protein_agrees_on"].is_null()
            {
                continue;
            }
            tried.insert(*field);
            for (at, (way, shown)) in all.iter().enumerate() {
                let is_shown = match way.apart(&format!("read_as.{path}")) {
                    Some(Apart::NoRoom(_)) => true,
                    Some(Apart::Own(_)) if at == 1 => {
                        column(shown, &format!("read_as.{path}")).contains(&value.to_string())
                    }
                    // A row names the transcript that it is on.
                    Some(Apart::Own(_)) if *way == Way::Checked => {
                        shown.contains(", the gene's default one")
                    }
                    _ => has(shown, words),
                };
                if !is_shown {
                    lost.insert(format!(
                        "{way:?} loses {field} of {operation} {}",
                        reply["input"]
                    ));
                }
            }
        }
    }
    let lost: Vec<_> = lost.into_iter().collect();
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    let all = SAID.iter().map(|(_, field, _)| *field);
    for field in all.chain(FLAGS.iter().map(|(field, _)| *field)) {
        assert!(tried.contains(field), "no answer has {field}");
    }
}

/// In every recorded answer, with all that it holds.
#[test]
fn what_contradicts_the_question_comes_first_and_nothing_comes_twice() {
    let contradicts = |said: &str| {
        let words = [
            "not for this change.",
            "another rs number.",
            "text differs.",
            "This number isn't today's.",
        ];
        words.iter().any(|words| said.contains(words))
    };
    for (operation, reply) in answers() {
        let [text, table] = ["text", "tsv"].map(|format| told(&operation, format, &reply));
        // Each meaning of a name has its own notes, in front of its changes.
        for said in text
            .lines()
            .collect::<Vec<_>>()
            .split(|line| !line.contains("\tnote: "))
        {
            let said = said.join("\n");
            let said = notes(&said);
            assert!(
                said.iter().map(|one| !contradicts(one)).is_sorted(),
                "{text}"
            );
            assert_eq!(
                said.iter().collect::<BTreeSet<_>>().len(),
                said.len(),
                "{text}"
            );
        }
        for note in column(&table, "note") {
            let said: Vec<_> = note.split_inclusive(". ").map(str::trim).collect();
            let first = said.iter().position(|one| contradicts(one));
            assert!(first.is_none_or(|first| first < 2), "{note}");
            let long = said.iter().filter(|one| one.len() > 12);
            let long: Vec<_> = long.collect();
            assert_eq!(
                long.iter().collect::<BTreeSet<_>>().len(),
                long.len(),
                "{note}"
            );
        }
    }
}
