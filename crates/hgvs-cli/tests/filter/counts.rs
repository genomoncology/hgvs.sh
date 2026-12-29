//! Several questions counted at once, beside the rows that a page shows. That each count is the
//! command's own is compared for every filter of these tests, in `in_a_page.rs`.

use super::HEADER;
use super::in_a_page::{Page, Service};
use super::page::varied;
use hgvs_loopback::Call;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const PED: &str = "FAM\tKID\tDAD\tMUM\t1\t2\nFAM\tDAD\t0\t0\t1\t1\nFAM\tMUM\t0\t0\t2\t1\n";
const QUESTIONS: [&str; 4] = [
    "new_in_child",
    "both_copies",
    "x_from_mother",
    "clinvar = Pathogenic",
];

/// The readings of KID, DAD and MUM, over and over.
const READINGS: [[&str; 3]; 6] = [
    ["0/1:30:99:15,15", "0/0:30:99:30,0", "0/0:30:99:30,0"],
    ["0/1:30:99:15,15", "0/0:4:9:4,0", "0/0:30:99:30,0"],
    ["1/1:30:99:0,30", "0/1:30:99:15,15", "0/1:30:99:15,15"],
    ["0/1:30:99:15,15", "0/1:30:99:15,15", "0/0:30:99:30,0"],
    ["0/1:30:99:15,15", "./.:.:.:.", "0/0:30:99:30,0"],
    ["0/0:30:99:30,0", "0/1:30:99:15,15", "0/0:30:99:30,0"],
];

fn family(rows: usize) -> String {
    let mut vcf =
        format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tMUM\tKID\tDAD\n");
    for (n, [kid, dad, mum]) in (1..=rows).zip(READINGS.iter().cycle()) {
        let quality = n * 37 % 90;
        vcf +=
            &format!("chr4\t{n}\t.\tG\tT\t{quality}\tPASS\t.\tGT:DP:GQ:AD\t{mum}\t{kid}\t{dad}\n");
    }
    vcf
}

fn counting(filters: &[&str], within: &str) -> Value {
    json!({"do": "counts", "filters": filters, "within": within})
}

/// What the page says when this filter is its question.
fn asked(vcf: &str, filter: &str) -> Value {
    asked_of(&varied, vcf, filter)
}

fn asked_of(service: Service<'_>, vcf: &str, filter: &str) -> Value {
    let ask = json!({"ped": PED, "filter": filter});
    let mut page = Page::open(service, vcf, &ask).unwrap();
    let progress = page.progress();
    let (summary, family) = (&progress["summary"], &progress["summary"]["family"]);
    let mut wanted = json!({
        "rows": summary["rows_kept"],
        "rowsUnknown": summary["rows_unknown"],
        "results": progress["results"],
        "unknown": progress["unknown"],
    });
    if family["rows_not_well_read"].is_number() {
        wanted["rowsNotWellRead"] = family["rows_not_well_read"].clone();
        wanted["rowsWithoutAReading"] = family["rows_without_a_reading"].clone();
    }
    wanted
}

#[test]
fn several_questions_are_counted_beside_the_rows_on_screen() {
    let vcf = family(600);
    let ask = json!({"ped": PED, "filter": "both_copies", "sort": "quality desc"});
    let mut page = Page::open(&varied, &vcf, &ask).unwrap();
    let look = json!({"do": "page", "from": 20, "count": 10});
    let shown = page.wait(&look).unwrap();
    page.work().unwrap();
    let (shown, told) = (page.wait(&look).unwrap_or(shown), page.progress());

    // A blank one has no condition, so it counts the whole family.
    let filters = [&QUESTIONS[..], &["new_in_child and well_read", " "]].concat();
    let counts = page.counts(&filters, "").unwrap();
    for (filter, count) in filters[..5].iter().zip(counts.as_array().unwrap()) {
        assert_eq!(*count, asked(&vcf, filter), "{filter}");
    }
    assert_eq!(counts[0]["rows"], 200);
    assert_eq!(counts[0]["rowsNotWellRead"], 100);
    assert_eq!(counts[0]["rowsUnknown"], 100);
    assert_eq!(counts[5]["rows"], 600);

    assert_eq!(page.progress(), told);
    assert_eq!(page.wait(&look).unwrap(), shown);
    assert_eq!(page.counts(&[], "").unwrap(), json!([]));
}

