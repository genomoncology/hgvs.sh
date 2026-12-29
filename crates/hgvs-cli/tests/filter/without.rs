//! The words of a ClinVar cell without a classification, as a filter's words. The rows and what each
//! cell says are worked out by hand from what the made-up service knows.

use super::in_a_page::{Page, agrees};
use super::{HEADER, command, lookups, pipe, summary};
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Reply = (u16, String, Vec<(String, String)>);

const TOGETHER: &str = "Only together with others";
const NOT_LISTED: &str = "No classification";
/// Every word, and no other.
const WORDS: [&str; 11] = [
    "No record",
    TOGETHER,
    "As the haplotype",
    "Name listed for another change",
    "Listed without a place",
    "Listed without an exact place",
    "Name listed on the other build",
    "Name listed, not compared",
    "Name listed",
    "None found",
    NOT_LISTED,
];

/// ClinVar has no record of the change, and lists a name of it in another one.
fn listed(place: Option<&str>) -> Value {
    let mut entry = json!({"variant_id": 7, "name": "NM_000001.1:c.1A>T"});
    match place {
        Some(place) => entry["place"] = json!(place),
        None => entry["change"] = json!("NC_000001.11:g.9A>T"),
    }
    json!({"status": "no_match", "listed_by_name": [entry]})
}

/// A row's name in the file, what ClinVar says of it, and the words of its cells for `clinvar` and
/// `clinvar_tumor`, from a service with the list of names. An empty one has none.
fn states() -> Vec<(&'static str, Value, &'static str, &'static str)> {
    let one = |kind: &str, text: Value| json!({"kind": kind, "text": text});
    let records = |records: &[&[Value]]| {
        let records = records.iter().enumerate();
        let records = records
            .map(|(at, found)| json!({"variant_id": at + 1, "classifications": found}))
            .collect::<Vec<_>>();
        json!({"records": records})
    };
    let haplotype =
        |name: &str| json!({"status": "no_match", "as_haplotype": {"variant_id": 5, "name": name}});
    let together = json!({"variant_id": 3, "combinations": [{"variant_id": 4, "with": []}]});
    let mut beside = records(&[&[one("germline", json!("Likely pathogenic"))]]);
    beside["only_together"] = together.clone();
    beside["listed_by_name"] = listed(None)["listed_by_name"].clone();
    let path = || one("germline", json!("Pathogenic"));
    let oncogenic = || one("oncogenicity", json!("Oncogenic"));
    let none = || json!({"status": "no_match"});
    vec![
        ("inherited", records(&[&[path()]]), "Pathogenic", NOT_LISTED),
        (
            "both",
            records(&[&[one("germline", json!("Benign")), oncogenic()]]),
            "Benign",
            "Oncogenic",
        ),
        (
            "tumor",
            records(&[&[one("somatic_clinical_impact", json!("Tier I - Strong"))]]),
            NOT_LISTED,
            "Tier I - Strong",
        ),
        ("none", none(), "No record", "No record"),
        (
            "together",
            json!({"status": "no_match", "only_together": together}),
            TOGETHER,
            TOGETHER,
        ),
        (
            "ten",
            haplotype("CYP2C19*10"),
            "As the haplotype",
            "As the haplotype",
        ),
        (
            "two",
            haplotype("CYP2D6*2"),
            "As the haplotype",
            "As the haplotype",
        ),
        ("another", listed(None), WORDS[3], WORDS[3]),
        ("no_place", listed(Some("none")), WORDS[4], WORDS[4]),
        ("not_exact", listed(Some("not_exact")), WORDS[5], WORDS[5]),
        ("other", listed(Some("other_build")), WORDS[6], WORDS[6]),
        ("compared", listed(Some("not_compared")), WORDS[7], WORDS[7]),
        ("no_change", listed(Some("no_change")), WORDS[8], WORDS[8]),
        ("newer", listed(Some("a_new_reason")), WORDS[8], WORDS[8]),
        ("none_too", none(), "No record", "No record"),
        (
            "evidence",
            records(&[&[one("no_classification", json!("evidence_only"))]]),
            NOT_LISTED,
            NOT_LISTED,
        ),
        (
            "untold",
            records(&[&[one("germline", Value::Null)]]),
            NOT_LISTED,
            NOT_LISTED,
        ),
        // An empty text is none, and so is one of spaces.
        (
            "blank",
            records(&[&[one("germline", json!("")), one("oncogenicity", json!("  "))]]),
            NOT_LISTED,
            NOT_LISTED,
        ),
        // Two records of one variant. A cell says what either has.
        (
            "apart",
            records(&[&[path()], &[oncogenic()]]),
            "Pathogenic",
            "Oncogenic",
        ),
        (
            "partly",
            records(&[&[one("germline", Value::Null)], &[path()]]),
            "Pathogenic",
            NOT_LISTED,
        ),
        ("beside", beside, "Likely pathogenic", NOT_LISTED),
        // The cell for tumors shows the second and an empty place for the first. No filter can judge it.
        (
            "half",
            records(&[&[one("somatic_clinical_impact", Value::Null), oncogenic()]]),
            NOT_LISTED,
            "",
        ),
    ]
}

