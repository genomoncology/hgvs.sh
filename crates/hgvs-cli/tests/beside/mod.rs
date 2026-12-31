//! What the service says beside an answer stands beside it in every way out: the text, the table, and
//! the opened row of a VCF. The rows of a search in R are those of the table.

use super::command;
use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::sync::LazyLock;

mod files;
mod kinds;
mod numbers;
mod stars;
mod two_stars;

/// What a real service answered, and how it describes the fields of its answers.
static RECORDED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../conformance/additions/beside.json"
    ))
    .unwrap()
});

/// The recorded answer to a name, with the operation that gave it.
fn answer(operation: &str, name: &str) -> Value {
    let all = RECORDED["answers"].as_array().unwrap();
    let mut all = all.iter();
    let found = all.find(|one| one["operation"] == operation && one["request"]["variant"] == name);
    found.unwrap_or_else(|| panic!("{operation} {name} isn't recorded"))["reply"].clone()
}

/// A table has no room for gnomAD's list of groups.
const SINGLE_VALUES: &str = "names,clinvar,gnomad.status,gnomad.reason,gnomad.allele_count,gnomad.allele_number,gnomad.frequency,gnomad.homozygotes,gnomad.hemizygotes,gnomad.warnings";

/// What the command prints for this reply. Its notes on standard error come last.
fn told(operation: &str, format: &str, reply: &Value) -> String {
    let format = format!("--format={format}");
    let [name, build] = ["input", "assembly"].map(|part| reply[part].as_str().unwrap().to_owned());
    let mut args = vec![&*format, operation, &name];
    if operation == "annotate" {
        // Whatever the reply holds is what was asked for.
        let has = |part: &str| !reply[part].is_null();
        if has("gnomad") {
            args.extend(["--fields", SINGLE_VALUES]);
        } else if !has("not_held") {
            args.extend(["--transcripts", "all"]);
        }
    }
    let mut reply = reply.clone();
    if let Some(gnomad) = reply.get_mut("gnomad").and_then(Value::as_object_mut) {
        gnomad.retain(|part, _| !["groups", "highest"].contains(&&**part));
    }
    if format.ends_with("tsv") && reply.get("not_held").is_some() {
        // A table names its fields, and the service sends no summary then.
        let fields = reply.as_object_mut().unwrap();
        fields.retain(|part, _| !["summary", "nothing_found", "not_held"].contains(&&**part));
        reply["releases"].as_object_mut().unwrap().remove("gnomad");
    }
    let (out, _) = replay(
        command().env("HGVS_ASSEMBLY", build).args(args),
        200,
        &reply.to_string(),
    )
    .unwrap();
    let text = [out.stdout, out.stderr].map(|bytes| String::from_utf8(bytes).unwrap());
    let expected = i32::from(reply["valid"] == false);
    assert_eq!(
        out.status.code(),
        Some(expected),
        "{operation} {name}: {}",
        text[1]
    );
    text.concat()
}

/// The cells of a column, one for each row.
fn column(table: &str, name: &str) -> Vec<String> {
    let mut lines = table.lines().map(|line| line.split('\t'));
    let at = lines.next().unwrap().position(|cell| cell == name).unwrap();
    lines
        .map(|mut line| line.nth(at).unwrap().to_owned())
        .collect()
}

/// The notes in a text, in their order.
fn notes(text: &str) -> Vec<&str> {
    let notes = text.lines().filter_map(|line| line.split_once("\tnote: "));
    notes.map(|(_, note)| note).collect()
}

/// The sentence stands in a note of the text and in every row of the table.
fn stands_in_both(name: &str, sentence: &str) {
    let reply = answer("search", name);
    let text = told("search", "text", &reply);
    let note = format!("{name}\tnote: {sentence}\n");
    assert_eq!(text.matches(&note).count(), 1, "{text}");
    let notes = column(&told("search", "tsv", &reply), "note");
    assert!(!notes.is_empty());
    for note in notes {
        assert!(note.contains(sentence), "{note}");
    }
}

#[test]
fn a_number_of_another_change_is_said_first() {
    let kras = "ClinVar lists rs121913529 for NM_004985.5:c.35G>A, NM_004985.5:c.35G>T and NM_004985.5:c.35G>C, not for this change.";
    let braf = "ClinVar lists rs113488022 for NM_004333.6:c.1799T>A and NM_004333.6:c.1799T>G, not for this change.";
    for (name, sentence) in [
        ("BRAF V600E rs121913529", kras),
        ("BRAF V600K rs113488022", braf),
        ("BRAF c.1799T>A rs121913529", kras),
    ] {
        stands_in_both(name, sentence);
        let reply = answer("search", name);
        let text = told("search", "text", &reply);
        assert_eq!(
            text.lines().nth(1).unwrap(),
            format!("{name}\tnote: {sentence}")
        );
        for note in column(&told("search", "tsv", &reply), "note") {
            assert!(note.starts_with(sentence), "{note}");
        }
    }
    stands_in_both(
        "BRAF V600E rs999999999999",
        "ClinVar doesn't hold rs999999999999, so it wasn't compared with this change.",
    );
}

