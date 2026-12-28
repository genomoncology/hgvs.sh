//! What a web page asks beyond what the command shows: counts for each choice, the conditions of a
//! filter, lookups for the rows on screen, and data that changes while a file is open.

use super::{
    HEADER,
    generated::Dice,
    in_a_page::{ASKED, Page, agrees, agrees_after_trouble, made_up_file},
    language::classifications,
    lookups,
};
use crate::vcf::OTHER_GENOMES;
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tANNA\tBERT\n";
const GERMLINE: &str = "criteria provided, single submitter";

/// How many alleles the filter's answer is yes for.
fn matches(vcf: &str, filter: &str) -> usize {
    let ask = json!({"filter": filter, "columns": ["position", "alt", "matched"]});
    let mut page = Page::open(&lookups::service, vcf, &ask).unwrap();
    let table = page.save("tsv").unwrap();
    table.lines().filter(|line| line.ends_with("\tyes")).count()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn number(value: &Value) -> usize {
    usize::try_from(value.as_u64().unwrap()).unwrap()
}

#[test]
fn each_condition_leaves_what_a_filter_of_those_so_far_finds() {
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let vcf = made_up_file(&mut dice);
    let lookups = [
        "clinvar = \"Pathogenic\"",
        "gene = TP53",
        "not consequence = missense",
    ];
    let (mut limits, mut exact) = (0, 0);
    for round in 0..15 {
        let mut parts: Vec<_> = (0..3).map(|_| format!("({})", dice.line(1))).collect();
        if round % 3 > 0 {
            parts[0] = dice.pick(&lookups).to_owned();
        }
        let filter = parts.join(" and ");
        let mut page = Page::open(&lookups::service, &vcf, &json!({"filter": filter})).unwrap();
        let progress = page.progress();
        for (place, condition) in progress["conditions"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(condition["text"], parts[place], "{filter}");
            let so_far = parts[..=place].join(" and ");
            let (count, truth) = (number(&condition["variants"]), matches(&vcf, &so_far));
            let is_limit = condition["atMost"] == true;
            limits += usize::from(is_limit && count > truth);
            exact += usize::from(!is_limit);
            assert!(
                count == truth || (is_limit && count > truth),
                "{so_far} in {progress}"
            );
        }
    }
    assert!(limits > 0 && exact > 20, "{limits} limits, {exact} exact");
}

#[test]
fn each_choice_says_how_many_variants_choosing_it_would_leave() {
    let mut dice = Dice(0x9e6c_63d0_876a_46ad);
    let vcf = made_up_file(&mut dice);
    let others = ["", "pass", "depth >= 19", "gene = TP53 and gq > 0"];
    let mut counted = 0;
    for field in [
        "clinvar",
        "gene",
        "consequence",
        "genotype",
        "alt",
        "filter",
        "pass",
        "transcript",
    ] {
        for other in others.into_iter().filter(|other| !other.contains(field)) {
            // The condition on the field itself doesn't narrow its own choices.
            let own = if field == "pass" {
                "pass".to_owned()
            } else {
                format!("{field} = missing")
            };
            let filter = if other.is_empty() {
                own
            } else {
                format!("{other} and {own}")
            };
            let ask = json!({"filter": filter, "keepUnknown": false});
            let mut page = Page::open(&lookups::service, &vcf, &ask).unwrap();
            let choices = page
                .wait(&json!({"do": "choices", "field": field}))
                .unwrap();
            // Without the condition on the field, more alleles can be waiting for a lookup.
            let choices = if choices["missing"].is_null() {
                let all = if other.is_empty() {
                    json!({"sort": "gene"})
                } else {
                    json!({"filter": other, "sort": "gene"})
                };
                let mut page = Page::open(&lookups::service, &vcf, &all).unwrap();
                page.wait(&json!({"do": "choices", "field": field}))
                    .unwrap()
            } else {
                choices
            };
            let what = format!("{field} beside '{other}': {choices}");
            assert_eq!(
                choices["scope"],
                if other.is_empty() { "file" } else { "filter" },
                "{what}"
            );
            let picks = |value: &str| match (field, value) {
                ("pass", "yes") => "pass".to_owned(),
                ("pass", _) => "not pass".to_owned(),
                _ => format!("{field} = \"{value}\""),
            };
            let with = |own: &str| {
                if other.is_empty() {
                    own.to_owned()
                } else {
                    format!("{other} and {own}")
                }
            };
            let values = choices["values"].as_array().unwrap();
            // Nobody looks up the alleles that the sample doesn't carry only to count them.
            let is_narrow = field == "genotype" && other.contains("gene");
            for choice in values {
                if is_narrow && choice["value"] == "ref" {
                    assert_eq!(choice["count"], Value::Null, "{what}");
                    continue;
                }
                counted += 1;
                let filter = with(&picks(text(&choice["value"])));
                assert_eq!(
                    number(&choice["count"]),
                    matches(&vcf, &filter),
                    "{filter}: {what}"
                );
            }
            if is_narrow {
                assert_eq!(choices["missing"], Value::Null, "{what}");
            } else if field != "pass" {
                let filter = with(&format!("{field} = missing"));
                assert_eq!(
                    number(&choices["missing"]),
                    matches(&vcf, &filter),
                    "{filter}: {what}"
                );
            }
        }
    }
    assert!(counted > 50, "only {counted} choices");
}

#[test]
fn each_choice_of_a_classification_has_its_terms() {
    let texts = lookups::kinds();
    let (vcf, service) = (lookups::one_row_each(&texts), lookups::classified(&texts));
    let held = |field: &str, value: &Value| {
        let mut table = classifications();
        let row = table.find(|(of, known, _)| *of == field && value == known);
        row.unwrap_or_else(|| panic!("{field} {value}")).2
    };
    // Before anything is looked up the choices are the terms themselves, and then all texts. After
    // them come the words for a cell without one: those that this service can give, and then the one
    // for the rows of the other kind.
    for (is_counted, sizes, words) in [(false, [25, 10], 10), (true, [106, 10], 1)] {
        let mut page = Page::start(&service, &vcf, &json!({"sort": "gene"}), None).unwrap();
        page.read().unwrap();
        if is_counted {
            page.work().unwrap();
        }
        for (field, size) in ["clinvar", "clinvar_tumor"].into_iter().zip(sizes) {
            let choices = page
                .wait(&json!({"do": "choices", "field": field}))
                .unwrap();
            let values = choices["values"].as_array().unwrap();
            assert_eq!(values.len(), size + words, "{field}: {choices}");
            assert_eq!(values.last().unwrap()["value"], "No classification");
            for choice in &values[size..] {
                assert_eq!(choice["terms"], json!([choice["value"]]));
            }
            for choice in &values[..size] {
                assert_eq!(choice["count"].is_null(), !is_counted, "{choice}");
                assert_eq!(choice["terms"], json!(held(field, &choice["value"])));
            }
        }
        let choices = page
            .wait(&json!({"do": "choices", "field": "chromosome"}))
            .unwrap();
        assert_eq!(choices["values"][0]["terms"], Value::Null);
    }
}

#[test]
fn a_related_classification_names_the_term_that_takes_it_in() {
    let texts = [
        "Pathogenic/Likely pathogenic",
        "Likely pathogenic; drug response",
        "Likely pathogenic, low penetrance",
        "Pathogenic; drug response",
        "Conflicting classifications of pathogenicity; risk factor",
    ]
    .map(|text| ("germline", text));
    let (vcf, service) = (lookups::one_row_each(&texts), lookups::classified(&texts));
    for (filter, wanted) in [
        (
            "clinvar = pathogenic",
            [
                Some("Pathogenic"),
                Some("Likely pathogenic"),
                Some("Likely pathogenic"),
                Some("Pathogenic"),
                Some("Conflicting classifications of pathogenicity"),
            ],
        ),
        (
            "clinvar has Pathogenic",
            [
                None,
                Some("Likely pathogenic"),
                Some("Likely pathogenic"),
                None,
                Some("Conflicting classifications of pathogenicity"),
            ],
        ),
        (
            "clinvar = \"Likely pathogenic\"",
            [
                Some("Likely pathogenic"),
                Some("Likely pathogenic"),
                Some("Likely pathogenic"),
                Some("Pathogenic"),
                Some("Conflicting classifications of pathogenicity"),
            ],
        ),
    ] {
        let mut page = Page::open(&service, &vcf, &json!({"filter": filter})).unwrap();
        let related = page.progress()["related"].clone();
        let term = |text: &str| {
            let mut related = related.as_array().unwrap().iter();
            related
                .find(|near| near["value"] == text)
                .map(|near| near["term"].clone())
        };
        let terms = texts.map(|(_, text)| term(text));
        let wanted = wanted.map(|term| term.map(|term| json!(term)));
        assert_eq!(terms, wanted, "{filter}");
        // With `has` and the term, the filter takes it in.
        for ((_, text), term) in texts.iter().zip(&wanted) {
            let Some(term) = term else { continue };
            let filter = format!("clinvar has {term}");
            let mut page = Page::open(&service, &vcf, &json!({"filter": filter})).unwrap();
            let progress = page.progress();
            let mut related = progress["related"].as_array().unwrap().iter();
            assert!(related.all(|near| near["value"] != *text), "{filter}");
        }
    }
}

#[test]
fn choices_have_no_counts_until_every_variant_is_looked_up() {
    let vcf = made_up_file(&mut Dice(0x1234_5678_9abc_def1));
    let mut page = Page::start(&lookups::service, &vcf, &json!({}), None).unwrap();
    page.read().unwrap();
    let clinvar = page
        .wait(&json!({"do": "choices", "field": "clinvar", "search": "BENIGN", "most": 1}))
        .unwrap();
    assert_eq!(
        clinvar,
        json!({"scope": "file", "values": [{"value": "Likely benign", "terms": ["Likely benign"]}], "more": 1})
    );
    let depth = page
        .wait(&json!({"do": "choices", "field": "depth"}))
        .unwrap();
    assert_eq!(depth["range"], json!({"from": -1.0, "to": 1e20}));
    assert_eq!(depth["values"], json!([]));
    let fault = page
        .wait(&json!({"do": "choices", "field": "dept"}))
        .unwrap_err();
    assert_eq!(fault["message"], "A filter has no field 'dept'.");
}

#[test]
fn a_filter_reads_as_its_conditions_and_each_can_be_written_back() {
    let mut page = Page::start(&lookups::service, "", &json!({}), None).unwrap();
    let mut read = |line: &str| page.ask(&json!({"do": "read_filter", "text": line}));
    let simple = |field: &str, not: bool, test: &str, values: &[&str]| json!({"field": field, "not": not, "test": test, "values": values});
    for (line, wanted) in [
        ("pass", simple("pass", false, "is", &[])),
        ("not Pass", simple("pass", true, "is", &[])),
        ("depth>=20", simple("depth", false, ">=", &["20"])),
        (
            "depth in 10..2e1",
            simple("depth", false, "range", &["10", "2e1"]),
        ),
        ("gene != 'tp53'", simple("gene", false, "!=", &["tp53"])),
        (
            "not gene = \"O'Neill \\\"x\\\"\"",
            simple("gene", true, "=", &["O'Neill \"x\""]),
        ),
        ("gene = missing", simple("gene", false, "missing", &[])),
        ("gene != missing", simple("gene", true, "missing", &[])),
        (
            "new_in_child = missing",
            simple("new_in_child", false, "missing", &[]),
        ),
        ("pass != missing", simple("pass", true, "missing", &[])),
        (
            "gene = \"missing\"",
            simple("gene", false, "=", &["missing"]),
        ),
        (
            "consequence = SO:0001583",
            simple("consequence", false, "=", &["missense"]),
        ),
        (
            "clinvar = \"likely_pathogenic/PATHOGENIC\"",
            simple("clinvar", false, "=", &["Likely pathogenic/Pathogenic"]),
        ),
        (
            "not clinvar HAS likely_pathogenic",
            simple("clinvar", true, "has", &["Likely pathogenic"]),
        ),
        (
            "clinvar has (benign, 'likely benign')",
            simple("clinvar", false, "has", &["Benign", "Likely benign"]),
        ),
        (
            "chromosome in (chr17, X)",
            simple("chromosome", false, "in", &["17", "X"]),
        ),
    ] {
        let conditions = read(line).unwrap();
        assert_eq!(
            conditions,
            json!([{"text": line, "position": 1, "simple": wanted}])
        );
    }
    let listed = read("clinvar in (benign, missing, \"Benign;other\")").unwrap();
    assert_eq!(
        listed[0]["simple"],
        json!({"field": "clinvar", "not": false, "test": "in", "values": ["Benign", "Benign; other"], "orMissing": true})
    );
    let listed = read("clinvar has (benign, missing)").unwrap();
    assert_eq!(
        listed[0]["simple"],
        json!({"field": "clinvar", "not": false, "test": "has", "values": ["Benign"], "orMissing": true})
    );
    // A header can't show these.
    for line in [
        "(pass)",
        "not (pass)",
        "not not pass",
        "depth in (1, 3..4)",
        "pass or depth > 3",
        "not gene != missing",
    ] {
        assert_eq!(read(line).unwrap(), json!([{"text": line, "position": 1}]));
    }
    assert_eq!(
        read("  pass  and (depth > 3 or gq > 4) and not alt = A ").unwrap(),
        json!([
            {"text": "pass", "position": 3, "simple": simple("pass", false, "is", &[])},
            {"text": "(depth > 3 or gq > 4)", "position": 13},
            {"text": "not alt = A", "position": 39, "simple": simple("alt", true, "=", &["A"])}
        ])
    );
    assert_eq!(read(" ").unwrap(), json!([]));
    let fault = read("pass and dept > 3").unwrap_err();
    assert_eq!(fault["code"], "invalid_filter");
    assert_eq!(
        (number(&fault["position"]), text(&fault["suggestion"])),
        (10, "depth")
    );
}

#[test]
fn a_condition_that_is_written_reads_as_the_same() {
    let mut page = Page::start(&lookups::service, "", &json!({}), None).unwrap();
    let values = [
        "TP53", "and", "missing", "a b", "\"", "\\", "it's", "1..2", "NM_1.2", "", "é", "x,y", "(",
        "not",
    ];
    for value in values {
        for test in ["=", "!=", "in"] {
            for or_missing in [false, true] {
                let mut condition =
                    json!({"field": "gene", "not": or_missing, "test": test, "values": [value]});
                if test == "in" && or_missing {
                    condition["orMissing"] = json!(true);
                    condition["values"] = json!([value, "BRAF"]);
                }
                let line = page
                    .ask(&json!({"do": "write_condition", "condition": condition}))
                    .unwrap();
                let read = page
                    .ask(&json!({"do": "read_filter", "text": line}))
                    .unwrap();
                assert_eq!(read[0]["simple"], condition, "{line}");
                assert_eq!(read.as_array().unwrap().len(), 1, "{line}");
            }
        }
    }
    for (values, or_missing, line) in [
        (&["Pathogenic"][..], false, "clinvar has Pathogenic"),
        (
            &["Pathogenic", "Likely pathogenic"],
            false,
            "clinvar has (Pathogenic, \"Likely pathogenic\")",
        ),
        (
            &["Benign", "Pathogenic, low penetrance"],
            true,
            "clinvar has (Benign, \"Pathogenic, low penetrance\", missing)",
        ),
    ] {
        let mut condition =
            json!({"field": "clinvar", "not": false, "test": "has", "values": values});
        if or_missing {
            condition["orMissing"] = json!(true);
        }
        let written = page.ask(&json!({"do": "write_condition", "condition": condition}));
        assert_eq!(written.unwrap(), line);
        let read = page.ask(&json!({"do": "read_filter", "text": line}));
        assert_eq!(read.unwrap()[0]["simple"], condition, "{line}");
    }
    let mut refused = |condition: Value| {
        let fault = page.ask(&json!({"do": "write_condition", "condition": condition}));
        text(&fault.unwrap_err()["message"]).to_owned()
    };
    let wrong = |field: &str, test: &str, values: &[&str]| json!({"field": field, "not": false, "test": test, "values": values});
    assert!(refused(wrong("dept", "=", &["1"])).contains("Did you mean 'depth'?"));
    assert!(refused(wrong("pass or depth > 1", "is", &[])).starts_with("Expected a field"));
    assert!(refused(wrong("depth", "=", &["1 or pass"])).starts_with("Expected a number"));
    assert!(refused(wrong("depth", ">", &["1", "2"])).starts_with("Expected and, or or the end"));
    assert!(refused(wrong("gene", "in", &[])).starts_with("Expected a value"));
    assert!(refused(wrong("clinvar", "has", &[])).starts_with("Expected a value"));
    assert!(refused(wrong("gene", "has", &["TP53"])).starts_with("'gene' holds one value"));
}

#[test]
fn only_the_shown_page_is_looked_up_without_a_filter() {
    let rows: String = (1..=100)
        .map(|n| format!("chr3\t{n}\t.\tG\tT\t50\tPASS\t.\tDP\t{n}\t0\n"))
        .collect();
    let vcf = format!("{HEADER}{COLUMNS}{rows}");
    let mut page = Page::start(&lookups::service, &vcf, &json!({}), None).unwrap();
    page.read().unwrap();
    let batch = page.ask(&json!({"do": "next_lookup"})).unwrap();
    assert_eq!(batch, Value::Null, "nothing is shown yet");
    let asked = |page: &mut Page<'_>| -> Vec<u64> {
        let batch = page.ask(&json!({"do": "next_lookup", "most": 10})).unwrap();
        let body: Value = serde_json::from_str(batch["body"].as_str().unwrap_or("{}")).unwrap();
        let alleles = body["variants"].as_array().into_iter().flatten();
        alleles
            .map(|allele| text(allele).split('|').nth(1).unwrap().parse().unwrap())
            .collect()
    };
    page.wait(&json!({"do": "page", "from": 0, "count": 25}))
        .unwrap();
    assert_eq!(asked(&mut page), (1..=10).collect::<Vec<_>>());
    // The person turns the page twice before the rest is sent.
    page.wait(&json!({"do": "page", "from": 25, "count": 25}))
        .unwrap();
    page.wait(&json!({"do": "page", "from": 50, "count": 25}))
        .unwrap();
    assert_eq!(asked(&mut page), (51..=60).collect::<Vec<_>>());
    assert_eq!(asked(&mut page), (61..=70).collect::<Vec<_>>());
    assert_eq!(asked(&mut page), (71..=75).collect::<Vec<_>>());
    assert!(asked(&mut page).is_empty(), "the rest isn't on the screen");
    page.wait(&json!({"do": "page", "from": 0, "count": 25}))
        .unwrap();
    assert_eq!(
        asked(&mut page),
        (11..=20).collect::<Vec<_>>(),
        "nothing is asked twice"
    );
    // A filter's rows come after those on the screen.
    page.ask(&json!({"do": "ask", "ask": {"filter": "depth > 90 and clinvar = missing", "sample": "ANNA"}}))
        .unwrap();
    page.read().unwrap();
    assert_eq!(asked(&mut page), (91..=100).collect::<Vec<_>>());
}