/// The rows of [`states`], one that the service refuses, one that it fails for, and one that can't
/// be looked up.
fn vcf() -> String {
    let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n");
    for (at, (id, ..)) in states().into_iter().enumerate() {
        vcf += &format!("chr1\t{}\t{id}\tA\tT\t.\tPASS\t.\n", at + 1);
    }
    vcf + "chr1\t90\trefused\tA\tN\t.\tPASS\t.\nchr9\t91\tfailed\tA\tT\t.\tPASS\t.\nchr1\t92\tskipped\tA\t<DEL>\t.\tPASS\t.\n"
}

fn service(has_names: Option<bool>) -> impl Fn(&Call) -> Reply + Send + Sync {
    move |call: &Call| {
        if call.path == "/info" {
            let mut info = super::super::elsewhere::RECORDED["info"].clone();
            info["clinvar_combinations"] = json!(has_names);
            return (200, info.to_string(), Vec::new());
        }
        lookups::reply_to(call, &|variant: &str| {
            let place: usize = variant.split('|').nth(1).unwrap().parse().unwrap();
            let name = |transcript: &str, canonical: bool, consequence: &str| {
                let hgvs_c = format!("{transcript}:c.1A>T");
                let mut name = json!({"transcript": transcript, "gene": "GENE", "canonical": canonical, "hgvs_c": hgvs_c,
                    "consequence": consequence, "protein": {"prediction": "known", "hgvs_p": "NP_000001.1:p.(Val1Glu)"}});
                // Only a request for whole names gets these.
                if call.body.contains("\"names\"") {
                    name["catalog"] = json!("refseq");
                    name["strand"] = json!("+");
                }
                name
            };
            let names = [
                name("NM_000001.1", true, "missense"),
                name("NM_000002.1", false, "nonsense"),
            ];
            json!({"names": names, "clinvar": states()[place - 1].1})
        })
    }
}

/// The names of the rows that the command keeps, and how many alleles nobody can judge.
fn kept(service: &(impl Fn(&Call) -> Reply + Send + Sync), line: &str) -> (Vec<String>, Value) {
    let args = ["--tsv", "vcf", "-", "--columns", "id", "--filter", line];
    let out = pipe(service, &vcf(), &args).0;
    let text = String::from_utf8(out.stdout.clone()).unwrap();
    let rows = text.lines().skip(1).map(str::to_owned).collect();
    let errors = String::from_utf8_lossy(&out.stderr);
    let counts = errors.lines().find(|line| line.starts_with('{'));
    let counts: Value =
        serde_json::from_str(counts.unwrap_or_else(|| panic!("{line}: {errors}"))).unwrap();
    (rows, counts["alleles_unknown"].clone())
}

/// The names of the rows whose cell says this, in the file's order.
fn saying(column: &str, word: &str, has_names: bool) -> Vec<&'static str> {
    let says = |word: &'static str| match word {
        "No record" if !has_names => "None found",
        word => word,
    };
    let rows = states().into_iter();
    let rows = rows.filter(|&(_, _, inherited, tumor)| {
        let own = if column == "clinvar" {
            inherited
        } else {
            tumor
        };
        says(own) == word
    });
    rows.map(|(id, ..)| id).collect()
}