#[test]
fn an_older_count_is_said_beside_a_protein_name_that_agrees() {
    stands_in_both(
        "HBB c.20A>T p.E6V",
        "A protein name in the text counts without the first amino acid. Today it's p.(Glu7Val).",
    );
    stands_in_both(
        "F5 c.1601G>A p.R506Q",
        "A protein name in the text counts without the first 28 amino acids. Today it's p.(Arg534Gln).",
    );
}

/// A text can hold the old name and today's. Only the answer says which is the old one.
#[test]
fn the_name_that_counts_in_an_older_way_is_the_one_that_the_answer_calls_old() {
    for (name, sentence) in [
        (
            "F5 R506Q (p.Arg534Gln) rs6025",
            "R506Q counts without the first 28 amino acids. Today it's p.(Arg534Gln).",
        ),
        (
            "HBB E6V (p.Glu7Val) rs334",
            "E6V counts without the first amino acid. Today it's p.(Glu7Val).",
        ),
        (
            "SOD1 A4V (p.Ala5Val) rs121912442",
            "A4V counts without the first amino acid. Today it's p.(Ala5Val).",
        ),
    ] {
        stands_in_both(name, sentence);
        // An older name of the DNA says nothing about how the protein counts.
        let mut reply = answer("search", name);
        reply["read_as"]["old_name"] = json!("6174delT");
        let text = told("search", "text", &reply);
        assert!(
            text.contains("\tnote: A protein name in the text counts "),
            "{text}"
        );
    }
}

/// `annotate` has no line about the reading, so its text says the same as its table.
#[test]
fn the_text_of_an_annotation_says_how_the_name_was_read() {
    let by_default = "Read as NM_000249.4:c.1852_1854del on the gene's default transcript. The paper may mean another.";
    for (name, sentences) in [
        (
            "BRCA2 6174delT rs80359550",
            &[
                "By today's numbers the text would mean NM_000059.4:c.6174delT.",
                "ClinVar lists 6174delT as another name for this variant.",
            ][..],
        ),
        (
            "MECP2 c.3G>A (p.Met1Ile) VCV003336910",
            &["Not compared: p.Met1Ile."],
        ),
        (
            "rs113488022 V640E",
            &["V640E is what this change gives on NM_001374258.1."],
        ),
        (
            "MLH1 c.1852_1854del (p.Lys616[2]) VCV000017080",
            &[by_default, "Not compared: p.Lys616[2]."],
        ),
    ] {
        let reply = answer("annotate", name);
        let text = told("annotate", "text", &reply);
        assert_eq!(notes(&text), sentences, "{text}");
        // The table has what qualifies ClinVar's classification too, and the text has it beside the record.
        for sentence in sentences {
            let table = column(&told("annotate", "tsv", &reply), "note");
            assert!(
                table.iter().all(|note| note.contains(sentence)),
                "{table:?}"
            );
        }
    }
}

#[test]
fn a_frameshift_says_that_a_report_may_mean_another_one() {
    let found = "We found 1 DNA change in ClinVar May 2026 for this frameshift, but a report may mean another one.";
    stands_in_both("TMEM230 L88fs", found);
    stands_in_both(
        "NP_001009923.1:p.Leu151fs",
        &format!(
            "{found} ClinVar record 3618860 lists L88fs. On NP_001009923.1 we get L151Sfs*26."
        ),
    );
}

#[test]
fn a_record_filed_as_a_haplotype_says_so() {
    let filed = "classified as a haplotype of this change alone";
    for (operation, name) in [
        ("search", "RAG1 c.987del"),
        ("annotate", "NM_000448.3:c.987del"),
    ] {
        let reply = answer(operation, name);
        let text = told(operation, "text", &reply);
        let line = text
            .lines()
            .find(|line| line.contains("\tClinVar 624577\t"));
        assert!(line.unwrap().contains(&format!("\t{filed}")), "{text}");
        let notes = column(&told(operation, "tsv", &reply), "note");
        assert_eq!(notes, [format!("ClinVar 624577: {filed}")]);
    }
}