#[test]
fn rows_are_there_while_only_the_order_waits_for_lookups() {
    let vcf = made_up_file(&mut Dice(0x0bad_cafe_1234_5678));
    let ask =
        json!({"filter": "pass", "sort": "gene", "columns": ["position", "gene"], "sample": "S"});
    let mut page = Page::start(&lookups::service, &vcf, &ask, None).unwrap();
    page.read().unwrap();
    let progress = page.progress();
    assert_eq!(progress["done"], false);
    let rows = |page: &mut Page<'_>| -> Vec<u64> {
        let shown = page
            .wait(&json!({"do": "page", "from": 0, "count": 500}))
            .unwrap();
        let entries = shown["entries"].as_array().unwrap();
        entries
            .iter()
            .map(|entry| entry["row"].as_u64().unwrap())
            .collect()
    };
    let first = rows(&mut page);
    assert!(first.len() > 20 && first.is_sorted(), "{first:?}");
    page.work().unwrap();
    let sorted = rows(&mut page);
    assert_eq!(page.progress()["done"], true);
    assert_eq!(page.progress()["results"], progress["results"]);
    assert_eq!(sorted.len(), first.len());
    assert!(!sorted.is_sorted());
}

#[test]
fn each_line_of_a_result_says_whether_it_matches() {
    let vcf = made_up_file(&mut Dice(0x0dd5_ea51_de5e_ed00));
    let mut seen = BTreeMap::new();
    for transcripts in ["canonical", "all"] {
        for filter in [
            "gene = TP53",
            "consequence = missense and pass",
            "clinvar = missing",
        ] {
            let ask = json!({"filter": filter, "transcripts": transcripts, "keepUnknown": true, "columns": ["transcript", "matched"]});
            let mut page = Page::open(&lookups::service, &vcf, &ask).unwrap();
            let shown = page
                .wait(&json!({"do": "page", "from": 0, "count": 500}))
                .unwrap();
            let table = page.save("tsv").unwrap();
            let mut lines = table
                .lines()
                .skip(1)
                .map(|line| line.split('\t').nth(1).unwrap());
            for entry in shown["entries"].as_array().unwrap() {
                let count = entry["lines"].as_array().unwrap().len();
                let marks: Vec<_> = lines.by_ref().take(count).collect();
                match entry["answers"].as_array() {
                    Some(answers) => assert_eq!(json!(marks), json!(answers), "{filter}: {entry}"),
                    // All its lines have the variant's own answer.
                    None => assert!(marks.windows(2).all(|two| two[0] == two[1]), "{entry}"),
                }
                let is_match =
                    marks.iter().any(|mark| *mark != "no") || entry["matchedElsewhere"].is_array();
                assert!(is_match || !marks.contains(&"no"), "{filter}: {entry}");
                for mark in marks {
                    *seen
                        .entry((mark.to_owned(), entry["answers"].is_array()))
                        .or_insert(0) += 1;
                }
            }
            assert_eq!(lines.next(), None);
        }
    }
    assert!(seen.contains_key(&("no".to_owned(), true)), "{seen:?}");
    assert!(seen.contains_key(&("yes".to_owned(), true)), "{seen:?}");
    assert!(!seen.contains_key(&("no".to_owned(), false)), "{seen:?}");
}