const COLUMNS: [&str; 2] = ["clinvar", "clinvar_tumor"];
/// Refused, failed, and of a kind that can't be looked up.
const UNANSWERED: usize = 3;

#[test]
fn each_word_finds_the_rows_whose_cell_says_it() {
    for (says, has_names) in [(Some(true), true), (Some(false), false), (None, false)] {
        let service = service(says);
        for column in COLUMNS {
            // A classification without a text beside another leaves the condition open.
            let open = usize::from(column == "clinvar_tumor");
            for word in WORDS {
                let wanted = saying(column, word, has_names);
                // Behind "None found" may be any of the words for another record, and "No record".
                let is_unsure = !has_names && !["None found", NOT_LISTED].contains(&word);
                let unsure = if is_unsure { 2 } else { 0 };
                let what = format!("{column} {word} {says:?}");
                for line in [
                    format!("{column} = \"{word}\""),
                    format!("{column} has \"{word}\""),
                    format!(
                        "{column} in (\"{}\")",
                        word.to_uppercase().replace(' ', "_")
                    ),
                    format!("not {column} != \"{word}\""),
                ] {
                    let (rows, unknown) = kept(&service, &line);
                    assert_eq!(rows, wanted, "{line} {says:?}");
                    assert_eq!(unknown, UNANSWERED + unsure, "{line} {says:?}");
                }
                let others = states().into_iter().map(|(id, ..)| id);
                let others: Vec<_> = others
                    .filter(|id| !wanted.contains(id))
                    .filter(|id| !is_unsure || !["none", "none_too"].contains(id))
                    .collect();
                let (rows, _) = kept(&service, &format!("not {column} = \"{word}\""));
                assert_eq!(rows, others, "not {what}");
                // Beside a classification, `=` and `has` leave the same open as before.
                let with = format!("{column} in (Benign, \"{word}\")");
                let (rows, unknown) = kept(&service, &with);
                let benign = if column == "clinvar" { "both" } else { "" };
                let both = states().into_iter().map(|(id, ..)| id);
                let both: Vec<_> = both
                    .filter(|id| wanted.contains(id) || *id == benign)
                    .collect();
                assert_eq!(rows, both, "{with} {says:?}");
                // A classification without a text may be benign, alone and beside another record.
                let untold = match (column, word) {
                    ("clinvar", NOT_LISTED) => 1,
                    ("clinvar", _) => 3,
                    (_, NOT_LISTED) => 0,
                    _ => 1,
                };
                assert_eq!(
                    unknown,
                    UNANSWERED + unsure + untold + open,
                    "{with} {says:?}"
                );
            }
        }
    }
}

#[test]
fn a_page_says_what_the_command_says() {
    // The command stops at a service that fails, and a page goes on.
    let vcf = vcf();
    let vcf: String = vcf
        .split_inclusive('\n')
        .filter(|line| !line.contains("failed"))
        .collect();
    for says in [Some(true), None] {
        let service = service(says);
        for args in [
            &["--filter", "clinvar = \"No record\""][..],
            &[
                "--filter",
                "clinvar in (\"None found\", Pathogenic)",
                "--keep-unknown",
            ],
            &[
                "--filter",
                "not clinvar has (\"No record\", Benign)",
                "--sort",
                "clinvar_id desc",
            ],
            &[
                "--filter",
                "clinvar_tumor = \"No classification\" and clinvar = Pathogenic",
            ],
            &[
                "--filter",
                "clinvar = \"As the haplotype\" or clinvar = missing and position < 5",
                "--columns",
                "id,clinvar,clinvar_tumor,clinvar.status,matched",
            ],
            &[
                "--filter",
                "clinvar_tumor has \"Name listed\" and clinvar_stars = missing",
            ],
        ] {
            assert!(agrees(&service, &vcf, args), "{args:?}");
        }
    }
}

/// A page with every row looked up, as the page of a service with or without the list opens it.
fn open<'a>(
    service: &'a (dyn Fn(&Call) -> Reply + Send + Sync),
    vcf: &'a str,
    has_names: bool,
    filter: &str,
) -> Page<'a> {
    let mut ask = json!({"filter": filter, "columns": ["id", "clinvar", "clinvar_tumor"]});
    if has_names {
        ask["capabilities"] = json!({"assembly": "GRCh38", "gnomad": true, "hemizygotes": true, "combinations": true});
    }
    Page::open(service, vcf, &ask).unwrap()
}