#[test]
fn a_number_of_several_changes_keeps_what_qualifies_each_class() {
    let reply = answer("search", "rs121913529");
    let table = told("search", "tsv", &reply);
    let notes = column(&table, "note");
    let mut some = 0;
    for (variant, note) in reply["variants"].as_array().unwrap().iter().zip(notes) {
        for record in variant["clinvar"]["records"].as_array().unwrap() {
            let id = &record["variant_id"];
            if let Some(message) = record["somatic_only"]["message"].as_str() {
                assert!(note.contains(&format!("ClinVar {id}: {message}")), "{note}");
                some += 1;
            } else {
                assert!(!note.contains("not inherited"), "{note}");
            }
        }
    }
    assert!(some > 0);
}

/// These commands promise one line for each name, so the text says it on standard error. Their tables
/// have it in the last column.
#[test]
fn a_command_with_one_name_says_what_the_service_adds() {
    let shank = answer("g-to-c", "NC_000022.10:g.51113008C>A");
    let message = shank["note"]["message"].as_str().unwrap();
    let compared = "p.Phe124Leu and MT-ND5 weren't compared.";
    let mitochondrial = "NC_012920.1(MT-ND5):m.12706T>C (p.Phe124Leu)";
    for (operation, reply, sentence) in [
        ("g-to-c", shank.clone(), message),
        ("normalize", answer("normalize", mitochondrial), compared),
        ("validate", answer("validate", mitochondrial), compared),
        (
            "c-to-p",
            answer("c-to-p", "NM_000157.4:c.1226A>G"),
            "2 bases from a splice site, so it may affect splicing.",
        ),
    ] {
        let text = told(operation, "text", &reply);
        assert!(text.contains(&format!(": note: {sentence}\n")), "{text}");
        let table = told(operation, "tsv", &reply);
        assert!(
            table
                .lines()
                .next()
                .unwrap()
                .ends_with("\terror_message\tnote")
        );
        assert_eq!(column(&table, "note"), [sentence], "{operation}");
        assert_eq!(column(&table, "error_message"), [""], "{operation}");
        assert_eq!(column(&table, "error_code"), [""], "{operation}");
        assert_eq!(column(&table, "status"), ["ok"], "{operation}");
    }
    let stated = "On GRCh37 the genome has other bases here than NM_001372044.2. Typing this name can lead to another place. Copy the chromosome name instead.";
    let mut newer = shank;
    newer["note"]["message"] = json!(stated);
    assert!(told("g-to-c", "text", &newer).contains(stated));
    assert!(told("g-to-c", "tsv", &newer).contains(stated));
}

#[test]
fn two_sentences_with_one_code_both_stay() {
    let mut reply = answer("annotate", "NC_000022.10:g.51113008C>A");
    let first = reply["names"][0].clone();
    let own = first["transcript"].as_str().unwrap().to_owned();
    let add = |reply: &mut Value, transcript: &str, message: &str| {
        let text = first.to_string().replace(&own, transcript);
        let mut name: Value = serde_json::from_str(&text).unwrap();
        name["canonical"] = json!(false);
        name.as_object_mut().unwrap().remove("label");
        name["note"]["message"] = json!(message.replace(&own, transcript));
        reply["names"].as_array_mut().unwrap().push(name);
    };
    let same = first["note"]["message"].as_str().unwrap();
    let other = format!(
        "On GRCh37 the genome has other bases here than {own}, and this name also describes that difference."
    );
    add(&mut reply, "NM_900001.1", same);
    add(&mut reply, "NM_900002.1", &other);
    let other = other.replace(&own, "NM_900002.1");
    let text = told("annotate", "text", &reply);
    let shared = format!("{same} The same for NM_900001.1.");
    assert_eq!(notes(&text), [&shared, &other], "{text}");
    // In a table each stands in the row of its transcript.
    let table = column(&told("annotate", "tsv", &reply), "note");
    let of_second = same.replace(&own, "NM_900001.1");
    for (note, own) in table.iter().zip([same, &of_second, &other]) {
        assert!(
            note.starts_with(own) && !note.contains("The same for"),
            "{note}"
        );
    }
}

/// Only equal sentences are one.
#[test]
fn a_sentence_that_begins_like_another_stays() {
    let mut reply = answer("search", "HBB c.20A>T p.E6V");
    let said = [
        "Check record 12.",
        "Check record 12.2 instead.",
        "Check record 12.",
    ];
    reply["read_as"]["said"] = json!(said);
    let text = told("search", "text", &reply);
    assert_eq!(notes(&text)[..2], said[..2], "{text}");
    let note = &column(&told("search", "tsv", &reply), "note")[0];
    assert!(
        note.starts_with("Check record 12. Check record 12.2 instead. A protein"),
        "{note}"
    );
    assert_eq!(note.matches("Check record 12. ").count(), 1);
}