#[test]
fn a_match_without_a_line_is_named() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\
        chr7\t140753336\t.\tA\tT\t50\tPASS\t.\tDP\t1\t0\n\
        chr2\t3\t.\tG\tT\t50\tPASS\t.\tDP\t1\t0\n"
    );
    let shown = |ask: Value| {
        let mut page = Page::open(&lookups::service, &vcf, &ask).unwrap();
        let show = json!({"do": "page", "from": 0, "count": 5});
        page.wait(&show).unwrap();
        page.work().unwrap();
        let mut shown = page.wait(&show).unwrap();
        assert_eq!(shown["entries"].as_array().unwrap().len(), 1, "{shown}");
        let entry = shown["entries"][0].take();
        (entry["answers"].clone(), entry["matchedElsewhere"].clone())
    };
    let other = "transcript = NM_001374258.1";
    assert_eq!(
        shown(json!({"filter": other})),
        (
            json!(["no"]),
            json!([{"gene": "BRAF", "transcript": "NM_001374258.1"}])
        )
    );
    assert_eq!(
        shown(json!({"filter": other, "transcripts": "all"})),
        (json!(["no", "yes"]), Value::Null)
    );
    // Only the canonical one was asked for, so nobody knows of the other.
    assert_eq!(
        shown(json!({"filter": "gene = BRAF"})),
        (json!(["yes"]), Value::Null)
    );
    let list = json!({"filter": "transcript = NM_8.1", "transcripts": ["NM_000546.6"]});
    assert_eq!(
        shown(list),
        (
            json!(["no"]),
            json!([{"gene": "NODEFAULT", "transcript": "NM_8.1"}])
        )
    );
}

#[test]
fn a_cell_says_why_it_is_empty() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\
        chr3\t1\tnorecord\tG\tT\t50\tPASS\t.\tDP\t1\t0\n\
        chr3\t2\trefused\tG\tN\t50\tPASS\t.\tDP\t1\t0\n\
        chr9\t3\tfailed\tG\tT\t50\tPASS\t.\tDP\t.\t0\n\
        chr3\t4\tdeletion\tG\t<DEL>,A\t50\tPASS\t.\tDP\t1\t0\n"
    );
    let ask = json!({"columns": ["id", "clinvar", "depth"], "sample": "ANNA"});
    let mut page = Page::start(&lookups::service, &vcf, &ask, None).unwrap();
    let show = json!({"do": "page", "from": 0, "count": 25});
    let cells = |page: &Value| -> Vec<Value> {
        let entries = page["entries"].as_array().unwrap();
        entries
            .iter()
            .map(|entry| entry["lines"][0][1].clone())
            .collect()
    };
    let first = page.wait(&show).unwrap();
    assert_eq!(first["header"], json!(["id", "clinvar", "depth"]));
    assert_eq!(
        cells(&first)[..3],
        [
            json!({"state": "waiting"}),
            json!({"state": "waiting"}),
            json!({"state": "waiting"})
        ]
    );
    page.work().unwrap();
    let shown = page.wait(&show).unwrap();
    let found = cells(&shown);
    assert_eq!(found[0], json!({"state": "none"}));
    assert_eq!(found[1], json!({"state": "refused", "reason": "Mismatch"}));
    assert_eq!(found[2], json!({"state": "failed", "reason": "Try again"}));
    assert_eq!(found[3]["state"], "skipped");
    assert!(!text(&found[3]["reason"]).is_empty());
    let named: Vec<_> = shown["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (&entry["row"], &entry["alt"], &entry["name"]))
        .collect();
    assert_eq!(named[3], (&json!(4), &json!("<DEL>"), &Value::Null));
    assert_eq!(named[4], (&json!(4), &json!("A"), &json!("chr3|4|G|A")));
    assert_eq!(
        shown["entries"][2]["lines"][0][2], "",
        "the file has no depth there"
    );
    // Asking the same again puts back what failed, and nothing else.
    page.ask(&json!({"do": "ask", "ask": ask})).unwrap();
    page.read().unwrap();
    page.wait(&show).unwrap();
    let batch = page.ask(&json!({"do": "next_lookup", "most": 10})).unwrap();
    let body: Value = serde_json::from_str(text(&batch["body"])).unwrap();
    assert_eq!(body["variants"], json!(["chr9|3|G|T|GRCh38"]));
}