#[test]
fn a_filter_of_the_file_holds_for_each_question() {
    let vcf = family(600);
    let mut page = Page::open(&varied, &vcf, &json!({"ped": PED})).unwrap();
    // Without brackets around both, `or` would let all the others in.
    let within = "quality < 20 or gene = GENE031 or quality > 80";
    let own = "new_in_child or both_copies";
    let counts = page.counts(&[own, "clinvar = Benign", ""], within).unwrap();
    for (filter, count) in [
        (format!("({within}) and ({own})"), &counts[0]),
        (format!("({within}) and clinvar = Benign"), &counts[1]),
        (within.to_owned(), &counts[2]),
        // The same question in other rows.
        (
            "quality > 60 and (new_in_child or both_copies)".to_owned(),
            &page
                .counts(&[own, "clinvar = Benign", ""], "quality > 60")
                .unwrap()[0],
        ),
    ] {
        assert_eq!(*count, asked(&vcf, &filter), "{filter}");
    }
}

#[test]
fn a_question_that_cannot_be_asked_says_why_and_leaves_the_others() {
    let vcf = family(60);
    let roles = json!({"child": "KID", "father": "DAD"});
    let mut page = Page::open(&varied, &vcf, &json!({"roles": roles})).unwrap();
    let filters = ["father.depth < 10", "new_in_child", "pass and nothing = 1"];
    let counts = page.counts(&filters, "pass").unwrap();
    assert_eq!(counts[0]["rows"], 10);
    let fault = &counts[1]["fault"];
    assert_eq!(
        (&fault["code"], &fault["role"]),
        (&json!("role_needed"), &json!("mother"))
    );
    // The place is that in the question itself.
    let fault = &counts[2]["fault"];
    assert_eq!(
        (&fault["code"], &fault["position"]),
        (&json!("invalid_filter"), &json!(10))
    );

    let refused = page.ask(&counting(&["pass"], "depth >")).unwrap_err();
    assert_eq!(refused["code"], "invalid_filter");
    // Brackets that only fit together are none of the two filters.
    let refused = page
        .ask(&counting(&["pass"], "pass) or (pass"))
        .unwrap_err();
    assert_eq!(refused["code"], "invalid_filter");
    let counts = page.counts(&["pass) or (pass"], "").unwrap();
    assert_eq!(counts[0]["fault"]["code"], "invalid_filter");
}

/// A page knows who is who as soon as the file is open, and any question may follow.
#[test]
fn a_question_about_a_known_person_never_reads_the_file_again() {
    let vcf = family(60);
    let named = vcf.replace(
        "##reference",
        "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n##reference",
    );
    // The same without the mother's column.
    let pair = vcf.lines().map(|line| {
        let mut cells: Vec<_> = line.split('\t').collect();
        if cells.len() > 1 {
            cells.remove(9);
        }
        cells.join("\t") + "\n"
    });
    let pair = pair.collect::<String>().replace(
        "##reference",
        "##tumor_sample=KID\n##normal_sample=DAD\n##reference",
    );
    let trio = [
        "new_in_child",
        "depth > 5",
        "mother.depth > 5",
        "both_copies",
    ];
    let twins = [
        "tumor.alt_reads > 5",
        "normal.alt_reads = 0",
        "gq > 50",
        "pass",
    ];
    let roles = json!({"child": "KID", "father": "DAD", "mother": "MUM"});
    for (vcf, ask, filters) in [
        (&vcf, json!({"ped": PED}), trio),
        (&vcf, json!({"roles": roles}), trio),
        (&vcf, json!({"ped": PED, "sample": "MUM"}), trio),
        (
            &vcf,
            json!({"ped": PED, "filter": "father.depth > 9"}),
            trio,
        ),
        (&named, json!({}), trio),
        (&pair, json!({}), twins),
        (&pair, json!({"filter": "depth > 3"}), twins),
    ] {
        let mut page = Page::start(&varied, vcf, &ask, None).unwrap();
        page.read().unwrap();
        let mut step_through = |call: &Value, ends: &dyn Fn(&Value) -> bool| loop {
            let answer = page.ask(call).unwrap();
            if ends(&answer) {
                return answer;
            }
            let step = page.ask(&json!({"do": "step"})).unwrap();
            assert!(step.is_string(), "{ask} reads the file again: {step}");
        };
        let counts = step_through(&counting(&filters, ""), &|counts| !counts.is_null());
        for (filter, count) in filters.iter().zip(counts.as_array().unwrap()) {
            let mut question = ask.clone();
            question["filter"] = json!(filter);
            step_through(&json!({"do": "ask", "ask": question}), &|_| true);
            let is_done = |progress: &Value| progress["done"] == true;
            let progress = step_through(&json!({"do": "progress"}), &is_done);
            assert_eq!(progress["results"], count["results"], "{ask} {filter}");
        }
    }
}

