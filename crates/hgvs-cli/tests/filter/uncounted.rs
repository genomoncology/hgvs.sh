//! What the summary and `--left-out-by-share` say about shares that nobody counted, for made-up
//! filters and files.

use super::in_a_page::agrees;
use super::{HEADER, generated::Dice, lookups, pipe, summary};
use hgvs_loopback::Call;
use serde_json::json;
use std::collections::BTreeSet;
use std::process::Output;
use std::sync::atomic::{AtomicUsize, Ordering};

const PAIRS: u64 = 600;
/// The names before a field, the samples, and the roles of each kind of file.
const PEOPLE: [(&[&str], &str, &[&str]); 3] = [
    (&[""], "S", &[]),
    (
        &["", "normal.", "tumor."],
        "N\tT",
        &["--tumor", "T", "--normal", "N"],
    ),
    (
        &["", "father.", "mother.", "child."],
        "F\tM\tC",
        &["--child", "C", "--father", "F", "--mother", "M"],
    ),
];
/// A sample's GT, DP, AD and AF for one alternate allele.
const COUNTED: [&str; 8] = [
    "0/1:20:10,10:0.5",
    "0/0:20:20,0:0.02",
    "0/1:9:9,0:0",
    "0/1:.:10,10:0.4",
    "0/0:0:0,0:.",
    "0/1:0:0,0:0.2",
    "./.:9:9,0:0.2",
    "0/1:20:.:0.05",
];
/// The caller found the allele, and no read shows it.
const DOUBTED: [&str; 3] = ["0/1:9:9,0:0.16", "1/1:30:30,0:0.05", "0/1:.:9,0:0.2"];
const IN_THE_FILE: [&str; 15] = [
    "allele_fraction >= 0.1",
    "allele_fraction < 0.1",
    "allele_fraction != 0",
    "allele_fraction in (0.1..0.4, 0.5, missing)",
    "depth >= 20",
    "depth < 20",
    "genotype = het",
    "genotype != hom",
    "genotype in (ref, missing)",
    "PASS",
    "position > 115",
    "filter = \"q10\"",
    "id = rs1",
    "id != rs1",
    "id = missing",
];
const LOOKED_UP: [&str; 4] = [
    "gene = TP53",
    "gene != TP53",
    "clinvar = Pathogenic",
    "clinvar = missing",
];

/// With brackets at odd places, and without.
fn line(dice: &mut Dice, names: &[&str], looks_up: bool, depth: usize) -> String {
    let not = dice.pick(&["", "", "not ", "not not "]);
    if depth == 0 || dice.below(4) == 0 {
        if looks_up && dice.below(3) == 0 {
            return format!("{not}{}", dice.pick(&LOOKED_UP));
        }
        let condition = dice.pick(&IN_THE_FILE);
        let is_own = ["PASS", "position", "filter", "id"]
            .iter()
            .any(|word| condition.starts_with(word));
        let name = if is_own { "" } else { dice.pick(names) };
        return format!("{not}{name}{condition}");
    }
    let parts: Vec<_> = (0..2 + dice.below(2))
        .map(|_| line(dice, names, looks_up, depth - 1))
        .collect();
    let line = parts.join(dice.pick(&[" and ", " or "]));
    match dice.below(3) {
        0 => line,
        1 => format!("({line})"),
        _ => format!("{not}({line})"),
    }
}