#[test]
fn nothing_but_the_question_is_in_a_batch() {
    let vcf = format!(
        "{HEADER}{COLUMNS}chr3\t1\tsecret-id\tG\tT\t50\tPASS\tSECRET=1\tGT:DP\t0/1:77\t0/0:5\n"
    );
    let mut page = Page::start(
        &lookups::service,
        &vcf,
        &json!({"filter": "gene = TP53", "sample": "ANNA"}),
        None,
    )
    .unwrap();
    page.read().unwrap();
    let batch = page.ask(&json!({"do": "next_lookup"})).unwrap();
    let body: Value = serde_json::from_str(text(&batch["body"])).unwrap();
    assert_eq!(
        body,
        json!({"variants": ["chr3|1|G|T|GRCh38"], "assembly": "GRCh38", "transcripts": "canonical", "fields": ASKED})
    );
}

#[test]
fn a_line_that_cannot_be_read_is_listed_and_the_rest_opens() {
    let good = |n: usize| format!("chr3\t{n}\tr{n}\tG\tT\t50\tPASS\t.\tDP\t{n}\t0\n");
    let vcf = format!(
        "{HEADER}{COLUMNS}{}chr3\tx\tbad\tG\tT\t50\tPASS\t.\n{}\n{}chr3\t9\n{}",
        good(1),
        good(2),
        good(3),
        good(4)
    );
    let mut page = Page::open(&lookups::service, &vcf, &json!({"columns": ["id"]})).unwrap();
    assert_eq!(page.save("tsv").unwrap(), "id\nr1\nr2\nr3\nr4\n");
    let unreadable = page.progress()["unreadable"].clone();
    assert_eq!(unreadable["count"], 3);
    let lines: Vec<_> = unreadable["first"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| number(&line["line"]))
        .collect();
    assert_eq!(lines, [5, 7, 9], "the header has three lines");
    for line in unreadable["first"].as_array().unwrap() {
        assert!(text(&line["reason"]).len() > 10, "{line}");
    }
    let shown = page
        .wait(&json!({"do": "page", "from": 3, "count": 1}))
        .unwrap();
    let row = &shown["entries"][0]["row"];
    assert_eq!(
        page.wait(&json!({"do": "line", "row": row})).unwrap(),
        good(4).trim_end()
    );
}

#[test]
fn a_file_without_a_build_is_refused_only_if_something_is_looked_up() {
    let rows = format!("{COLUMNS}chr3\t1\t.\tG\tT\t50\tPASS\t.\tDP\t1\t0\n");
    let none = format!("##fileformat=VCFv4.2\n{rows}");
    let code = |vcf: &str, ask: Value, build: Option<&str>| {
        let mut page = Page::start(&lookups::service, vcf, &ask, build).unwrap();
        page.work().map_or_else(
            |fault| text(&fault["code"]).to_owned(),
            |()| "opens".to_owned(),
        )
    };
    assert_eq!(code(&none, json!({}), None), "assembly_needed");
    assert_eq!(code(&none, json!({}), Some("GRCh37")), "opens");
    assert_eq!(code(&none, json!({"columns": ["position"]}), None), "opens");
    let both = format!(
        "##fileformat=VCFv4.2\n##reference=GRCh37\n##contig=<ID=chr1,length=248956422>\n{rows}"
    );
    assert_eq!(code(&both, json!({}), None), "assembly_conflict");
    let mouse = format!("##fileformat=VCFv4.2\n##reference=GRCm39\n{rows}");
    assert_eq!(code(&mouse, json!({}), Some("GRCh38")), "assembly_conflict");
}

#[test]
fn a_file_made_for_another_genome_is_refused_in_a_page_too() {
    for (header, name) in OTHER_GENOMES {
        let row = "chr3\t1\t.\tG\tT\t50\tPASS\t.\tDP\t1\t0\n";
        let vcf = format!("##fileformat=VCFv4.2\n{header}\n{COLUMNS}{row}");
        for said in [None, Some("GRCh38"), Some("GRCh37")] {
            let mut page = Page::start(&lookups::service, &vcf, &json!({}), said).unwrap();
            let fault = page.work().unwrap_err();
            assert_eq!(fault["code"], "assembly_conflict", "{header} {said:?}");
            assert!(text(&fault["message"]).contains(name), "{fault}");
        }
    }
}

#[test]
fn a_file_with_several_samples_names_them_when_one_is_read() {
    let vcf = format!("{HEADER}{COLUMNS}chr3\t1\t.\tG\tT\t50\tPASS\t.\tDP\t7\t9\n");
    let open = |ask: Value| {
        Page::open(&lookups::service, &vcf, &ask).map(|mut page| page.save("tsv").unwrap())
    };
    for (reader, ask) in [
        ("table", json!({"columns": ["depth"]})),
        ("filter", json!({"filter": "depth > 1"})),
        ("sort", json!({"sort": "depth"})),
    ] {
        let fault = open(ask).unwrap_err();
        let samples = json!(["ANNA", "BERT"]);
        let why = json!({"code": "several_samples", "reader": reader, "samples": samples});
        assert_eq!(fault["why"], why);
        assert_eq!(
            (&fault["code"], &fault["samples"]),
            (&json!("sample_needed"), &json!(["ANNA", "BERT"]))
        );
    }
    assert_eq!(
        open(json!({"columns": ["position"]})).unwrap(),
        "position\n1\n"
    );
    assert_eq!(
        open(json!({"columns": ["depth"], "sample": "BERT"})).unwrap(),
        "depth\n9\n"
    );
    let fault = open(json!({"columns": ["depth"], "sample": "CARL"})).unwrap_err();
    assert_eq!(
        (&fault["code"], &fault["samples"]),
        (&json!("usage"), &Value::Null)
    );
}

/// The position picks the classification: an inherited one on chr3, one of a tumor elsewhere.
fn classified(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let result = |input: &Value| {
        let mut parts = text(input).split('|');
        let kind = if parts.next() == Some("chr3") {
            "germline"
        } else {
            "oncogenicity"
        };
        let place: usize = parts.next().unwrap().parse().unwrap();
        let texts = if kind == "germline" { INHERITED } else { TUMOR };
        let found = texts[(place - 1) % texts.len()];
        json!({"status": "ok", "input": input, "hgvs_g": "NC_000003.12:g.1G>T", "names": [], "names_available": 0,
            "clinvar": {"records": [{"variant_id": 1, "classifications": [{"kind": kind, "text": found, "review_status": GERMLINE}]}]}})
    };
    let results: Vec<_> = body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(result)
        .collect();
    let reply = json!({"assembly": "GRCh38", "releases": {"names": "1", "clinvar": "1"}, "results": results});
    (200, reply.to_string(), Vec::new())
}

/// Not in their order, and the last ones are the least frequent.
const INHERITED: &[&str] = &[
    "Benign",
    "risk factor",
    "Uncertain significance",
    "Benign/Likely benign",
    "Affects",
    "Pathogenic/Likely pathogenic",
    "association",
    "Likely benign",
    "Conflicting classifications of pathogenicity",
    "Likely pathogenic",
    "Pathogenic",
];
const TUMOR: &[&str] = &[
    "Benign",
    "Tier IV - Benign/Likely benign",
    "Conflicting classifications of oncogenicity",
    "Tier II - Potential",
    "Uncertain significance",
    "Likely oncogenic",
    "Tier I - Strong",
    "Likely benign",
    "Oncogenic",
    "Tier III - Unknown",
];