#[test]
fn a_newer_call_gives_the_newer_answer() {
    // More rows than the reader looks at in one step.
    let vcf = family(40_000);
    let ask = json!({"ped": PED});
    let mut page = Page::start(&varied, &vcf, &ask, None).unwrap();
    // Nobody can tell how many there are before the whole file is read.
    let first = counting(&["new_in_child", "both_copies"], "");
    let second = counting(&["both_copies"], "quality > 40");
    assert_eq!(page.ask(&first), Ok(Value::Null));
    page.read().unwrap();
    assert_eq!(page.wait(&first).unwrap()[1]["rows"], 6_667);

    assert_eq!(page.ask(&second), Ok(Value::Null));
    assert_eq!(page.ask(&json!({"do": "step"})), Ok(json!("busy")));
    assert_eq!(page.ask(&first), Ok(Value::Null));
    assert_eq!(page.ask(&json!({"do": "step"})), Ok(json!("busy")));
    let counts = page.wait(&second).unwrap();
    let wanted = asked(&vcf, "quality > 40 and both_copies");
    assert_eq!(counts, json!([wanted]));

    // Another child has other counts, also for the same filters.
    page.wait(&first).unwrap();
    let ask = json!({"roles": {"child": "DAD", "father": "KID", "mother": "MUM"}});
    page.ask(&json!({"do": "ask", "ask": ask})).unwrap();
    let counts = page.wait(&first).unwrap();
    assert_eq!(counts[0]["rows"], 6_666);
}

const HEAD: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT";

/// A boy and his parents, some of them read badly or not at all.
fn mixed_family() -> String {
    const HET: &str = "0/1:30:99:15,15";
    const REF: &str = "0/0:30:99:30,0";
    const ONE: &str = "1:30:99:0,30";
    let rows = [
        ("chr2", [HET, REF, REF]),
        ("chr2", [HET, "0/0:4:9:4,0", REF]),
        ("chr2", [HET, "./.:.:.:.", REF]),
        // His father counts on X too for how well he was read, whatever he has there.
        ("chrX", [ONE, "0:30:99:30,0", HET]),
        ("chrX", [ONE, "0:2:9:2,0", HET]),
        ("chrX", ["1:30:99:12,18", ".:.:.:.", REF]),
        ("chrM", [ONE, "0:2:9:2,0", "0:30:99:30,0"]),
    ];
    let mut vcf = format!("{HEADER}{HEAD}\tKID\tDAD\tMUM\n");
    for (at, (chromosome, people)) in rows.iter().enumerate() {
        let position = 100_000_000 + at;
        let people = people.join("\t");
        vcf += &format!("{chromosome}\t{position}\t.\tG\tA\t50\tPASS\t.\tGT:DP:GQ:AD\t{people}\n");
    }
    vcf
}

fn tumor(format: &str, rows: [[&str; 2]; 2]) -> String {
    let mut vcf = format!("{HEADER}{HEAD}\tNORMAL\tTUMOR\n");
    for (at, [normal, tumor]) in rows.iter().enumerate() {
        let position = 100 + at;
        vcf += &format!("chr7\t{position}\t.\tA\tT\t.\tPASS\t.\t{format}\t{normal}\t{tumor}\n");
    }
    vcf
}