/// The file, the same without the shares in doubt, and the keys (`pos\talt`) of the alleles that
/// have one.
fn file(dice: &mut Dice, samples: &str) -> (String, String, BTreeSet<String>) {
    let columns = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT";
    let start = format!("{HEADER}{columns}\t{samples}\n");
    let (mut whole, mut without, mut passed) = (start.clone(), start, BTreeSet::new());
    for place in 100..130 {
        let filter = dice.pick(&["PASS", "PASS", "q10", "."]);
        let id = dice.pick(&[".", ".", "rs1", "rs2"]);
        let multi = dice.below(6) == 0;
        // The service refuses an N, fails on chr9, and nobody looks up <DEL>.
        let chrom = if place == 129 { "chr9" } else { "chr7" };
        let alts: &[&str] = if multi {
            &["T", "C"]
        } else {
            &[dice.pick(&["T", "T", "T", "T", "N", "<DEL>"])]
        };
        let row = format!(
            "{chrom}\t{place}\t{id}\tA\t{}\t.\t{filter}\t.\tGT:DP:AD:AF",
            alts.join(",")
        );
        whole += &row;
        without += &row;
        for _ in samples.split('\t') {
            if multi {
                let first_doubted = dice.below(2) == 0;
                let second_doubted = dice.below(2) == 0;
                let gt = dice.pick(&["1/2", "0/1", "0/2", "0/0"]);
                let (ad1, af1) = if first_doubted {
                    (0, "0.16")
                } else {
                    (10, "0.5")
                };
                let (ad2, af2) = if second_doubted {
                    (0, "0.16")
                } else {
                    (10, "0.5")
                };
                whole += &format!("\t{gt}:20:10,{ad1},{ad2}:{af1},{af2}");
                let first_unc = filter == "PASS" && first_doubted && matches!(gt, "1/2" | "0/1");
                let second_unc = filter == "PASS" && second_doubted && matches!(gt, "1/2" | "0/2");
                if first_unc {
                    passed.insert(format!("{place}\tT"));
                }
                if second_unc {
                    passed.insert(format!("{place}\tC"));
                }
                if first_unc || second_unc {
                    let ad1 = if first_unc { "." } else { &ad1.to_string() };
                    let ad2 = if second_unc { "." } else { &ad2.to_string() };
                    let af1 = if first_unc { "." } else { af1 };
                    let af2 = if second_unc { "." } else { af2 };
                    without += &format!("\t{gt}:20:10,{ad1},{ad2}:{af1},{af2}");
                } else {
                    without += &format!("\t{gt}:20:10,{ad1},{ad2}:{af1},{af2}");
                }
            } else {
                let in_doubt = dice.below(2) == 0;
                let value = dice.pick(if in_doubt { &DOUBTED } else { &COUNTED });
                whole += &format!("\t{value}");
                if in_doubt && filter == "PASS" {
                    passed.insert(format!("{place}\t{}", alts[0]));
                    let known: Vec<_> = value.split(':').take(2).collect();
                    without += &format!("\t{}:.:.", known.join(":"));
                } else {
                    without += &format!("\t{value}");
                }
            }
        }
        whole.push('\n');
        without.push('\n');
    }
    (whole, without, passed)
}

/// The place of the variant decides what the service knows about it. `chr9` fails with a row fault
/// and alt `N` is refused in `lookups::reply_to`.
fn service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    lookups::reply_to(call, &|variant| {
        let place = variant.split('|').nth(1).unwrap().parse::<usize>().unwrap();
        let name = |gene, transcript| {
            json!({"transcript": transcript, "gene": gene, "canonical": true,
                "hgvs_c": format!("{transcript}:c.1A>T")})
        };
        let names = match place % 4 {
            0 => json!([]),
            1 => json!([name("TP53", "NM_1.1")]),
            2 => json!([name("BRCA1", "NM_2.1")]),
            _ => json!([name("TP53", "NM_1.1"), name("BRCA1", "NM_2.1")]),
        };
        let clinvar = match place % 3 {
            0 => json!({"status": "no_match"}),
            id => {
                let text = ["Pathogenic", "Benign"][id - 1];
                json!({"records": [{"variant_id": id, "classifications": [{"kind": "germline",
                    "text": text, "review_status": "practice guideline"}]}]})
            }
        };
        json!({"names": names, "clinvar": clinvar})
    })
}