#[test]
fn classifications_run_from_the_most_serious_to_benign_whatever_their_counts() {
    let rows = |chrom: &str, count: usize| -> String {
        (1..=count)
            .map(|n| format!("{chrom}\t{n}\t.\tG\tT\t50\tPASS\t.\n"))
            .collect()
    };
    let columns = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
    let vcf = format!("{HEADER}{columns}{}{}", rows("chr3", 18), rows("chr9", 17));
    let mut page = Page::open(&classified, &vcf, &json!({"sort": "gene"})).unwrap();
    let mut values = |field: &str| -> Vec<String> {
        let choices = page
            .wait(&json!({"do": "choices", "field": field}))
            .unwrap();
        let values = choices["values"].as_array().unwrap().iter();
        values
            .map(|choice| format!("{} {}", choice["count"], text(&choice["value"])))
            .collect()
    };
    assert_eq!(
        values("clinvar"),
        [
            "1 Pathogenic",
            "2 Pathogenic/Likely pathogenic",
            "1 Likely pathogenic",
            "1 Conflicting classifications of pathogenicity",
            "2 Uncertain significance",
            "1 Likely benign",
            "2 Benign/Likely benign",
            "2 Benign",
            "2 Affects",
            "2 association",
            "2 risk factor",
            // The rows of the other kind, on chromosome 9 here and on 3 below.
            "17 No classification",
        ]
    );
    assert_eq!(
        values("clinvar_tumor"),
        [
            "1 Oncogenic",
            "2 Likely oncogenic",
            "2 Tier I - Strong",
            "2 Tier II - Potential",
            "1 Tier III - Unknown",
            "2 Tier IV - Benign/Likely benign",
            "2 Uncertain significance",
            "1 Likely benign",
            "2 Benign",
            "2 Conflicting classifications of oncogenicity",
            "18 No classification",
        ]
    );
    // Before anything is looked up, the words of the filter come in the same order.
    let mut page = Page::start(&classified, &vcf, &json!({}), None).unwrap();
    page.read().unwrap();
    let words = page
        .wait(&json!({"do": "choices", "field": "clinvar", "most": 7}))
        .unwrap();
    let words: Vec<_> = words["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| text(&choice["value"]))
        .collect();
    assert_eq!(
        words,
        [
            "Pathogenic",
            "Likely pathogenic",
            "Conflicting classifications of pathogenicity",
            "Uncertain significance",
            "Likely benign",
            "Benign",
            "Affects",
        ]
    );
    // The classifications close to one that is asked for come in it too.
    let mut page = Page::open(
        &classified,
        &vcf,
        &json!({"filter": "clinvar = \"Likely pathogenic\""}),
    )
    .unwrap();
    let related = page.progress()["related"].clone();
    let related: Vec<_> = related
        .as_array()
        .unwrap()
        .iter()
        .map(|near| format!("{} {}", near["variants"], text(&near["value"])))
        .collect();
    assert_eq!(
        related,
        [
            "1 Pathogenic",
            "2 Pathogenic/Likely pathogenic",
            "1 Conflicting classifications of pathogenicity"
        ]
    );
}

/// Every allele has the classification that `release` names.
fn of_release(
    call: &Call,
    release: &str,
    classification: &str,
) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    // Whoever asks for a transcript by its name hears about it, also when it isn't there.
    let asked = body["transcripts"].as_array().into_iter().flatten();
    let names: Vec<_> = asked
        .map(|name| json!({"transcript": name, "gene": "ELSEWHERE", "canonical": false, "catalog": "refseq", "strand": "+",
            "error": {"code": "no_overlap", "message": "Not here."}}))
        .collect();
    let result = |input: &Value| {
        json!({"status": "ok", "input": input, "hgvs_g": "NC_000003.12:g.1G>T", "names": names, "names_available": names.len(),
            "clinvar": {"records": [{"variant_id": 1, "classifications": [{"kind": "germline", "text": classification, "review_status": GERMLINE}]}]}})
    };
    let results: Vec<_> = body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(result)
        .collect();
    let reply = json!({"assembly": "GRCh38", "releases": {"names": "1", "clinvar": release}, "results": results});
    (200, reply.to_string(), Vec::new())
}

fn before(call: &Call) -> (u16, String, Vec<(String, String)>) {
    of_release(call, "2026-01", "Benign")
}

fn after(call: &Call) -> (u16, String, Vec<(String, String)>) {
    of_release(call, "2026-02", "Pathogenic")
}

#[test]
fn no_result_mixes_two_releases_of_the_data() {
    let rows: String = (1..=50)
        .map(|n| format!("chr3\t{n}\t.\tG\tT\t50\tPASS\t.\tDP\t{n}\t0\n"))
        .collect();
    let vcf = format!("{HEADER}{COLUMNS}{rows}");
    let ask = json!({"filter": "clinvar in (\"Benign\", \"Pathogenic\")", "columns": ["position", "clinvar"]});
    let mut page = Page::start(&before, &vcf, &ask, None).unwrap();
    page.read().unwrap();
    assert!(page.look_up(10) && page.look_up(10));
    let late = page.ask(&json!({"do": "next_lookup", "most": 10})).unwrap();
    let late = page.answer(&late);
    assert_eq!(page.progress()["lookedUp"], 20);
    page.service = &after;
    assert!(page.look_up(5));
    page.read().unwrap();
    let progress = page.progress();
    assert_eq!(
        (
            &progress["lookedUp"],
            &progress["results"],
            &progress["variants"]
        ),
        (&json!(5), &json!(5), &json!(50))
    );
    // A reply from before is on its way. It isn't used, and it doesn't start all over again.
    page.ask(&late).unwrap();
    assert_eq!(page.progress()["lookedUp"], 5);
    page.work().unwrap();
    let progress = page.progress();
    assert_eq!(
        (&progress["done"], &progress["results"]),
        (&json!(true), &json!(50))
    );
    let notes: BTreeMap<_, _> = progress["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| (text(note), ()))
        .collect();
    assert!(
        notes
            .keys()
            .any(|note| note.starts_with("The data on the service changed")),
        "{notes:?}"
    );
    let table = page.save("tsv").unwrap();
    assert_eq!(table.matches("Pathogenic").count(), 50, "{table}");
    assert!(!table.contains("Benign"), "{table}");
}

#[test]
fn a_page_knows_how_many_lookups_a_saved_file_needs() {
    let mut rows = String::new();
    for n in 1..=60 {
        let passes = if n % 2 == 0 { "PASS" } else { "q10" };
        let alt = ["T", "<DEL>", "T,C"][n % 3];
        rows += &format!("chr4\t{n}\t.\tG\t{alt}\t50\t{passes}\t.\tDP\t{n}\t0\n");
    }
    let vcf = format!("{HEADER}{COLUMNS}{rows}");
    let ask = json!({"filter": "pass and not alt = C", "columns": ["position"]});
    let mut page = Page::start(&lookups::service, &vcf, &ask, None).unwrap();
    let to_save = |page: &mut Page<'_>, format: &str, columns: Value| {
        let call = json!({"do": "to_save", "format": format, "columns": columns});
        page.wait(&call).map(|found| number(&found["toLookUp"]))
    };
    assert_eq!(
        to_save(&mut page, "tsv", json!(["position", "matched"])),
        Ok(0)
    );
    // 30 rows pass, and a third of them have only an allele that can't be looked up.
    assert_eq!(to_save(&mut page, "tsv", Value::Null), Ok(20));
    // The filter rules the second allele of a row out, so a VCF doesn't look it up either.
    assert_eq!(to_save(&mut page, "vcf", Value::Null), Ok(20));
    page.ask(&json!({"do": "save", "format": "tsv"})).unwrap();
    assert_eq!(page.ask(&json!({"do": "next_saved"})).unwrap(), Value::Null);
    page.read().unwrap();
    let mut sent = 0;
    loop {
        let batch = page.ask(&json!({"do": "next_lookup", "most": 6})).unwrap();
        if batch.is_null() {
            break;
        }
        sent += number(&batch["alleles"]);
        // Nothing is written before every reply is there.
        assert_eq!(page.ask(&json!({"do": "next_saved"})).unwrap(), Value::Null);
        let reply = page.answer(&batch);
        page.ask(&reply).unwrap();
    }
    assert_eq!(sent, 20);
    let saved = page.ask(&json!({"do": "next_saved"})).unwrap();
    assert_eq!(
        (&saved["done"], text(&saved["text"]).lines().count()),
        (&json!(true), 31)
    );
    assert_eq!(to_save(&mut page, "tsv", Value::Null), Ok(0));
    assert_eq!(to_save(&mut page, "vcf", Value::Null), Ok(0));
    let fault = to_save(&mut page, "tsv", json!(["dept"])).unwrap_err();
    assert_eq!(fault["code"], "invalid_columns");
    let fault = page.save_as("vcf", &json!(["depth"])).unwrap_err();
    assert_eq!(fault["code"], "usage");
}

#[test]
fn a_file_being_saved_stops_when_the_data_changes() {
    let rows: String = (1..=50)
        .map(|n| format!("chr3\t{n}\t.\tG\tT\t50\tPASS\t.\tDP\t{n}\t0\n"))
        .collect();
    let vcf = format!("{HEADER}{COLUMNS}{rows}");
    let mut page = Page::start(&before, &vcf, &json!({}), None).unwrap();
    page.read().unwrap();
    page.ask(&json!({"do": "save", "format": "tsv"})).unwrap();
    assert_eq!(page.ask(&json!({"do": "next_saved"})).unwrap(), Value::Null);
    page.read().unwrap();
    assert!(page.look_up(30));
    page.service = &after;
    assert!(page.look_up(10));
    let fault = page.ask(&json!({"do": "next_saved"})).unwrap_err();
    assert_eq!(fault["code"], "data_changed");
    let table = page.save("tsv").unwrap();
    assert_eq!(table.matches("Pathogenic").count(), 50);
}