/// Whoever taps a question finds as many rows as its button says, by the same rules.
#[test]
fn a_question_shows_as_many_rows_as_its_count_says() {
    let family = mixed_family();
    let strelka = tumor(
        "DP:FDP:SDP:SUBDP:AU:CU:GU:TU",
        [
            ["60:0:0:0:60,62:0,0:0,0:0,1", "62:2:0:0:45,47:0,0:0,0:15,18"],
            ["60:0:0:0:57,57:0,0:0,0:3,3", "60:0:0:0:58,58:0,0:0,0:2,2"],
        ],
    );
    // 3 of 57 reads are 5.3%, and Mutect2 calls them 6%.
    let mutect = tumor(
        "GT:AD:AF:DP",
        [
            ["0/0:60,0:0.016:60", "0/1:45,15:0.258:60"],
            ["0/0:60,0:0.016:60", "0/1:54,3:0.06:57"],
        ],
    );
    let words = [
        "new_in_child",
        "new_in_child and well_read",
        "x_from_mother and well_read",
        "well_read = missing",
    ];
    let shares = [
        "tumor.allele_fraction >= 0.25",
        "tumor.allele_fraction > 0.055",
        "normal.allele_fraction = 0",
        "tumor.alt_reads >= 3 and normal.alt_reads = 0",
    ];
    let boy = json!({"ped": PED});
    let pair = json!({"roles": {"tumor": "TUMOR", "normal": "NORMAL"}});
    for (vcf, ask, filters, rows) in [
        (&family, &boy, words, [4, 1, 1, 2]),
        (&strelka, &pair, shares, [1, 1, 1, 1]),
        (&mutect, &pair, shares, [1, 1, 2, 2]),
    ] {
        let mut page = Page::open(&varied, vcf, ask).unwrap();
        let counts = page.counts(&filters, "pass").unwrap();
        for ((filter, count), rows) in filters.iter().zip(counts.as_array().unwrap()).zip(rows) {
            let mut question = ask.clone();
            question["filter"] = json!(format!("pass and {filter}"));
            page.ask(&json!({"do": "ask", "ask": question})).unwrap();
            page.read().unwrap();
            let look = json!({"do": "page", "from": 0, "count": 25});
            let shown = page.wait(&look).unwrap()["entries"].clone();
            assert_eq!(shown.as_array().unwrap().len(), rows, "{filter}\n{vcf}");
            assert_eq!(
                (&count["results"], &count["rows"]),
                (&json!(rows), &json!(rows))
            );
        }
    }
}

/// The page may list what nobody can judge. That is no match, and a count says how many there are.
#[test]
fn an_unknown_row_is_never_among_the_matches() {
    let vcf = family(60);
    let ask = json!({"ped": PED, "filter": "new_in_child", "keepUnknown": true});
    let mut page = Page::open(&varied, &vcf, &ask).unwrap();
    assert_eq!(page.progress()["listed"], 30);
    let counts = page.counts(&["new_in_child"], "").unwrap();
    assert_eq!(
        (&counts[0]["rows"], &counts[0]["rowsUnknown"]),
        (&json!(20), &json!(10))
    );
    assert_eq!(counts, json!([asked(&vcf, "new_in_child")]));
}