fn run_filter(
    seed: u64,
    filter: &str,
    roles: &[&str],
    vcf: &str,
    form: &[&str],
    more: &[&str],
) -> Output {
    let has_lookup = ["gene", "clinvar"].iter().any(|word| filter.contains(word));
    let fields: &[&str] = match form {
        _ if !has_lookup => &["--no-lookup"],
        ["--json"] | ["-q"] => &["--fields", "clinvar.records.variant_id"],
        _ => &[],
    };
    let args = [form, &["vcf", "-", "--filter", filter], fields, more, roles].concat();
    let out = pipe(service, vcf, &args).0;
    let said = String::from_utf8_lossy(&out.stderr);
    // 0 ok, 1 too many refused, 4 row fault (chr9).
    assert!(
        matches!(out.status.code(), Some(0 | 1 | 4)),
        "{seed}: {filter}: {said}"
    );
    out
}

fn alleles(out: &Output) -> BTreeSet<String> {
    let table = String::from_utf8(out.stdout.clone()).unwrap();
    table.lines().skip(1).map(str::to_owned).collect()
}

fn check_counts(
    said: &serde_json::Value,
    listed: usize,
    has_lookup: bool,
    plain_text: &str,
    place: &str,
) -> (usize, usize) {
    if let Some(obj) = said.as_object() {
        let keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
        let allowed = BTreeSet::from(["alleles", "maybe", "samples"]);
        assert!(
            keys.is_subset(&allowed) && keys.contains("samples"),
            "{place}: unexpected keys"
        );
    }
    let definite = said["alleles"].as_u64().unwrap_or(0) as usize;
    let possible = said["maybe"].as_u64().unwrap_or(0) as usize;
    assert!(
        definite <= listed,
        "{place}: definite {definite} > listed {listed}"
    );
    assert!(
        definite + possible >= listed,
        "{place}: definite {definite} + possible {possible} < listed {listed}"
    );
    if listed > 0 {
        assert!(
            !said.is_null(),
            "{place}: silent while switch lists {listed}"
        );
    }
    if !has_lookup {
        assert_eq!(
            possible, 0,
            "{place}: file-only filter had maybe {possible}"
        );
        assert_eq!(definite, listed, "{place}: file-only definite != listed");
    }
    match (definite, possible) {
        (0, 0) => assert!(
            !plain_text.contains("--left-out-by-share"),
            "{place}: {plain_text}"
        ),
        (_, 0) => assert!(
            !plain_text.contains("may have left") && plain_text.contains("--left-out-by-share"),
            "{place}: {plain_text}"
        ),
        (0, _) => assert!(
            plain_text.contains("may have left") && plain_text.contains("--left-out-by-share"),
            "{place}: {plain_text}"
        ),
        (n, m) => assert!(
            plain_text.contains(&format!("left out {n}, and may have left out {m} more"))
                && plain_text.contains("--left-out-by-share"),
            "{place}: {plain_text}"
        ),
    }
    (definite, possible)
}