/// What a page shows in a cell, by the words that the package gives it.
fn shown(cell: &Value, words: &Value, has_names: bool) -> String {
    let without = &words["without"];
    let text = match cell {
        Value::String(text) if text.is_empty() => &without["empty"],
        // Each record has its place in the cell.
        Value::String(text) => return text.trim_matches('|').to_owned(),
        cell if cell["state"] != "none" => &words["states"][cell["state"].as_str().unwrap()],
        cell if cell["reason"].is_null() => &without[if has_names { "none" } else { "unsure" }],
        cell => &cell["reason"],
    };
    text.as_str().unwrap().to_owned()
}

// The same counts survive a service failure, with the failure beside them.
fn counted(
    service: &(impl Fn(&Call) -> Reply + Send + Sync),
    vcf: &str,
    has_names: bool,
    filter: &str,
    ask: &Value,
) -> Value {
    let count = |vcf: &str| {
        let mut page = open(service, vcf, has_names, filter);
        let first = page.wait(ask)?;
        if first["soFar"].is_null() {
            return Ok(first);
        }
        page.work()?;
        page.wait(ask)
    };
    let mut found = count(vcf).unwrap();
    assert_eq!(
        found.as_object_mut().unwrap().remove("failed"),
        Some(json!(1))
    );
    let refused = vcf.replace("chr9\t91\tfailed\tA\tT", "chr1\t91\trefused_again\tA\tN");
    assert_eq!(found, count(&refused).unwrap());
    found
}

#[test]
fn the_choices_add_up_and_each_lists_the_rows_whose_cell_says_it() {
    let vcf = vcf();
    for has_names in [true, false] {
        let service = service(Some(has_names));
        let mut page = open(&service, &vcf, has_names, "");
        let words = page.ask(&json!({"do": "viewer_words"})).unwrap();
        let mut said = [BTreeMap::new(), BTreeMap::new()];
        for line in page.cells() {
            for (at, said) in said.iter_mut().enumerate() {
                let word = shown(&line[at + 1], &words, has_names);
                // The haplotype's name follows the word.
                let word = match word.split_once("As the haplotype ") {
                    Some(_) => "As the haplotype".to_owned(),
                    None => word,
                };
                let rows: &mut Vec<Value> = said.entry(word).or_default();
                rows.push(line[0].clone());
            }
        }
        for (column, said) in COLUMNS.into_iter().zip(&said) {
            // With a condition on the column the reader looks every row up, and counts them all.
            let own = format!("{column} = missing");
            let choices = counted(
                &service,
                &vcf,
                has_names,
                &own,
                &json!({"do": "choices", "field": column}),
            );
            let mut total = choices["unavailable"].as_u64().unwrap();
            let open = u64::from(column == "clinvar_tumor");
            assert_eq!(total, UNANSWERED as u64 + open, "{choices}");
            let mut reasons = 0;
            for choice in choices["values"].as_array().unwrap() {
                let value = choice["value"].as_str().unwrap();
                let wanted = saying(column, value, has_names);
                assert_eq!(json!(wanted), json!(said[value]), "{column} {value}");
                assert_eq!(choice["count"], wanted.len(), "{column} {value}");
                assert_eq!(choice["terms"], json!([value]));
                assert_eq!(kept(&service, &format!("{column} = \"{value}\"")).0, wanted);
                total += choice["count"].as_u64().unwrap();
                if WORDS.contains(&value) {
                    reasons += choice["count"].as_u64().unwrap();
                }
            }
            assert_eq!(total, vcf.matches("\tPASS\t").count() as u64, "{choices}");
            // The words are the parts of `missing`, but for the one that no word fits.
            assert_eq!(choices["missing"], reasons + open, "{choices}");
            // The classifications first, then the words in their order.
            let values = choices["values"].as_array().unwrap().iter();
            let places: Vec<_> = values
                .map(|choice| WORDS.iter().position(|word| choice["value"] == **word))
                .collect();
            assert!(places.is_sorted(), "{choices}");
        }
    }
}