/// The service gets other data while the counts wait for it.
#[test]
fn no_count_mixes_two_releases_of_the_data() {
    let vcf = family(240);
    let after = |call: &Call| {
        let (status, body, headers) = varied(call);
        let body = body.replace(r#""clinvar":"test""#, r#""clinvar":"next""#);
        (status, body.replace("Likely pathogenic", "Benign"), headers)
    };
    let mut page = Page::open(&varied, &vcf, &json!({"ped": PED})).unwrap();
    let filters = ["clinvar = Benign and new_in_child", "clinvar = Benign"];
    page.wait(&counting(&filters, "")).unwrap();
    assert!(page.look_up(100));
    page.service = &after;
    let counts = page.counts(&filters, "").unwrap();
    for (filter, count) in filters.iter().zip(counts.as_array().unwrap()) {
        let wanted = asked_of(&after, &vcf, filter);
        assert_ne!(wanted, asked(&vcf, filter), "{filter}");
        assert_eq!(*count, wanted, "{filter}");
    }
}

/// The counts of a filter that looks something up. A page calls `nextLookup` until there is no
/// more, and again whenever it hears something new.
#[test]
fn a_page_hears_until_the_counts_have_all_their_lookups() {
    let vcf = family(240);
    let (sent, is_down) = (Mutex::new(Vec::new()), AtomicBool::new(false));
    let service = |call: &Call| {
        if is_down.load(Ordering::Relaxed) {
            return (503, "down".to_owned(), Vec::new());
        }
        if let Ok(body) = serde_json::from_str::<Value>(&call.body) {
            let variants = body["variants"].as_array().cloned().unwrap_or_default();
            sent.lock().unwrap().extend(variants);
        }
        varied(call)
    };
    let ask = json!({"ped": PED, "filter": "clinvar = Benign and new_in_child"});
    let mut page = Page::open(&service, &vcf, &ask).unwrap();
    let needs = |page: &mut Page<'_>| page.progress()["countsToLookUp"].clone();
    assert_eq!(needs(&mut page), Value::Null);

    let filters = ["new_in_child", "clinvar = Benign and both_copies"];
    let call = counting(&filters, "");
    let counts = page.wait(&call).unwrap();
    // A page can't take a number for the count that isn't.
    assert_eq!(counts[0], asked(&vcf, filters[0]));
    assert_eq!(counts[1]["rows"], Value::Null);
    assert_eq!(counts[1]["results"], Value::Null);
    assert_eq!(counts[1]["toLookUp"], 40);
    assert_eq!(counts[1]["soFar"]["rows"], 0);
    assert_eq!(needs(&mut page), 40);

    is_down.store(true, Ordering::Relaxed);
    assert!(page.look_up(15));
    let progress = page.progress();
    assert_eq!(progress["countsToLookUp"], 40);
    assert!(progress["held"]["again"].is_number(), "{progress}");
    is_down.store(false, Ordering::Relaxed);
    page.ask(&json!({"do": "try_again"})).unwrap();
    assert!(page.look_up(15));
    page.read().unwrap();
    assert_eq!(needs(&mut page), 25);
    page.work().unwrap();
    assert_eq!(needs(&mut page), Value::Null);
    let counts = page.wait(&call).unwrap();
    assert_eq!(counts[1], asked(&vcf, filters[1]));
    assert_ne!(counts[1]["rows"], 0);

    let sent = sent.lock().unwrap();
    assert_eq!(
        sent.len(),
        sent.iter()
            .map(Value::to_string)
            .collect::<BTreeSet<_>>()
            .len()
    );
}

/// With a long file the first replies are gone before the last ones come. The counts take each
/// reply while it is there, so nothing is looked up twice for them.
#[test]
fn the_counts_take_each_reply_as_it_comes() {
    let vcf = family(240);
    let sent = Mutex::new(Vec::new());
    let service = |call: &Call| {
        if let Ok(body) = serde_json::from_str::<Value>(&call.body) {
            let variants = body["variants"].as_array().cloned().unwrap_or_default();
            sent.lock().unwrap().extend(variants);
        }
        varied(call)
    };
    let mut page = Page::start(&service, &vcf, &json!({}), None).unwrap();
    page.forget_replies();
    let within = "clinvar = Benign";
    let open = json!({"do": "open", "size": vcf.len(), "ask": {"ped": PED, "filter": within}});
    page.ask(&open).unwrap();
    page.read().unwrap();
    let call = counting(&["new_in_child", "both_copies"], within);
    page.wait(&call).unwrap();
    page.work().unwrap();
    let counts = page.wait(&call).unwrap();
    for (count, filter) in counts
        .as_array()
        .unwrap()
        .iter()
        .zip(["new_in_child", "both_copies"])
    {
        assert_eq!(
            *count,
            asked(&vcf, &format!("({within}) and ({filter})")),
            "{filter}"
        );
    }
    let sent = sent.lock().unwrap();
    assert_eq!(
        sent.len(),
        sent.iter()
            .map(Value::to_string)
            .collect::<BTreeSet<_>>()
            .len()
    );
}

const DAMAGED: &str = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\nchr1\t942934\t.\tG\tT\t30\tPASS\t.\tGT\t0/1\n";
const GENE: &str = "gene = TP53";

pub(super) fn damaged(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let (status, body, headers) = varied(call);
    let mut reply: Value = serde_json::from_str(&body).unwrap();
    if let Some(rows) = reply["results"].as_array_mut() {
        rows.fill(Value::Null);
    }
    (status, reply.to_string(), headers)
}

fn partial_report(args: &[&str]) -> String {
    let (out, _) = super::pipe(
        damaged,
        DAMAGED,
        &[&["vcf", "-", "--filter", GENE][..], args].concat(),
    );
    let message = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(4), "{message}");
    assert!(message.contains("1 lookup failed"), "{message}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn damaged_counts() {
    let counts = partial_report(&["--counts"]);
    assert!(counts.contains("shares\ttotal\t0\t"), "{counts}");
    assert!(counts.contains("effects\ttotal\t0\t"), "{counts}");
}

#[test]
fn damaged_why() {
    let why = partial_report(&["--why", "1"]);
    assert!(why.contains("its lookup failed"), "{why}");
    assert!(!why.contains("missing"));
}

#[test]
fn damaged_side_count() {
    let mut page = Page::open(&damaged, DAMAGED, &json!({})).unwrap();
    let counts = page.counts(&[GENE, "pass"], "").unwrap();
    assert_eq!(counts[0]["failed"], 1);
    assert_eq!(counts[0]["results"], 0);
    assert_eq!(counts[0]["unknown"], 1);
    assert_eq!(counts[1]["results"], 1);
    assert!(counts[1].get("failed").is_none());
}

#[test]
fn damaged_position_menu() {
    let mut page = Page::open(&damaged, DAMAGED, &json!({"filter":GENE})).unwrap();
    let menu = page
        .wait(&json!({"do":"choices","field":"position"}))
        .unwrap();
    assert!(menu.get("failed").is_none(), "{menu}");
    assert_eq!(menu["scope"], "filter");
}

#[test]
fn damaged_shared_vcf_error() {
    let service = |call: &Call| {
        let (status, body, heads) = varied(call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        reply["error"] = json!({"code":"internal_error","message":"Wrong data."});
        reply["results"][1] = Value::Null;
        (status, reply.to_string(), heads)
    };
    let file = family(2);
    let mut page = Page::open(&service, &file, &json!({"filter":GENE})).unwrap();
    let progress = page.progress();
    assert!(
        progress["held"]["message"]
            .as_str()
            .is_some_and(|s| s.contains("can't read")),
        "{progress}"
    );
    assert_eq!(progress["toLookUp"], 2);
}

#[test]
fn damaged_mixed_report() {
    let text = format!(
        "{DAMAGED}chr7\t140753336\t.\tA\tT\t30\tPASS\t.\tGT\t0/1\nchr1\t942935\t.\tG\tT\t30\tPASS\t.\tGT\t0/1\n"
    );
    let mixed = |call: &Call| {
        let (status, body, heads) = super::in_a_page::complete(&super::lookups::service, call);
        let mut reply: Value = serde_json::from_str(&body).unwrap();
        if let Some(rows) = reply["results"].as_array_mut() {
            for row in rows {
                if row["input"].as_str().unwrap().starts_with("chr1|") {
                    *row = Value::Null;
                }
            }
        }
        (status, reply.to_string(), heads)
    };
    let (out, _) = super::pipe(
        mixed,
        &text,
        &["vcf", "-", "--counts", "--filter", "gene = BRAF"],
    );
    assert_eq!(out.status.code(), Some(4));
    let printed = String::from_utf8(out.stdout).unwrap();
    assert!(printed.contains("shares\ttotal\t1\t"), "{printed}");
    assert!(printed.contains("effects\tmissense\t1\t"), "{printed}");
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(
        said.contains("2 lookups failed") && said.contains("too low"),
        "{said}"
    );
    let (out, _) = super::pipe(
        mixed,
        &text,
        &["vcf", "-", "--why", "2", "--filter", "gene = BRAF"],
    );
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("is listed.")
    );
    let (out, _) = super::pipe(mixed, &text, &["--json", "vcf", "-", "--why", "BRAF"]);
    assert_eq!(out.status.code(), Some(4));
    let why: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(why["variants"][0]["row"], 2);
    let said: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(said["failed"], 2);
}