fn check(seed: u64) -> &'static str {
    let mut dice = Dice(0x0108_5eed_0f50_aa31 ^ (seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let (names, samples, roles) = PEOPLE[dice.below(3)];
    let looks_up = dice.below(2) == 0;
    let depth = 1 + dice.below(3);
    let filter = line(&mut dice, names, looks_up, depth);
    let keeps: &[&str] = [&[][..], &["--keep-unknown"]][dice.below(2)];
    let (whole, without, passed) = file(&mut dice, samples);
    let has_lookup = ["gene", "clinvar"].iter().any(|word| filter.contains(word));
    let ask =
        |vcf: &str, form: &[&str], more: &[&str]| run_filter(seed, &filter, roles, vcf, form, more);
    let plain_out = ask(&whole, &["--json"], keeps);
    let plain_text = String::from_utf8(ask(&whole, &["-q"], keeps).stderr).unwrap();
    let plain_summary = summary(&plain_out);
    let said = &plain_summary["share_not_counted"];
    let place = format!("{seed}: {filter}: {said}");
    let switched_out = ask(
        &whole,
        &["--tsv"],
        &[&["--columns", "pos,alt", "--left-out-by-share"], keeps].concat(),
    );
    let switched_summary = summary(&switched_out);
    let listed = alleles(&switched_out);
    assert_eq!(switched_summary["alleles_unknown"], 0, "{place}");
    assert!(switched_summary["share_not_counted"].is_null(), "{place}");
    assert_eq!(
        switched_summary["alleles_matched"].as_u64().unwrap() as usize,
        listed.len(),
        "{place}"
    );
    // Nothing in the switched list is kept by the plain filter (even with --keep-unknown).
    let kept_open = alleles(&ask(
        &whole,
        &["--tsv"],
        &["--columns", "pos,alt", "--keep-unknown"],
    ));
    assert!(
        listed.is_disjoint(&kept_open),
        "{place}: {listed:?} vs {kept_open:?}"
    );
    let (definite, possible) = check_counts(said, listed.len(), has_lookup, &plain_text, &place);
    // Check against the independent copy without the uncounted shares (except when the filter asks
    // explicitly for `missing` on allele_fraction, where replacing AD/AF with `.` turns it into
    // `Value::Missing` rather than `Value::Unknown`).
    if !filter.contains("0.5, missing") && !whole.contains("T,C") {
        let after = alleles(&ask(
            &without,
            &["--tsv"],
            &["--columns", "pos,alt", "--keep-unknown"],
        ));
        let wanted: BTreeSet<_> = passed
            .difference(&kept_open)
            .cloned()
            .collect::<BTreeSet<_>>()
            .intersection(&after)
            .cloned()
            .collect();
        assert_eq!(listed, wanted, "{place}");
    }
    if definite == 0 && possible == 0 {
        "nothing"
    } else if definite > 0 && possible > 0 {
        "both"
    } else if possible > 0 {
        "may have"
    } else if has_lookup {
        "looked up"
    } else {
        "file only"
    }
}

#[test]
fn the_number_is_what_the_switch_lists_and_none_of_it_was_kept() {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut seen = Vec::new();
        loop {
            let seed = next.fetch_add(1, Ordering::Relaxed) as u64;
            if seed >= PAIRS {
                return seen;
            }
            seen.push(check(seed));
        }
    };
    let seen: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(work)).collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    for (kind, least) in [
        ("file only", 40),
        ("may have", 10),
        ("both", 3),
        ("looked up", 5),
        ("nothing", 40),
    ] {
        let count = seen.iter().filter(|found| **found == kind).count();
        assert!(count >= least, "{kind}: {count}");
    }
}

#[test]
fn left_out_by_share_works_with_sort_columns_and_in_a_page() {
    let rows = [
        "chr17\t7673776\ta\tG\tC\t50\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:15:15,0:0.16\n",
        "chr7\t100\tb\tA\tT\t90\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:30:30,0:0.20\n",
        "chr7\t200\tc\tA\tT\t30\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:20:10,10:0.50\n",
        "chr7\t300\td\tA\tT,C\t70\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0,0:0,0\t1/2:20:10,10,0:0.5,0.16\n",
    ];
    let vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tNORMAL\tTUMOR\n{}",
        rows.concat()
    );
    let pair = ["--tumor", "TUMOR", "--normal", "NORMAL"];
    for args in [
        vec![
            "--filter",
            "pass and allele_fraction >= 0.1",
            "--left-out-by-share",
        ],
        vec![
            "--filter",
            "pass and allele_fraction >= 0.1",
            "--left-out-by-share",
            "--sort",
            "quality desc,position",
        ],
        vec![
            "--filter",
            "gene = TP53 and allele_fraction >= 0.1",
            "--left-out-by-share",
            "--sort",
            "gene,quality desc",
            "--columns",
            "id,gene,allele_fraction,caller_fraction,matched",
        ],
        vec![
            "--filter",
            "clinvar = \"Pathogenic\" or allele_fraction >= 0.1",
            "--left-out-by-share",
            "--keep-unknown",
        ],
    ] {
        let all: Vec<&str> = args.into_iter().chain(pair).collect();
        assert!(agrees(&lookups::service, &vcf, &all), "{all:?}");
    }
}