#[test]
fn variants_wait_while_the_service_keeps_switching() {
    let vcf = format!("{HEADER}{COLUMNS}chr3\t1\t.\tG\tT\t50\tPASS\t.\tDP\t1\t0\n");
    let mut page = Page::start(
        &before,
        &vcf,
        &json!({"filter": "clinvar = \"Benign\""}),
        None,
    )
    .unwrap();
    page.read().unwrap();
    assert!(page.look_up(1));
    // Another reader of the same file got the newer data first, and an old server answers this one.
    page.service = &after;
    page.ask(
        &json!({"do": "ask", "ask": {"filter": "clinvar = \"Pathogenic\"", "transcripts": "all"}}),
    )
    .unwrap();
    page.read().unwrap();
    assert!(page.look_up(1));
    page.service = &before;
    page.ask(&json!({"do": "ask", "ask": {"filter": "clinvar = \"Pathogenic\""}}))
        .unwrap();
    page.ask(&json!({"do": "ask", "ask": {"filter": "clinvar = \"Pathogenic\"", "transcripts": ["NM_1.1"]}})).unwrap();
    page.read().unwrap();
    let mut batches = 0;
    while page.look_up(1) {
        batches += 1;
        assert!(batches < 100, "it never ends");
    }
    let progress = page.progress();
    assert_eq!(
        progress["held"]["message"],
        "The service is changing its data."
    );
    assert_eq!(
        (&progress["decided"], &progress["toLookUp"]),
        (&json!(false), &json!(1))
    );
    page.service = &after;
    page.work().unwrap();
    let progress = page.progress();
    assert_eq!(
        (&progress["held"], &progress["done"]),
        (&Value::Null, &json!(true))
    );
}

/// What the service says instead of an answer.
type Trouble = (u16, &'static str, Option<u64>, &'static str);

const TROUBLES: [Trouble; 7] = [
    (
        429,
        r#"{"error":{"code":"rate_limited","message":"Slow down"}}"#,
        Some(7_000),
        "The service is busy.",
    ),
    (429, "busy", None, "The service is busy."),
    (
        503,
        "<h1>Unavailable</h1>",
        Some(90_000),
        "The service isn't working right now.",
    ),
    (504, "", None, "The service isn't working right now."),
    (
        500,
        r#"{"error":{"code":"internal_error","message":"Oops"}}"#,
        None,
        "The service isn't working right now.",
    ),
    (
        200,
        "<p>Sign in to this network</p>",
        None,
        "The service sent an answer that this page can't read.",
    ),
    (
        400,
        r#"{"error":{"code":"invalid_request","message":"Unknown field."}}"#,
        None,
        "Unknown field.",
    ),
];

/// Ask with the page's time, and hand over no answer.
fn fail(page: &mut Page<'_>, (status, body, wait, _): Trouble, now: u64) {
    let batch = page
        .ask(&json!({"do": "next_lookup", "most": 3, "now": now}))
        .unwrap();
    assert!(!batch.is_null(), "it is time to ask again");
    let reply = json!({"do": "reply", "id": batch["id"], "status": status, "body": body, "wait": wait, "now": now});
    page.ask(&reply).unwrap();
}

fn trouble_file() -> String {
    let mut rows = String::new();
    for n in 1..=9 {
        rows += &format!(
            "chr3\t{n}\t.\tG\t{}\t50\tPASS\t.\tDP\t{n}\t0\n",
            ["T", "N", "A"][n % 3]
        );
        rows += &format!("chr7\t140753336\t.\tA\tT\t{n}\tPASS\t.\tDP\t{n}\t0\n");
    }
    format!("{HEADER}{COLUMNS}{rows}")
}

#[test]
fn a_busy_service_changes_nothing_but_the_time() {
    let vcf = trouble_file();
    let ask = json!({"filter": "clinvar in (\"Pathogenic\", \"Likely pathogenic\", missing)", "keepUnknown": true});
    let mut calm = Page::open(&lookups::service, &vcf, &ask).unwrap();
    let show = json!({"do": "page", "from": 0, "count": 25});
    let wanted = (
        calm.progress(),
        calm.wait(&show).unwrap(),
        calm.save("tsv").unwrap(),
        calm.save("vcf").unwrap(),
    );
    assert!(number(&wanted.0["results"]) > 0);
    for trouble in TROUBLES {
        let (.., wait, message) = trouble;
        let mut page = Page::start(&lookups::service, &vcf, &ask, None).unwrap();
        page.read().unwrap();
        let (mut now, mut pauses) = (1_000_000, Vec::new());
        for _ in 0..9 {
            fail(&mut page, trouble, now);
            let progress = page.progress();
            let held = &progress["held"];
            assert_eq!(text(&held["message"]), message);
            assert_eq!(held["variants"], progress["toLookUp"], "{trouble:?}");
            assert_eq!(
                (&progress["decided"], &progress["done"]),
                (&json!(false), &json!(false))
            );
            for count in ["failed", "unknown", "lookedUp"] {
                assert_eq!(progress[count], 0, "{trouble:?}: {count}");
            }
            assert_eq!(progress["summary"]["alleles_refused"], 0);
            let again = held["again"].as_u64().unwrap();
            pauses.push(again - now);
            // Nothing is sent before that time, however often the page asks.
            let early = json!({"do": "next_lookup", "now": again - 1});
            assert_eq!(page.ask(&early).unwrap(), Value::Null);
            now = again;
        }
        assert!(
            pauses.iter().all(|pause| *pause >= wait.unwrap_or(500)),
            "{pauses:?}"
        );
        let last = wait.unwrap_or_default().max(60_000);
        assert!(pauses.iter().all(|pause| *pause <= last), "{pauses:?}");
        // Each wait is longer than the one before, until they are between half a minute and one.
        let longer = |two: &[u64]| two[0] <= two[1] || two[1] >= 30_000;
        assert!(pauses.windows(2).all(longer), "{pauses:?}");
        assert!(wait.is_some() || pauses[0] < 1_000, "{pauses:?}");
        // A file that is being saved waits too.
        page.ask(&json!({"do": "save", "format": "tsv"})).unwrap();
        page.read().unwrap();
        assert_eq!(page.ask(&json!({"do": "next_saved"})).unwrap(), Value::Null);
        page.ask(&json!({"do": "try_again"})).unwrap();
        assert_eq!(page.progress()["held"]["again"], Value::Null);
        page.work().unwrap();
        let got = (
            page.progress(),
            page.wait(&show).unwrap(),
            page.save("tsv").unwrap(),
            page.save("vcf").unwrap(),
        );
        assert_eq!(got, wanted, "{trouble:?}");
    }
}

#[test]
fn a_file_being_saved_waits_for_a_busy_service() {
    let vcf = trouble_file();
    let ask = json!({"filter": "depth >= 1", "sample": "ANNA"});
    let mut calm = Page::open(&lookups::service, &vcf, &ask).unwrap();
    for format in ["tsv", "vcf"] {
        let mut page = Page::start(&lookups::service, &vcf, &ask, None).unwrap();
        page.read().unwrap();
        // The file alone answers this filter, whatever the service does.
        assert_eq!(page.progress()["decided"], true);
        let to_save = json!({"do": "to_save", "format": format});
        let before = page.wait(&to_save).unwrap();
        assert!(number(&before["toLookUp"]) > 0 && before["refused"].is_null());
        page.ask(&json!({"do": "save", "format": format})).unwrap();
        let mut now = 5;
        for _ in 0..4 {
            fail(&mut page, TROUBLES[0], now);
            page.read().unwrap();
            assert_eq!(page.ask(&json!({"do": "next_saved"})).unwrap(), Value::Null);
            now = page.progress()["held"]["again"].as_u64().unwrap();
        }
        page.ask(&json!({"do": "try_again", "now": now})).unwrap();
        assert_eq!(page.save(format).unwrap(), calm.save(format).unwrap());
        assert_eq!(
            page.wait(&to_save).unwrap(),
            json!({"toLookUp": 0, "hiddenNotes": 0, "refused": 3, "failed": 0})
        );
    }
}