#[test]
fn before_a_lookup_the_choices_have_the_words_that_the_service_can_give() {
    let vcf = vcf();
    for (has_names, lacks) in [(true, "None found"), (false, "No record")] {
        let service = service(Some(has_names));
        let mut ask = json!({});
        if has_names {
            ask["capabilities"] = json!({"assembly": "GRCh38", "gnomad": true, "hemizygotes": true, "combinations": true});
        }
        let mut page = Page::start(&service, &vcf, &ask, None).unwrap();
        page.read().unwrap();
        for (column, terms) in COLUMNS.into_iter().zip([25, 10]) {
            let choices = page
                .wait(&json!({"do": "choices", "field": column}))
                .unwrap();
            let values = choices["values"].as_array().unwrap().iter();
            let values: Vec<_> = values.map(|one| one["value"].as_str().unwrap()).collect();
            let wanted = WORDS.into_iter().filter(|word| *word != lacks);
            assert_eq!(values[terms..], wanted.collect::<Vec<_>>());
        }
    }
}

#[test]
fn the_fields_list_the_words_that_the_screens_have() {
    let run = |args: &[&str]| {
        let out = command().args(args).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let json = run(&["--json", "filter-fields"]);
    let fields = json
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let with: Vec<_> = fields.filter(|field| !field["without"].is_null()).collect();
    let names: Vec<_> = with.iter().map(|field| &field["name"]).collect();
    assert_eq!(json!(names), json!(COLUMNS));
    for field in &with {
        assert_eq!(field["without"], json!(WORDS));
        // None of them is a term, so none can be in a group of terms.
        let terms = field["values"].as_array().unwrap();
        assert!(
            terms
                .iter()
                .all(|term| !WORDS.contains(&term.as_str().unwrap()))
        );
    }
    let listed = format!("For no value: {}\n", WORDS.join("; "));
    assert_eq!(run(&["filter-fields"]).matches(&listed).count(), 2);
    let table = run(&["--tsv", "filter-fields"]);
    assert_eq!(
        table.matches(&format!("\t{}\n", WORDS.join("|"))).count(),
        2
    );
    let service = service(None);
    let mut page = Page::start(&service, "", &json!({}), None).unwrap();
    let words = page.ask(&json!({"do": "viewer_words"})).unwrap();
    assert_eq!(words["without"]["all"], json!(WORDS));
    assert_eq!(words["without"]["none"], words["states"]["none"]);
    let own: BTreeSet<_> = WORDS.into_iter().collect();
    assert_eq!(own.len(), WORDS.len());
}

#[test]
fn a_word_stands_alone_and_a_wrong_one_is_named() {
    let service = service(Some(true));
    let mut page = Page::start(&service, "", &json!({}), None).unwrap();
    let mut read = |line: &str| page.ask(&json!({"do": "read_filter", "text": line}));
    let condition = json!({"field": "clinvar", "not": true, "test": "has",
        "values": ["Pathogenic", "No record", "Name listed, not compared"], "orMissing": true});
    let line = "not clinvar has (pathogenic, no_record, 'name listed,not compared', missing)";
    assert_eq!(read(line).unwrap()[0]["simple"], condition);
    for (line, message) in [
        (
            "clinvar = \"Pathogenic; No record\"",
            "'Pathogenic; No record' at character 11 is more than one value for clinvar. Write each one in its own quotes: (\"Pathogenic\", \"No record\").",
        ),
        (
            "clinvar has \"No record, Name listed, not compared, Benign\"",
            "'No record, Name listed, not compared, Benign' at character 13 is more than one value for clinvar. Write each one in its own quotes: (\"No record\", \"Name listed, not compared\", \"Benign\").",
        ),
        (
            "clinvar_tumor = \"No recrod\"",
            "Unknown clinvar_tumor 'No recrod' at character 17. Did you mean 'No record'?",
        ),
        (
            "gene = TP53 and clinvar_tumor_use = \"No record\"",
            "Unknown clinvar_tumor_use 'No record' at character 37.",
        ),
    ] {
        let fault = read(line).unwrap_err();
        let said = fault["message"].as_str().unwrap();
        assert!(said.starts_with(message), "{line}: {said}");
    }
    let written = page
        .ask(&json!({"do": "write_condition", "condition": condition}))
        .unwrap();
    assert_eq!(
        written,
        "not clinvar has (Pathogenic, \"No record\", \"Name listed, not compared\", missing)"
    );
}

/// `missing` is all of them together, as before, and the command asks no more than before.
#[test]
fn missing_and_the_filters_of_before_need_no_word_of_the_service() {
    for has_names in [true, false] {
        let service = service(Some(has_names));
        for line in ["clinvar = missing", "not clinvar = Benign"] {
            let (out, calls) = pipe(
                &service,
                &vcf(),
                &["--json", "vcf", "-", "--batch-size", "5", "--filter", line],
            );
            assert!(calls.iter().all(|call| call.path != "/info"), "{line}");
            assert_eq!(summary(&out)["rows_read"], 25, "{}", summary(&out));
        }
        let words = WORDS.map(|word| format!("\"{word}\"")).join(", ");
        let (all, open) = kept(&service, &format!("clinvar in ({words})"));
        // `missing` looks at each record by itself, so it also finds these two, whose cells have a text.
        let (missing, still_open) =
            kept(&service, "clinvar = missing and not id in (partly, apart)");
        assert_eq!((all, open), (missing, still_open));
    }
}

/// Without `/info` nobody can tell, so nothing is called "No record".
#[test]
fn a_service_that_says_nothing_of_itself_has_no_no_record() {
    let known = service(Some(true));
    let silent = |call: &Call| match &*call.path {
        "/info" => (404, "{}".to_owned(), Vec::new()),
        _ => known(call),
    };
    let (rows, unknown) = kept(&silent, "clinvar = \"No record\"");
    assert_eq!((rows.len(), unknown), (0, json!(UNANSWERED + 2)));
    let (rows, _) = kept(&silent, "clinvar = \"None found\"");
    assert_eq!(rows, ["none", "none_too"]);
}

/// A word is about the variant, so each transcript's line answers alike, and with a condition on the
/// transcript the line decides.
#[test]
fn each_line_of_a_table_and_each_bar_of_a_chart_knows_the_words() {
    for (has_names, word) in [(true, "No record"), (false, "None found")] {
        let service = service(Some(has_names));
        let lines = |filter: &str| {
            let columns = "id,transcript,matched";
            let args = [
                "--tsv",
                "vcf",
                "-",
                "--transcripts",
                "all",
                "--columns",
                columns,
                "--filter",
                filter,
            ];
            let out = pipe(&service, &vcf(), &args).0;
            String::from_utf8(out.stdout).unwrap()
        };
        let own = format!("clinvar = \"{word}\"");
        let both = "id\ttranscript\tmatched\nnone\tNM_000001.1\tyes\nnone\tNM_000002.1\tyes\n";
        let too = both
            .replace("none", "none_too")
            .replace("id\ttranscript\tmatched\n", "");
        assert_eq!(lines(&own), format!("{both}{too}"));
        let one = lines(&format!("{own} and transcript = NM_000002.1"));
        let first = |text: &str| text.replace("NM_000001.1\tyes", "NM_000001.1\tno");
        assert_eq!(one, first(&format!("{both}{too}")));

        // The same rows, all carried by one person.
        let carried: String = vcf()
            .lines()
            .map(|line| match line {
                line if line.starts_with("##") => format!("{line}\n"),
                line if line.starts_with('#') => format!("{line}\tFORMAT\tS\n"),
                line => format!("{line}\tGT\t0/1\n"),
            })
            .collect();
        let ask = json!({"do": "diagram", "kind": "effects", "within": own});
        let chart = counted(&service, &carried, has_names, "", &ask);
        let mut bars = chart["bars"].as_array().unwrap().iter();
        let bar = bars.find(|bar| bar["id"] == "missense").unwrap();
        assert_eq!(bar["count"], 2, "{chart}");
    }
}

/// A classification stays one if ClinVar happens to write it with the letters of a word. Nobody can
/// choose it, as it is no term that ClinVar uses, and no word counts it.
#[test]
fn a_classification_with_the_letters_of_a_word_is_none_of_that_word() {
    let germline = |text: &str| json!({"kind": "germline", "text": text});
    let tumor = |text: &str| json!({"kind": "oncogenicity", "text": text});
    let of =
        |entries: &[Value]| json!({"records": [{"variant_id": 1, "classifications": entries}]});
    let known = [
        ("none", json!({"status": "no_match"})),
        ("says_no", of(&[germline("No record"), tumor("No record")])),
        (
            "says_none",
            of(&[germline("None found"), tumor("None found")]),
        ),
        ("says_not", of(&[germline(NOT_LISTED), tumor(NOT_LISTED)])),
        ("empty", of(&[germline(""), tumor("")])),
        ("usual", of(&[germline("Benign"), tumor("Benign")])),
    ];
    let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n");
    for (at, (id, _)) in known.iter().enumerate() {
        vcf += &format!("chr1\t{}\t{id}\tA\tT\t.\tPASS\t.\n", at + 1);
    }
    let service = |call: &Call| {
        lookups::reply_to(call, &|variant: &str| {
            let place: usize = variant.split('|').nth(1).unwrap().parse().unwrap();
            json!({"names": [], "clinvar": known[place - 1].1})
        })
    };
    for has_names in [true, false] {
        let none = if has_names { "No record" } else { "None found" };
        for column in COLUMNS {
            let mut page = open(&service, &vcf, has_names, &format!("{column} = missing"));
            let choices = page
                .wait(&json!({"do": "choices", "field": column}))
                .unwrap();
            let mut found = Vec::new();
            for choice in choices["values"].as_array().unwrap() {
                let terms = choice["terms"].as_array().unwrap();
                let rows = if terms.is_empty() {
                    Vec::new()
                } else {
                    let terms: Vec<_> = terms.iter().map(Value::to_string).collect();
                    let filter = format!("{column} has ({})", terms.join(", "));
                    let mut page = open(&service, &vcf, has_names, &filter);
                    let rows = page.cells().into_iter();
                    let rows: Vec<_> = rows
                        .map(|line| line[0].as_str().unwrap().to_owned())
                        .collect();
                    assert_eq!(choice["count"], rows.len(), "{column} {choice}");
                    rows
                };
                let value = choice["value"].as_str().unwrap();
                found.push(format!("{value} {} {}", choice["count"], rows.join(",")));
            }
            let wanted = [
                "Benign 1 usual",
                "No classification 1 ",
                "No record 1 ",
                "None found 1 ",
                &format!("{none} 1 none"),
                "No classification 1 empty",
            ];
            assert_eq!(found, wanted, "{column} {has_names}");
            assert_eq!(choices["missing"], 2);
        }
    }
}

/// The advice in the summary has `missing` once, and each word once, whatever the line repeats.
#[test]
fn the_advice_to_use_has_lists_missing_once() {
    let service = |call: &Call| {
        lookups::reply_to(call, &|_: &str| {
            json!({"names": [], "clinvar": {"records": [{"variant_id": 1, "classifications":
                [{"kind": "germline", "text": "Pathogenic/Likely pathogenic"}]}]}})
        })
    };
    let vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t1\t.\tA\tT\t.\tPASS\t.\n"
    );
    for (listed, advice) in [
        ("Pathogenic", "clinvar has \"Pathogenic\"."),
        (
            "Pathogenic, Benign",
            "clinvar has (\"Pathogenic\", \"Benign\").",
        ),
        (
            "Pathogenic, missing",
            "clinvar has (\"Pathogenic\", missing).",
        ),
        (
            "missing, Pathogenic",
            "clinvar has (\"Pathogenic\", missing).",
        ),
        (
            "Pathogenic, missing, missing",
            "clinvar has (\"Pathogenic\", missing).",
        ),
        (
            "missing, Pathogenic, missing, Benign",
            "clinvar has (\"Pathogenic\", \"Benign\", missing).",
        ),
        (
            "missing, Pathogenic, \"No record\", no_record",
            "clinvar has (\"Pathogenic\", \"No record\", missing).",
        ),
    ] {
        for line in [
            format!("clinvar in ({listed})"),
            format!("clinvar in ({listed}) or clinvar in ({listed})"),
        ] {
            let args = ["vcf", "-", "--out-format", "vcf", "--filter", &line];
            let out = pipe(service, &vcf, &args).0;
            let said = String::from_utf8(out.stderr).unwrap();
            let end = format!("write has in place of = or in, as in {advice}");
            assert!(said.contains(&end), "{line}: {said}");
        }
    }
}