/// A sentence of the service stands for a field only if it has the whole number.
#[test]
fn a_number_within_another_one_is_still_said() {
    let mut reply = answer("search", "BRAF c.1799T>A rs121913529");
    let longer = "ClinVar has rs121913529 for another change.";
    reply["read_as"]["said"] = json!([longer]);
    let other = json!({"number": "rs1219", "listed_for": ["NM_000001.1:c.1A>G"]});
    reply["read_as"]["numbers_beside"]
        .as_array_mut()
        .unwrap()
        .push(other);
    let sentence = "ClinVar lists rs1219 for NM_000001.1:c.1A>G, not for this change.";
    let text = told("search", "text", &reply);
    assert_eq!(notes(&text)[..2], [longer, sentence], "{text}");
    assert!(!text.contains("ClinVar lists rs121913529"), "{text}");
    let note = &column(&told("search", "tsv", &reply), "note")[0];
    assert!(note.starts_with(&format!("{longer} {sentence}")), "{note}");
}

#[test]
fn a_record_of_an_older_count_keeps_what_qualifies_it() {
    let mut reply = answer("search", "SOD1 V119L");
    reply["older_count"][0]["clinvar"]["records"][0]["filed_as"] = json!("haplotype");
    let id = &reply["older_count"][0]["clinvar"]["records"][0]["variant_id"];
    let filed = format!("(ClinVar {id}: classified as a haplotype of this change alone)");
    let text = told("search", "text", &reply);
    let older = notes(&text)
        .into_iter()
        .find(|note| note.contains("older count"));
    assert!(older.unwrap().contains(&filed), "{text}");
    for note in column(&told("search", "tsv", &reply), "note") {
        assert!(note.contains(&filed), "{note}");
    }
}

/// Each thing once, and what contradicts the question first.
#[test]
fn the_text_of_a_search_says_each_thing_once_and_the_contradiction_first() {
    for (name, first, once) in [
        (
            "HBB Q39X",
            "This number isn't today's.",
            "X was read as a stop.",
        ),
        (
            "TAZ c.590G>T",
            "TAZ is also a name of WWTR1.",
            "TAZ is TAFAZZIN today.",
        ),
        (
            "BRAF c.1799T>A rs121913529",
            "ClinVar lists rs121913529 for ",
            "not for this change.",
        ),
    ] {
        let text = told("search", "text", &answer("search", name));
        assert!(notes(&text)[0].starts_with(first), "{text}");
        assert_eq!(text.matches(once).count(), 1, "{text}");
        assert!(!text.contains("another rs number"), "{text}");
    }
}

#[test]
fn a_note_on_one_transcript_stands_in_its_row_only() {
    let reply = answer("annotate", "NC_000009.12:g.133257521T>C");
    let names = reply["names"].as_array().unwrap();
    let message = names[0]["note"]["message"].as_str().unwrap();
    let mut search = answer("search", "17:7577538 C>T");
    search["names"] = json!(names);
    for (operation, reply) in [("annotate", &reply), ("search", &search)] {
        let table = column(&told(operation, "tsv", reply), "note");
        let has: Vec<_> = table.iter().map(|note| note.contains(message)).collect();
        assert_eq!(has, [true, false], "{operation}: {table:?}");
        assert_eq!(told(operation, "text", reply).matches(message).count(), 1);
    }
}

/// First what contradicts the question, then what makes the answer doubtful, then corrections, what was
/// left out, and what else is known.
#[test]
fn several_sentences_keep_a_fixed_order() {
    let mut reply = answer("search", "BRAF c.1799T>A rs121913529");
    reply["read_as"]["older_count"] = json!({"left_out": 1, "protein": "p.(Val600Glu)"});
    reply["genes_without_canonical"] = json!(["GENE1"]);
    reply["names"][0]["from_splice_site"] = json!(3);
    let note = &column(&told("search", "tsv", &reply), "note")[0];
    let places: Vec<_> = [
        "ClinVar lists rs121913529 for ",
        "15 of 21 submissions: somatic, not inherited",
        "Today it's p.(Val600Glu).",
        "The service has no canonical transcript of GENE1.",
        "3 bases from a splice site",
    ]
    .map(|part| note.find(part))
    .into();
    assert!(
        places.iter().all(Option::is_some) && places.is_sorted(),
        "{note}"
    );
}