#[test]
fn batches_that_fail_together_are_one_try() {
    let vcf = trouble_file();
    let mut page = Page::start(
        &lookups::service,
        &vcf,
        &json!({"filter": "clinvar = missing"}),
        None,
    )
    .unwrap();
    page.read().unwrap();
    let next = json!({"do": "next_lookup", "most": 1, "now": 1_000});
    let batches: Vec<_> = (0..4).map(|_| page.ask(&next).unwrap()).collect();
    for batch in &batches[..3] {
        page.ask(&json!({"do": "lose", "id": batch["id"], "now": 1_000}))
            .unwrap();
    }
    let held = page.progress()["held"].clone();
    assert_eq!(held["message"], "The service can't be reached.");
    assert!(held["again"].as_u64().unwrap() < 2_000, "{held}");
    // One that was sent before the trouble may still get its answer. It doesn't end the wait.
    let late = page.answer(&batches[3]);
    page.ask(&late).unwrap();
    assert!(!page.progress()["held"]["again"].is_null());
    // The later of two waits counts.
    page.work().unwrap();
    let progress = page.progress();
    assert_eq!(
        (&progress["held"], &progress["decided"]),
        (&Value::Null, &json!(true))
    );
}

#[test]
fn one_variant_without_an_answer_does_not_stop_the_others() {
    let rows = "chr9\t3\t.\tG\tT\t50\tPASS\t.\tDP\t1\t0\n".to_owned()
        + &"chr3\t1\t.\tG\tT\t50\tPASS\t.\tDP\t1\t0\n".repeat(3)
        + "chr3\t2\t.\tG\tA\t50\tPASS\t.\tDP\t1\t0\n";
    let vcf = format!("{HEADER}{COLUMNS}{rows}");
    let mut page = Page::start(
        &lookups::service,
        &vcf,
        &json!({"filter": "clinvar = missing"}),
        None,
    )
    .unwrap();
    page.read().unwrap();
    assert!(page.look_up(2), "one of these gets no answer");
    let progress = page.progress();
    assert_eq!(
        (&progress["held"]["variants"], &progress["decided"]),
        (&json!(1), &json!(false))
    );
    let next = page.ask(&json!({"do": "next_lookup", "most": 2})).unwrap();
    assert_eq!(next["alleles"], 1, "the others go on");
    let reply = page.answer(&next);
    page.ask(&reply).unwrap();
    // After five tries it is a failure of that variant, and the rest of the file isn't held up.
    page.work().unwrap();
    let progress = page.progress();
    assert_eq!(
        (&progress["failed"], &progress["decided"], &progress["held"]),
        (&json!(1), &json!(true), &Value::Null)
    );
}

#[test]
fn a_page_has_its_own_words_where_the_commands_dont_fit() {
    let fault = |vcf: &str, ask: Value, build: Option<&str>| {
        let page = Page::start(&lookups::service, vcf, &ask, build);
        page.and_then(|mut page| page.work()).unwrap_err()
    };
    let new = fault("", json!({"filter": "clinvar = \"Brand new\""}), None);
    assert!(text(&new["message"]).ends_with(" or missing."), "{new}");
    for no_vcf in ["Dear Anna,\nhow are you?\n", "", "\u{0}\u{1}JFIF\n\n"] {
        let message = fault(no_vcf, json!({}), None)["message"].clone();
        assert!(
            text(&message).starts_with("This isn't a VCF. "),
            "{message}"
        );
    }
    let broken = fault("##fileformat=VCFv4.2\nchr1\t1\n", json!({}), None);
    assert!(
        text(&broken["message"]).starts_with("Expected VCF #CHROM header"),
        "{broken}"
    );
    for (header, name) in OTHER_GENOMES {
        let vcf = format!("##fileformat=VCFv4.2\n{header}\n{COLUMNS}");
        let message = fault(&vcf, json!({}), None)["message"].clone();
        assert!(
            text(&message).contains(name)
                && text(&message).starts_with("This file is on neither GRCh37 nor GRCh38. "),
            "{message}"
        );
    }
}

#[test]
fn another_sample_and_other_columns_answer_the_same_file() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\
        chr3\t1\t.\tG\tT\t50\tPASS\t.\tGT:DP\t0/1:9\t0/0:80\n\
        chr3\t2\t.\tG\tT\t50\tPASS\t.\tGT:DP\t0/1:70\t0/1:7\n"
    );
    let mut page = Page::open(
        &lookups::service,
        &vcf,
        &json!({"filter": "depth > 50", "sample": "ANNA", "columns": ["position"]}),
    )
    .unwrap();
    assert_eq!(page.save("tsv").unwrap(), "position\n2\n");
    page.ask(&json!({"do": "ask", "ask": {"filter": "depth > 50", "sample": "ANNA", "columns": ["depth", "matched"]}})).unwrap();
    assert_eq!(
        page.progress()["results"],
        1,
        "other columns need no new run"
    );
    assert_eq!(page.save("tsv").unwrap(), "depth\tmatched\n70\tyes\n");
    page.ask(&json!({"do": "ask", "ask": {"filter": "depth > 50", "sample": "BERT", "columns": ["position", "depth"]}})).unwrap();
    page.work().unwrap();
    assert_eq!(page.save("tsv").unwrap(), "position\tdepth\n1\t80\n");
    let fault = page
        .ask(&json!({"do": "ask", "ask": {"sample": "CARL"}}))
        .unwrap_err();
    assert_eq!(fault["code"], "usage");
    assert_eq!(
        page.progress()["results"],
        1,
        "a wrong question changes nothing"
    );
}

/// Every position has names and records of its own.
pub(super) fn varied(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let effects = ["missense", "nonsense", "synonymous"];
    let known = |variant: &str| {
        let n: usize = variant.split('|').nth(1).unwrap().parse().unwrap();
        let name = |k: usize| {
            let transcript = format!("NM_{:06}.1", n * 10 + k);
            json!({
                "transcript": transcript, "gene": format!("GENE{:03}", (n * 7919 + k * 31) % 211),
                "canonical": k == 0, "hgvs_c": format!("{transcript}:c.{n}G>T"),
                "consequence": effects[(n + k) % 3],
            })
        };
        let names: Vec<_> = (0..n / 3 % 3).map(name).collect();
        let said = [
            "Pathogenic",
            "Likely pathogenic",
            "Pathogenic; other",
            "Benign",
        ][n % 4];
        let review = [GERMLINE, "reviewed by expert panel"][n / 4 % 2];
        let record = json!({"variant_id": n, "classifications": [
            {"kind": "germline", "text": said, "review_status": review}]});
        let clinvar = if n.is_multiple_of(5) {
            json!({"status": "no_match"})
        } else {
            json!({"records": [record]})
        };
        json!({"names": names, "clinvar": clinvar})
    };
    lookups::reply_to(call, &known)
}

fn varied_file(rows: usize) -> String {
    let rows: String = (1..=rows)
        .map(|n| {
            // The service refuses the last one.
            let alt = ["T", "T,C", "A", "T,N"][if n.is_multiple_of(41) { 3 } else { n % 3 }];
            format!(
                "chr4\t{n}\t.\tG\t{alt}\t{}\tPASS\t.\tGT:DP\t0/1:{n}\n",
                n % 90
            )
        })
        .collect();
    let columns = COLUMNS.replace("\tBERT", "");
    format!("{HEADER}{columns}{rows}")
}

#[test]
fn a_reply_that_is_gone_changes_no_answer() {
    let vcf = varied_file(240);
    let asked = Mutex::new(BTreeMap::<String, usize>::new());
    let service = |call: &Call| {
        if let Ok(body) = serde_json::from_str::<Value>(&call.body) {
            // Only a page asks for whole parts of a reply.
            let whole = body["fields"] == json!(ASKED);
            for variant in body["variants"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|_| whole)
            {
                *asked
                    .lock()
                    .unwrap()
                    .entry(text(variant).to_owned())
                    .or_default() += 1;
            }
        }
        varied(call)
    };
    for args in [
        &["--sort", "gene"][..],
        &["--sort", "gene desc,position desc", "--transcripts", "all"],
        &[
            "--sort",
            "clinvar_stars desc,gene",
            "--columns",
            "position,alt",
        ],
        &[
            "--filter",
            "clinvar = \"Pathogenic\"",
            "--sort",
            "clinvar_id desc",
        ],
        &[
            "--filter",
            "consequence = missense and depth > 20",
            "--transcripts",
            "all",
        ],
        &["--filter", "consequence = nonsense"],
        &[
            "--filter",
            "not clinvar = \"Benign\"",
            "--keep-unknown",
            "--sort",
            "gene",
        ],
    ] {
        assert!(agrees(&service, &vcf, args), "{args:?}: not compared");
    }
    let most = asked.lock().unwrap().values().copied().max();
    assert!(most > Some(20), "no reply was gone: {most:?}");
}

#[test]
fn rows_and_choices_whose_replies_are_gone_wait_and_are_never_empty() {
    let vcf = varied_file(240);
    for ask in [
        json!({"filter": "consequence = missense"}),
        json!({"filter": "clinvar = \"Pathogenic\"", "sort": "gene", "transcripts": "all"}),
    ] {
        let [mut whole, mut brief] = [false, true].map(|forgets| {
            let mut page = Page::start(&varied, &vcf, &ask, None).unwrap();
            if forgets {
                page.forget_replies();
                let open = json!({"do": "open", "size": vcf.len(), "ask": ask});
                page.ask(&open).unwrap();
            }
            page.work().unwrap();
            page
        });
        let choices = json!({"do": "choices", "field": "gene", "most": 1000});
        let known = whole.wait(&choices).unwrap();
        let values: Vec<_> = known["values"].as_array().unwrap().iter().collect();
        assert!(
            values.iter().all(|value| value["count"].is_u64()),
            "{known}"
        );
        let some = brief.wait(&choices).unwrap();
        assert_eq!(
            (&some["missing"], &some["unavailable"]),
            (&Value::Null, &Value::Null)
        );
        for value in some["values"].as_array().unwrap() {
            assert_eq!(value.get("count"), None, "{some}");
            let known = |other: &&&Value| other["value"] == value["value"];
            assert!(values.iter().any(|other| known(&other)), "{value}");
        }
        let count = number(&whole.progress()["results"]);
        assert!(count > 40, "{ask}: {count}");
        let mut waited = 0;
        for from in (0..count).step_by(6) {
            let show = json!({"do": "page", "from": from, "count": 6});
            let shown = whole.wait(&show).unwrap();
            let before = brief.wait(&show).unwrap();
            for (entry, known) in entries(&before).zip(entries(&shown)) {
                // Either the row is as it should be, or everything that was looked up waits.
                let waits = entry.to_string().contains("\"waiting\"");
                waited += usize::from(waits);
                assert!(waits || entry == known, "{entry} and {known}");
                assert!(!waits || entry.get("answers").is_none(), "{entry}");
            }
            brief.work().unwrap();
            assert_eq!(brief.wait(&show).unwrap(), shown, "{ask}: from {from}");
        }
        assert!(waited > 20, "{ask}: only {waited} rows waited");
    }
}

fn entries(page: &Value) -> impl Iterator<Item = &Value> {
    page["entries"].as_array().unwrap().iter()
}

#[test]
fn a_service_that_fails_and_comes_back_leaves_the_commands_answers() {
    let vcf = varied_file(60);
    for args in [
        &["--filter", "clinvar = \"Pathogenic\"", "--sort", "gene"][..],
        &["--filter", "depth > 20"],
    ] {
        let (requests, tried) = (Mutex::new(0), Mutex::new(BTreeMap::<String, usize>::new()));
        let troubled = |call: &Call| {
            let mut requests = requests.lock().unwrap();
            *requests += 1;
            match *requests {
                1 => return (503, "down".to_owned(), Vec::new()),
                2 => return (429, "busy".to_owned(), Vec::new()),
                4 => return (200, "{\"results\": [".to_owned(), Vec::new()),
                _ => {}
            }
            let (status, body, headers) = varied(call);
            let mut reply: Value = serde_json::from_str(&body).unwrap();
            // The first time, some variants get no answer although the others do.
            for (place, row) in reply["results"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                let input = text(&row["input"]).to_owned();
                let mut tried = tried.lock().unwrap();
                let times = tried.entry(input.clone()).or_default();
                *times += 1;
                if place % 7 == 0 && *times == 1 {
                    let error = json!({"code": "internal_error", "message": "Try again."});
                    *row = json!({"status": "error", "input": input, "error": error});
                }
            }
            (status, reply.to_string(), headers)
        };
        let is_compared = agrees_after_trouble(&varied, &troubled, &vcf, args);
        assert!(is_compared, "{args:?}: not compared");
        assert!(tried.lock().unwrap().values().any(|times| *times > 1));
    }
}

/// Go on until the reader wants a part of the file, and don't give it.
fn lose(page: &mut Page<'_>) {
    loop {
        let step = page.ask(&json!({"do": "step"})).unwrap();
        assert_ne!(step, "idle", "it needs nothing from the file");
        if step != "busy" {
            break;
        }
    }
    let lose = json!({"do": "lose_file", "message": "Gone."});
    assert_eq!(page.ask(&lose).unwrap_err()["code"], "io_error");
}

#[test]
fn a_file_that_goes_away_ends_whatever_needs_it() {
    let mut rows = String::new();
    for n in 1..=900 {
        rows += &format!("chr4\t{n}\t.\tG\tT\t50\tPASS\t.\tDP\t{n}\t{}\n", n % 7);
    }
    let vcf = format!("{HEADER}{COLUMNS}{rows}");
    let ask = |sample: &str, filter: &str| json!({"filter": filter, "sample": sample, "columns": ["position", "depth"]});
    let all = ask("ANNA", "depth > 0");
    let mut page = Page::open(&lookups::service, &vcf, &all).unwrap();
    let is_gone = |page: &mut Page<'_>, call: &Value| {
        let fault = page.ask(call).unwrap_err();
        assert_eq!(
            (text(&fault["code"]), text(&fault["message"])),
            ("io_error", "Gone."),
            "{call}"
        );
    };
    // The text of the later rows is only in the file.
    let show = json!({"do": "page", "from": 700, "count": 25});
    assert_eq!(page.ask(&show).unwrap(), Value::Null);
    lose(&mut page);
    let next = json!({"do": "next_saved"});
    page.ask(&json!({"do": "save", "format": "tsv", "columns": ["position"]}))
        .unwrap();
    assert_eq!(page.ask(&next).unwrap(), Value::Null);
    lose(&mut page);
    is_gone(&mut page, &next);
    // What was kept still answers another filter.
    page.ask(&json!({"do": "ask", "ask": ask("ANNA", "depth > 890")}))
        .unwrap();
    page.work().unwrap();
    assert_eq!(page.progress()["results"], 10);
    // The other sample was never read.
    let calls = [
        json!({"do": "state"}),
        json!({"do": "page", "from": 0, "count": 25}),
        json!({"do": "line", "row": 1}),
        json!({"do": "choices", "field": "depth"}),
        json!({"do": "to_save", "format": "tsv"}),
    ];
    for sample in ["BERT", "ANNA"] {
        page.ask(&json!({"do": "ask", "ask": ask(sample, "depth > 5")}))
            .unwrap();
        lose(&mut page);
        for call in &calls {
            is_gone(&mut page, call);
        }
        is_gone(&mut page, &json!({"do": "save", "format": "tsv"}));
    }
    // The person puts the disk back.
    page.ask(&json!({"do": "ask", "ask": ask("BERT", "depth > 5")}))
        .unwrap();
    // Nobody has to wait for the header before asking something else. A save starts once all is read.
    let save = json!({"do": "save", "format": "tsv", "columns": ["position"]});
    assert_eq!(page.ask(&save), Ok(Value::Null));
    let choices = page.ask(&json!({"do": "choices", "field": "depth"}));
    assert_eq!(choices, Ok(Value::Null));
    let unknown = page.ask(&json!({"do": "ask", "ask": ask("CARL", "")}));
    assert!(text(&unknown.unwrap_err()["message"]).contains("ANNA"));
    page.work().unwrap();
    assert_eq!(page.progress()["results"], 128);
    page.ask(&save).unwrap();
    let saved = page.wait(&next).unwrap();
    assert_eq!(text(&saved["text"]).lines().count(), 129);
}

#[test]
fn a_page_hears_when_a_saved_file_needs_more_lookups() {
    let vcf = varied_file(2_500);
    let mut page = Page::start(&varied, &vcf, &json!({}), None).unwrap();
    page.read().unwrap();
    let needs = |page: &mut Page<'_>| page.progress()["saveNeedsLookups"] == true;
    assert!(!needs(&mut page));
    page.ask(&json!({"do": "save", "format": "tsv"})).unwrap();
    // The page asks for lookups only when it hears that there are some, and takes no text yet.
    let mut times = 0;
    loop {
        page.read().unwrap();
        if !needs(&mut page) {
            break;
        }
        times += 1;
        while page.look_up(200) {
            // Nobody reads the file meanwhile, so the next part is still to come.
        }
        assert!(!needs(&mut page), "it says so although nothing is left");
    }
    assert!(times > 2, "heard only {times} times");
    let mut text = String::new();
    let mut is_done = false;
    while !is_done {
        let part = page.ask(&json!({"do": "next_saved"})).unwrap();
        assert!(!part.is_null(), "it waits for lookups that nobody heard of");
        text += part["text"].as_str().unwrap();
        is_done = part["done"] == true;
    }
    let mut calm = Page::open(&varied, &vcf, &json!({})).unwrap();
    assert_eq!(text, calm.save("tsv").unwrap());
}
