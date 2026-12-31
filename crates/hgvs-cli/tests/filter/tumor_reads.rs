//! A tumor's reads for a variant, and their share, as each caller writes them.

use super::in_a_page::Page;
use super::people::{ask, found};
use super::{HEADER, ids, lookups, pipe, service, summary};
use serde_json::{Value as Json, json};

const NAMES: [&str; 4] = ["--tumor", "TUMOR", "--normal", "NORMAL"];

/// Rows of an ID, REF, ALT and FORMAT, then the values of the normal and the tumor.
fn file(rows: &[[&str; 6]]) -> String {
    let mut vcf =
        format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tNORMAL\tTUMOR\n");
    for (at, [id, bases, alts, format, normal, tumor]) in rows.iter().enumerate() {
        let position = 100 + at;
        vcf += &format!(
            "chr7\t{position}\t{id}\t{bases}\t{alts}\t.\tPASS\t.\t{format}\t{normal}\t{tumor}\n"
        );
    }
    vcf
}

/// The tumor's share and reads, then the normal's, for each allele of each row.
fn shown(vcf: &str) -> Vec<String> {
    table(
        vcf,
        "id,allele_fraction,alt_reads,normal.allele_fraction,normal.alt_reads",
    )
}

fn table(vcf: &str, columns: &str) -> Vec<String> {
    let args = ["--tsv", "vcf", "-", "--no-lookup", "--columns", columns];
    let out = pipe(service, vcf, &[&args[..], &NAMES].concat()).0;
    assert_eq!(out.status.code(), Some(0));
    let table = String::from_utf8(out.stdout).unwrap();
    let lines = table.lines().skip(1);
    lines.map(|line| line.replace('\t', " ")).collect()
}

/// 45 reads for the reference and 15 for the variant, then 54 and 6. The normal has 60 and 0, then
/// 57 and 3.
const SUBSTITUTION: [&str; 3] = ["substitution", "A", "T"];
const DELETION: [&str; 3] = ["deletion", "AGG", "A"];
const INSERTION: [&str; 3] = ["insertion", "A", "ACC"];

/// Each caller's columns, the values of the two reads above, and the four shares that it states.
/// Empty where it states none.
struct Caller {
    name: &'static str,
    small: [&'static str; 3],
    long: [&'static str; 3],
    shares: [&'static str; 4],
}

const CALLERS: [Caller; 5] = [
    // Mutect2's share is an estimate: (15 + 1) / (60 + 2) for 15 of 60.
    Caller {
        name: "Mutect2",
        small: ["GT:AD:AF:DP", "0/0:60,0:0.016:60", "0/1:45,15:0.258:60"],
        long: ["GT:AD:AF:DP", "0/0:57,3:0.065:60", "0/1:54,6:0.113:60"],
        shares: ["0.258", "0.016", "0.113", "0.065"],
    },
    Caller {
        name: "DRAGEN",
        small: [
            "GT:SQ:AD:AF:DP",
            "0/0:9.8:60,0:0.000:60",
            "0/1:40.1:45,15:0.250:60",
        ],
        long: [
            "GT:SQ:AD:AF:DP",
            "0/0:9.8:57,3:0.050:60",
            "0/1:12.3:54,6:0.100:60",
        ],
        shares: ["0.250", "0.000", "0.100", "0.050"],
    },
    // The second number of each pair counts the doubtful reads too.
    Caller {
        name: "Strelka2",
        small: [
            "DP:FDP:SDP:SUBDP:AU:CU:GU:TU",
            "60:0:0:0:60,62:0,0:0,0:0,1",
            "62:2:0:0:45,47:0,0:0,0:15,18",
        ],
        long: [
            "DP:DP2:TAR:TIR:TOR",
            "60:62:57,60:3,4:1,1",
            "63:65:54,55:6,8:3,3",
        ],
        shares: ["", "", "", ""],
    },
    Caller {
        name: "VarDict",
        small: [
            "GT:DP:VD:AD:RD:AF",
            "0/0:60:0:60,0:30,30:0.0000",
            "0/1:60:15:45,15:22,23:0.2500",
        ],
        long: [
            "GT:DP:VD:AD:RD:AF",
            "0/0:60:3:57,3:28,29:0.0500",
            "0/1:60:6:54,6:27,27:0.1000",
        ],
        shares: ["0.2500", "0.0000", "0.1000", "0.0500"],
    },
    Caller {
        name: "VarScan2",
        small: [
            "GT:GQ:DP:RD:AD:FREQ:DP4",
            "0/0:.:60:60:0:0%:30,30,0,0",
            "0/1:.:60:45:15:25%:22,23,8,7",
        ],
        long: [
            "GT:GQ:DP:RD:AD:FREQ:DP4",
            "0/0:.:60:57:3:5%:28,29,2,1",
            "0/1:.:60:54:6:10%:27,27,3,3",
        ],
        shares: ["0.25", "0", "0.1", "0.05"],
    },
];

#[test]
fn the_same_reads_are_the_same_whoever_called_them() {
    for caller in &CALLERS {
        let row = |[id, bases, alts]: [&'static str; 3],
                   [format, normal, tumor]: [&'static str; 3]| {
            [id, bases, alts, format, normal, tumor]
        };
        let rows = [
            row(SUBSTITUTION, caller.small),
            row(DELETION, caller.long),
            row(INSERTION, caller.long),
        ];
        let vcf = file(&rows);
        let wanted = [
            "substitution 0.25 15 0 0",
            "deletion 0.1 6 0.05 3",
            "insertion 0.1 6 0.05 3",
        ];
        assert_eq!(shown(&vcf), wanted, "{}", caller.name);
        // The caller's own number stays beside it, with its own digits.
        let [small, small_normal, long, long_normal] = caller.shares;
        let wanted = [
            format!("substitution {small} {small_normal}"),
            format!("deletion {long} {long_normal}"),
            format!("insertion {long} {long_normal}"),
        ];
        let own = table(&vcf, "id,caller_fraction,normal.caller_fraction");
        assert_eq!(own, wanted, "{}", caller.name);
        for (filter, kept) in [
            ("alt_reads >= 15", &["substitution"][..]),
            ("alt_reads > 15", &[]),
            ("allele_fraction >= 0.2", &["substitution"]),
            (
                "alt_reads = 6 and normal.alt_reads = 3",
                &["deletion", "insertion"],
            ),
            ("normal.allele_fraction < 0.03", &["substitution"]),
            // One number is shown, filtered and sorted by.
            (
                "allele_fraction = 0.1 and normal.allele_fraction = 0.05",
                &["deletion", "insertion"],
            ),
        ] {
            let args = [&["--filter", filter], &NAMES[..]].concat();
            assert_eq!(found(&vcf, &args), kept, "{} {filter}", caller.name);
            assert_eq!(
                summary(&ask(&vcf, &args))["rows_unknown"],
                0,
                "{}",
                caller.name
            );
        }
    }
}

/// Hand-written rows in the form of Strelka 2.8.4 (`DP:FDP:SDP:SUBDP:AU:CU:GU:TU`, no `GT` or
/// `AD`, with tier1,tier2 pairs separated by commas): tier2 much larger than tier1, a non-round
/// intermediate share, and a 100% alternate site with zero reference reads.
#[test]
fn strelka_tier1_counts_give_the_same_share_as_direct_allele_counts() {
    let format = "DP:FDP:SDP:SUBDP:AU:CU:GU:TU";
    let vcf = file(&[
        [
            "tier_diff",
            "T",
            "A",
            format,
            "25:0:0:0:0,0:0,0:0,0:25,70",
            "32:0:0:0:8,11:0,0:0,0:24,69",
        ],
        [
            "mid_share",
            "G",
            "A",
            format,
            "48:0:0:0:0,0:0,0:48,48:0,0",
            "64:0:0:0:39,39:0,0:25,25:0,0",
        ],
        [
            "all_alt",
            "C",
            "T",
            format,
            "40:0:0:0:0,0:40,40:0,0:0,0",
            "28:0:0:0:0,0:0,0:0,0:28,28",
        ],
    ]);
    let wanted = [
        "tier_diff 0.25 8 0 0",
        "mid_share 0.609375 39 0 0",
        "all_alt 1 28 0 0",
    ];
    assert_eq!(shown(&vcf), wanted);
}

#[test]
fn a_reading_that_is_not_there_is_never_a_zero() {
    let snv = "AU:CU:GU:TU";
    let varscan = "RD:AD:FREQ";
    let vcf = file(&[
        // Each base has its own count. A pair for the whole row can't tell two alleles apart.
        [
            "bases",
            "A",
            "C,T",
            snv,
            "60,60:0,0:0,0:0,0",
            "45,47:5,6:0,0:15,18",
        ],
        [
            "lengths",
            "AGG",
            "A,AG",
            "TAR:TIR",
            "50,50:0,0",
            "54,55:6,8",
        ],
        ["two", "A", "C,T", varscan, "50:0:0%", "45:15:25%"],
        // Nobody read anything, or nobody says.
        ["nobody", "A", "T", snv, "0,0:0,0:0,0:0,0", ".:.:.:."],
        ["neither", "AGG", "A", "TAR:TIR", "0,0:0,0", ".:."],
        ["lone", "A", "T", "AD:FREQ", "0:.", "15:."],
        // An estimate says 2% where nobody read anything.
        ["empty", "A", "T", "AD:AF", "60,0:0.016", "0,0:0.500"],
        // Several letters aren't one base.
        [
            "letters",
            "AC",
            "GT",
            snv,
            "60,60:0,0:0,0:0,0",
            "45,47:5,6:0,0:15,18",
        ],
        // The reads tell the share, whatever the file says about it.
        ["digits", "A", "T", varscan, "100:0:0.05%", "23:14:37.84%"],
        ["all", "A", "T", varscan, "19:1:.", "0:30:100%"],
        ["comma", "A", "T", varscan, "57:3:5,0%", "45:15:"],
    ]);
    let wanted = [
        "bases 0.07692307692307693 5 0 0",
        "bases 0.23076923076923078 15 0 0",
        "lengths    ",
        "lengths    ",
        "two    ",
        "two    ",
        "nobody    0",
        "neither    0",
        "lone    ",
        "empty  0 0 0",
        "letters    ",
        "digits 0.3783783783783784 14 0 0",
        "all 1 30 0.05 1",
        "comma 0.25 15 0.05 3",
    ];
    assert_eq!(shown(&vcf), wanted);
    let args = [&["--filter", "allele_fraction = missing"], &NAMES[..]].concat();
    let missing = [
        "lengths", "two", "nobody", "neither", "lone", "empty", "letters",
    ];
    assert_eq!(found(&vcf, &args), missing);
    assert_eq!(ids(&ask(&vcf, &args)), missing);
}

#[test]
fn a_share_without_any_count_of_reads_is_the_callers_and_the_summary_says_so() {
    let vcf = file(&[
        ["counted", "A", "T", "AD:AF", "60,0:0.016", "45,15:0.258"],
        ["stated", "A", "T", "AF", "0.016", "0.258"],
        ["percent", "A", "T", "FREQ", "0%", "15.15%"],
        ["half", "A", "T", "AD:VAF", ".,0:0.02", "45,15:0.26"],
        ["none", "A", "T", "DP", "60", "60"],
    ]);
    let wanted = [
        "counted 0.25 15 0 0",
        "stated 0.258  0.016 ",
        "percent 0.1515  0 ",
        "half 0.25 15 0.02 ",
        "none    ",
    ];
    assert_eq!(shown(&vcf), wanted);
    let own = table(&vcf, "id,caller_fraction,normal.caller_fraction");
    let wanted = [
        "counted 0.258 0.016",
        "stated 0.258 0.016",
        "percent 0.1515 0",
        "half 0.26 0.02",
        "none  ",
    ];
    assert_eq!(own, wanted);

    let said = |filter: &str| {
        let out = ask(&vcf, &[&["--filter", filter], &NAMES[..]].concat());
        summary(&out)["share_from_the_caller"].clone()
    };
    assert_eq!(
        said("allele_fraction > 0.2"),
        json!({"alleles": 2, "samples": ["TUMOR"]})
    );
    assert_eq!(
        said("allele_fraction > 0.2 and normal.allele_fraction < 0.03"),
        json!({"alleles": 3, "samples": ["TUMOR", "NORMAL"]})
    );
    // Only where the answer hangs on it, and only the people whose share it is.
    for (filter, wanted) in [
        (
            "allele_fraction > 0.2 and id = stated",
            json!({"alleles": 1, "samples": ["TUMOR"]}),
        ),
        (
            "id != stated and not (alt = T and allele_fraction > 0.2)",
            json!({"alleles": 1, "samples": ["TUMOR"]}),
        ),
        (
            "id = half and (allele_fraction > 0.3 or normal.allele_fraction > 0.1)",
            json!({"alleles": 1, "samples": ["NORMAL"]}),
        ),
        ("alt = T or allele_fraction > 0.2", Json::Null),
        ("alt = C and allele_fraction > 0.2", Json::Null),
    ] {
        assert_eq!(said(filter), wanted, "{filter}");
    }
    assert!(said("alt_reads > 5").is_null());
    assert!(said("caller_fraction > 0.2").is_null());
    let filter = ["--filter", "allele_fraction > 0.2", "--format", "text"];
    let out = pipe(
        service,
        &vcf,
        &[&["vcf", "-", "--no-lookup"], &filter[..], &NAMES].concat(),
    )
    .0;
    let said = String::from_utf8(out.stderr).unwrap();
    let line = "For 2 alleles the file has no count of reads in TUMOR, so allele_fraction is the caller's own share there.";
    assert!(said.contains(line), "{said}");
}

/// Hand-written rows in the form of GATK 3.8 `MuTect2`, which writes `GT:AD:AF` with no `DP`
/// (including a normal sample with one alternate read and nonzero estimated `AF`).
#[test]
fn without_a_depth_the_reads_for_all_alleles_are_the_depth() {
    let vcf = file(&[
        [
            "no_dp",
            "C",
            "T",
            "GT:AD:AF",
            "0/0:54,1:0.018",
            "0/1:7,4:0.385",
        ],
        ["several", "A", "C,T", "GT:AD", "0/0:60,0,0", "0/1:45,5,15"],
        // Here the caller says that it doesn't know.
        ["unknown", "A", "T", "GT:AD:DP", "0/0:60,0:.", "0/1:45,15:."],
        [
            "stated",
            "A",
            "T",
            "GT:AD:DP",
            "0/0:60,0:61",
            "0/1:45,15:66",
        ],
        ["nothing", "A", "T", "GT:AF", "0/0:0", "0/1:0.2"],
    ]);
    let wanted = [
        "no_dp 11 55",
        "several 65 60",
        "several 65 60",
        "unknown  ",
        "stated 66 61",
        "nothing  ",
    ];
    assert_eq!(table(&vcf, "id,depth,normal.depth"), wanted);
    let args = [
        &["--filter", "depth >= 60 and normal.depth >= 60"],
        &NAMES[..],
    ]
    .concat();
    assert_eq!(found(&vcf, &args), ["several", "stated"]);
}

/// Hand-written row in the form of `MuTect2` passing an insertion without a read that shows it clearly.
const LONG: &str =
    "chr7\t100\tlong\tT\tTATATA\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0.044\t0/1:10,0:0.167\n";
const FOUND: &str =
    "chr7\t200\tfound\tA\tT\t.\tPASS\t.\tGT:AD:AF\t0/0:60,0:0.016\t0/1:45,15:0.258\n";
const BY_SHARE: &str = "pass and allele_fraction >= 0.1";

fn pair(rows: &[&str]) -> String {
    let columns = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tNORMAL\tTUMOR\n";
    format!("{HEADER}{columns}{}", rows.concat())
}

/// What the summary says about the shares that nobody counted. Asking again with
/// `--left-out-by-share` lists exactly those alleles, with none left unjudged.
fn not_counted(vcf: &str, args: &[&str], filter: &str) -> Json {
    let plain = ask(vcf, &[args, &["--filter", filter]].concat());
    let said = summary(&plain)["share_not_counted"].clone();
    let listed_out = ask(
        vcf,
        &[args, &["--filter", filter, "--left-out-by-share"]].concat(),
    );
    let listed = summary(&listed_out);
    let expected = said["alleles"].as_u64().unwrap_or(0);
    assert_eq!(listed["alleles_matched"], expected, "{filter}: {said}");
    assert_eq!(listed["alleles_unknown"], 0, "{filter}: {said}");
    assert!(listed["share_not_counted"].is_null(), "{filter}: {listed}");
    said
}

/// The second row contradicts itself: no depth beside ten reads for the reference.
#[test]
fn a_filter_by_share_names_the_passed_variants_that_it_leaves_out() {
    let rows = [
        "read\tT\tTA\t0/1:9:9:0:0.167",
        "called\tT\tTA\t0/1:0:10:0:0.167",
        "reference\tT\tTA\t0/0:0:10:0:0.167",
        "none\tT\tTA\t0/0:60:60:0:0.016",
        "half\tT\tTA\t0/1:20:10:10:0.5",
    ];
    let mut vcf = format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n");
    for (at, row) in (100..).zip(rows) {
        let [id, bases, alt, values] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{row}")
        };
        vcf += &format!("chr7\t{at}\t{id}\t{bases}\t{alt}\t.\tPASS\t.\tGT:DP:RD:AD:AF\t{values}\n");
    }
    let said = |filter| not_counted(&vcf, &[], filter);
    let one = json!({"alleles": 1, "samples": ["S"]});
    assert_eq!(said("allele_fraction >= 0.2"), one);
    assert_eq!(said(BY_SHARE), one);
    assert_eq!(said("not allele_fraction < 0.2"), one);
    assert_eq!(
        found(&vcf, &["--filter", BY_SHARE, "--left-out-by-share"]),
        ["read"]
    );
    for silent in [
        // It asks for no share, or for another one.
        "depth >= 1",
        "caller_fraction >= 0.2",
        "alt_reads >= 5",
        // It leaves none of them out.
        "allele_fraction = 0",
        "allele_fraction < 0.2 or depth >= 100",
        "allele_fraction >= 0.2 or depth >= 9",
        // It would leave them out anyway.
        "id = half and allele_fraction >= 0.2",
        "depth >= 10 and allele_fraction >= 0.2",
        "allele_fraction >= 0.2 and alt_reads >= 5",
        "not pass and allele_fraction >= 0.2",
    ] {
        assert!(said(silent).is_null(), "{silent}");
    }
    assert_eq!(said("allele_fraction >= 0.2 or depth >= 30"), one);
    // A missing depth can't say that the filter would have left it out.
    let vcf = vcf.replace("0/1:9:9:0", "0/1:.:9:0");
    assert_eq!(
        not_counted(&vcf, &[], "depth >= 5 and allele_fraction >= 0.2"),
        one
    );
    // A dot in ID is an answer (no ID), never missing: id = rs1 rules out dot rows.
    let dot_rows = [
        "chr7\t100\trs1\tA\tT\t.\tPASS\t.\tGT:AD:AF\t0/1:9,0:0.16\n",
        "chr7\t200\t.\tA\tT\t.\tPASS\t.\tGT:AD:AF\t0/1:9,0:0.16\n",
        "chr7\t300\t.\tA\tT\t.\tPASS\t.\tGT:AD:AF\t0/1:9,0:0.16\n",
    ];
    let dot_vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n{}",
        dot_rows.concat()
    );
    assert_eq!(
        not_counted(&dot_vcf, &[], "id = rs1 and allele_fraction >= 0.1"),
        one
    );
    assert_eq!(
        found(
            &dot_vcf,
            &[
                "--filter",
                "id = rs1 and allele_fraction >= 0.1",
                "--left-out-by-share",
            ]
        ),
        ["rs1"]
    );
    assert_eq!(
        not_counted(&dot_vcf, &[], "id = rs1 or allele_fraction >= 0.1"),
        json!({"alleles": 2, "samples": ["S"]})
    );
    let listed = table_with(
        &dot_vcf,
        &[
            "--filter",
            "id = rs1 or allele_fraction >= 0.1",
            "--left-out-by-share",
            "--columns",
            "position",
        ],
    );
    assert_eq!(listed, ["200", "300"]);
}

fn table_with(vcf: &str, args: &[&str]) -> Vec<String> {
    let all = [&["--tsv", "vcf", "-", "--no-lookup"], args].concat();
    let out = pipe(service, vcf, &all).0;
    assert_eq!(out.status.code(), Some(0));
    let table = String::from_utf8(out.stdout).unwrap();
    table.lines().skip(1).map(str::to_owned).collect()
}

#[test]
fn the_summary_says_whose_share_was_not_counted() {
    let normal = "chr7\t300\tnormal\tA\tT\t.\tPASS\t.\tGT:AD:AF\t0/1:30,0:0.1\t0/0:30,0:0\n";
    let failed = LONG.replace("\tPASS\t", "\tweak_evidence\t");
    let vcf = pair(&[LONG, FOUND, normal, &failed]);
    let said = |filter| not_counted(&vcf, &NAMES, filter);
    let tumor = json!({"alleles": 1, "samples": ["TUMOR"]});
    assert_eq!(said("allele_fraction >= 0.1"), tumor);
    assert_eq!(said("tumor.allele_fraction >= 0.1"), tumor);
    assert_eq!(
        said("normal.allele_fraction >= 0.1"),
        json!({"alleles": 1, "samples": ["NORMAL"]})
    );
    // A normal share of zero is what this filter wants.
    assert_eq!(
        said("allele_fraction >= 0.1 and normal.allele_fraction < 0.03"),
        tumor
    );
    assert_eq!(
        said("allele_fraction >= 0.1 or normal.allele_fraction >= 0.1"),
        json!({"alleles": 2, "samples": ["TUMOR", "NORMAL"]})
    );
    // Without a name in front it is the chosen sample's.
    let chosen = not_counted(&vcf, &["--sample", "NORMAL"], "allele_fraction >= 0.1");
    assert_eq!(chosen, json!({"alleles": 1, "samples": ["NORMAL"]}));

    // A sample in a dead branch is not named when another sample's share alone changes the answer.
    let both = "chr7\t400\tboth\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/1:30:30,0:0.1\t0/1:30:30,0:0.1\n";
    let dead = pair(&[both]);
    assert_eq!(
        not_counted(
            &dead,
            &NAMES,
            "allele_fraction >= 0.1 and (normal.allele_fraction >= 0.1 or depth >= 20)"
        ),
        tumor
    );
    // When only both together change the answer, both are named.
    assert_eq!(
        not_counted(
            &dead,
            &NAMES,
            "allele_fraction >= 0.1 and normal.allele_fraction >= 0.1"
        ),
        json!({"alleles": 1, "samples": ["TUMOR", "NORMAL"]})
    );
    // The same holds for the caller's own share: a dead branch is not named.
    let both_stated = "chr7\t400\tboth\tA\tT\t.\tPASS\t.\tGT:DP:AF\t0/1:30:0.05\t0/1:30:0.5\n";
    let out = ask(
        &pair(&[both_stated]),
        &[
            &[
                "--filter",
                "allele_fraction >= 0.1 or normal.allele_fraction >= 0.1",
            ],
            &NAMES[..],
        ]
        .concat(),
    );
    assert_eq!(
        summary(&out)["share_from_the_caller"],
        json!({"alleles": 1, "samples": ["TUMOR"]})
    );

    // A or (B and C) names all three samples (opening B beside C changes the answer), while a
    // sample in a dead branch is not named.
    let trio_head =
        format!("{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tF\tM\tC\n");
    let trio_args = ["--child", "C", "--father", "F", "--mother", "M"];
    let unc_trio = format!(
        "{trio_head}chr7\t100\ta\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/1:9:9,0:0.16\t0/1:9:9,0:0.16\t0/1:9:9,0:0.16\n"
    );
    assert_eq!(
        not_counted(
            &unc_trio,
            &trio_args,
            "allele_fraction >= 0.1 or (father.allele_fraction >= 0.1 and mother.allele_fraction >= 0.1)"
        ),
        json!({"alleles": 1, "samples": ["C", "F", "M"]})
    );
    assert_eq!(
        not_counted(
            &unc_trio,
            &trio_args,
            "allele_fraction >= 0.1 or (father.allele_fraction >= 0.1 and depth >= 20)"
        ),
        json!({"alleles": 1, "samples": ["C"]})
    );
    let stated_trio = format!(
        "{trio_head}chr7\t100\ta\tA\tT\t.\tPASS\t.\tGT:DP:AF\t0/1:9:0.05\t0/1:9:0.05\t0/1:9:0.05\n"
    );
    let out = ask(
        &stated_trio,
        &[
            &[
                "--filter",
                "allele_fraction >= 0.1 or (father.allele_fraction >= 0.1 and mother.allele_fraction >= 0.1)",
            ],
            &trio_args[..],
        ]
        .concat(),
    );
    assert_eq!(
        summary(&out)["share_from_the_caller"],
        json!({"alleles": 1, "samples": ["C", "F", "M"]})
    );
}

#[test]
fn each_alternate_allele_has_a_share_of_its_own() {
    let rows = [
        // Only the second is without a read, and both are in the sample.
        "chr7\t100\tone\tA\tC,G\t.\tPASS\t.\tGT:AD:AF\t0/0:9,0,0:0,0\t1/2:9,9,0:0.5,0.1\n",
        "chr7\t200\ttwo\tA\tC,G\t.\tPASS\t.\tGT:AD:AF\t0/0:9,0,0:0,0\t1/2:9,0,0:0.1,0.1\n",
        // The caller doesn't say that the sample has the second.
        "chr7\t300\tother\tA\tC,G\t.\tPASS\t.\tGT:AD:AF\t0/0:9,0,0:0,0\t0/1:9,9,0:0.5,0.1\n",
    ];
    let said = not_counted(&pair(&rows), &NAMES, "allele_fraction >= 0.2");
    assert_eq!(said, json!({"alleles": 3, "samples": ["TUMOR"]}));
}

/// The reads for the reference keep the call, whatever the depth says.
#[test]
fn a_depth_of_zero_beside_counted_reads_changes_nothing() {
    for (gt, wanted) in [("0/1", json!(1)), ("0/0", Json::Null)] {
        let row = format!(
            "chr7\t100\tlong\tT\tTA\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:0:9,0:0\t{gt}:0:10,0:0.167\n"
        );
        assert_eq!(
            not_counted(&pair(&[&row]), &NAMES, BY_SHARE)["alleles"],
            wanted
        );
    }
}

/// Nobody looks up what the filter leaves out by the file alone, so it says "may have left out".
/// With `--left-out-by-share`, those rows are looked up and the list is exact.
#[test]
fn a_lookup_that_could_rule_out_a_variant_is_done_only_with_the_switch() {
    let tp53 =
        "chr17\t7673776\tin_tp53\tG\tC\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0.044\t0/1:10,0:0.167\n";
    let other = "chr7\t100\tother\tT\tTA\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0.044\t0/1:10,0:0.167\n";
    let run = |rows: &[&str], args: &[&str]| {
        let fields = ["vcf", "-", "--fields", "clinvar"];
        let args = [&args[..1], &fields, &args[1..], &NAMES].concat();
        pipe(lookups::service, &pair(rows), &args).0
    };
    let filter = "gene = TP53 and allele_fraction >= 0.1";
    let plain = run(&[tp53, other, FOUND], &["--json", "--filter", filter]);
    assert_eq!(
        summary(&plain)["share_not_counted"],
        json!({"maybe": 2, "samples": ["TUMOR"]})
    );
    let text =
        String::from_utf8(run(&[tp53, other, FOUND], &["-q", "--filter", filter]).stderr).unwrap();
    assert!(
        text.contains("may have left them out") && text.contains("--left-out-by-share"),
        "{text}"
    );
    // With the switch, both candidates are looked up and only the TP53 variant stays.
    let switched = run(
        &[tp53, other, FOUND],
        &["--json", "--filter", filter, "--left-out-by-share"],
    );
    assert_eq!(ids(&switched), ["in_tp53"]);
    let switched_summary = summary(&switched);
    assert_eq!(switched_summary["alleles_matched"], 1);
    assert_eq!(switched_summary["alleles_unknown"], 0);
    assert!(switched_summary["share_not_counted"].is_null());

    // Another person's share says nothing about an allele that the chosen one doesn't carry,
    // for both uncounted and caller-stated shares.
    let normal = "gene = TP53 and normal.allele_fraction >= 0.1";
    let both_carried =
        "chr17\t7673776\tcarried\tG\tC\t.\tPASS\t.\tGT:AD:AF\t0/1:20,0:0.044\t0/1:10,0:0.167\n";
    let tumor_ref_uncounted = "chr17\t7673776\tref_uncounted\tG\tC\t.\tPASS\t.\tGT:AD:AF\t0/1:20,0:0.044\t0/0:10,0:0.167\n";
    let tumor_ref_stated =
        "chr17\t7673776\tref_stated\tG\tC\t.\tPASS\t.\tGT:AF\t0/1:0.05\t0/0:0.167\n";
    let of_normal = run(
        &[both_carried, tumor_ref_uncounted, tumor_ref_stated],
        &["--json", "--filter", normal],
    );
    let counts = summary(&of_normal);
    assert_eq!(
        counts["share_not_counted"],
        json!({"maybe": 1, "samples": ["NORMAL"]})
    );
    assert!(
        counts["share_from_the_caller"].is_null(),
        "tumor 0/0 must not name normal's caller share: {counts}"
    );
    let switched_normal = run(
        &[both_carried, tumor_ref_uncounted, tumor_ref_stated],
        &["--json", "--filter", normal, "--left-out-by-share"],
    );
    assert_eq!(ids(&switched_normal), ["carried"]);
}

/// Definite and provisional exclusions are counted apart, never silent where the switch lists rows,
/// and the caller's own share distinguishes definite from provisional dependence too.
#[test]
fn definite_and_possible_share_doubts_stay_apart_and_never_go_silent() {
    let run = |rows: &[&str], args: &[&str]| {
        let fields = ["vcf", "-", "--fields", "clinvar"];
        let args = [&args[..1], &fields, &args[1..], &NAMES].concat();
        pipe(lookups::service, &pair(rows), &args).0
    };
    let known =
        "chr7\t140753336\tknown\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:9:9,0:0.2\n";
    let missing =
        "chr7\t140753336\tmissing\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:.:9,0:0.2\n";
    let or_filter = "allele_fraction >= 0.1 or (depth >= 20 and gene = TP53)";

    // Both rows: row 1 is definite, row 2 is possible (missing depth beside an unlooked-up gene).
    let both = run(&[known, missing], &["--json", "--filter", or_filter]);
    assert_eq!(
        summary(&both)["share_not_counted"],
        json!({"alleles": 1, "maybe": 1, "samples": ["TUMOR"]})
    );
    let both_text =
        String::from_utf8(run(&[known, missing], &["-q", "--filter", or_filter]).stderr).unwrap();
    assert!(
        both_text.contains("left out 1, and may have left out 1 more")
            && both_text.contains("--left-out-by-share"),
        "{both_text}"
    );
    let listed = run(
        &[known, missing],
        &["--json", "--filter", or_filter, "--left-out-by-share"],
    );
    assert_eq!(ids(&listed), ["known", "missing"]);

    // Missing-depth row alone: never silent, counted as maybe, and listed by the switch.
    let alone = run(&[missing], &["--json", "--filter", or_filter]);
    assert_eq!(
        summary(&alone)["share_not_counted"],
        json!({"maybe": 1, "samples": ["TUMOR"]})
    );
    let alone_text =
        String::from_utf8(run(&[missing], &["-q", "--filter", or_filter]).stderr).unwrap();
    assert!(
        alone_text.contains("may have left it out") && alone_text.contains("--left-out-by-share"),
        "{alone_text}"
    );
    assert_eq!(
        ids(&run(
            &[missing],
            &["--json", "--filter", or_filter, "--left-out-by-share"]
        )),
        ["missing"]
    );

    // With --keep-unknown, row 2 is looked up (BRAF), so both settle to definite.
    let kept_unk = run(
        &[known, missing],
        &["--json", "--keep-unknown", "--filter", or_filter],
    );
    assert_eq!(
        summary(&kept_unk)["share_not_counted"],
        json!({"alleles": 2, "samples": ["TUMOR"]})
    );

    // Caller's own share: gene = TP53 could rule out BRAF by itself, so without a lookup it is maybe.
    let braf_low = "chr7\t140753336\tbraf_low\tA\tT\t.\tPASS\t.\tGT:DP:AF\t0/0:20:0\t0/1:9:0.02\n";
    let braf_high = "chr7\t140753336\tbraf_high\tA\tT\t.\tPASS\t.\tGT:DP:AF\t0/0:20:0\t0/1:9:0.5\n";
    let deep_low = "chr7\t140753336\tdeep_low\tA\tT\t.\tPASS\t.\tGT:DP:AF\t0/0:20:0\t0/1:30:0.02\n";
    let and_gene = "gene = TP53 and allele_fraction >= 0.1";
    let caller_maybe = run(&[braf_low], &["--json", "--filter", and_gene]);
    assert_eq!(
        summary(&caller_maybe)["share_from_the_caller"],
        json!({"maybe": 1, "samples": ["TUMOR"]})
    );
    let caller_maybe_text =
        String::from_utf8(run(&[braf_low], &["--format=text", "--filter", and_gene]).stderr)
            .unwrap();
    assert!(
        caller_maybe_text.contains("For 1 allele the file has no count of reads in TUMOR; the filter may go by the caller's own share there."),
        "{caller_maybe_text}"
    );
    // When BRAF is looked up (AF = 0.5 passes share), gene = TP53 rules it out: not named.
    let caller_ruled_out = run(&[braf_high], &["--json", "--filter", and_gene]);
    assert!(summary(&caller_ruled_out)["share_from_the_caller"].is_null());
    // Mix definite (3 rows) and possible (2 rows) for both uncounted and caller-stated shares.
    let mixed_unc = [known, known, known, missing, missing];
    let mixed_unc_text =
        String::from_utf8(run(&mixed_unc, &["-q", "--filter", or_filter]).stderr).unwrap();
    assert!(
        mixed_unc_text.contains("The filter left out 3, and may have left out 2 more. Add --left-out-by-share to look up the rest and see which the filter left out."),
        "{mixed_unc_text}"
    );
    let mixed = "(gene = TP53 or depth >= 20) and allele_fraction >= 0.1";
    let caller_both = run(
        &[deep_low, deep_low, deep_low, braf_low, braf_low],
        &["--json", "--filter", mixed],
    );
    assert_eq!(
        summary(&caller_both)["share_from_the_caller"],
        json!({"alleles": 3, "maybe": 2, "samples": ["TUMOR"]})
    );
    let caller_both_text = String::from_utf8(
        run(
            &[deep_low, deep_low, deep_low, braf_low, braf_low],
            &["--format=text", "--filter", mixed],
        )
        .stderr,
    )
    .unwrap();
    assert!(
        caller_both_text.contains("For 5 alleles the file has no count of reads in TUMOR. For 3 the filter goes by the caller's own share, and for 2 more it may."),
        "{caller_both_text}"
    );
}

/// An unlooked-up field has the same answer with and without the share, so branches already
/// settled by another condition never produce a false `maybe` or a needless lookup.
#[test]
fn settled_branch_beside_missing_depth_never_says_maybe() {
    let run = |rows: &[&str], args: &[&str]| {
        let fields = ["vcf", "-", "--fields", "clinvar"];
        let args = [&args[..1], &fields, &args[1..], &NAMES].concat();
        pipe(lookups::service, &pair(rows), &args).0
    };
    let rs1_unc =
        "chr7\t140753336\trs1\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:.:9,0:0.2\n";
    let rs1_caller =
        "chr7\t140753336\trs1\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:20:20,0:0\t0/1:.:.:0.02\n";
    for filter in [
        "gene = TP53 and depth >= 20 and (id = rs1 or allele_fraction >= 0.1)",
        "gene = TP53 and (depth >= 20 or allele_fraction >= 0.1)",
    ] {
        let plain = run(&[rs1_unc, rs1_caller], &["--json", "--filter", filter]);
        let counts = summary(&plain);
        assert!(
            counts["share_not_counted"].is_null(),
            "{filter}: false uncounted maybe: {counts}"
        );
        assert!(
            counts["share_from_the_caller"].is_null(),
            "{filter}: false caller maybe: {counts}"
        );
        let switched = run(
            &[rs1_unc, rs1_caller],
            &["--json", "--filter", filter, "--left-out-by-share"],
        );
        assert!(ids(&switched).is_empty(), "{filter}");
        assert_eq!(
            summary(&switched)["alleles_looked_up"],
            0,
            "{filter}: needless lookup under --left-out-by-share"
        );
    }

    // A sample whose share is already satisfied at 0 cannot turn a No into Unknown, so it is not
    // named in `share_not_counted.samples` even beside another looked-up branch.
    let both_unc =
        "chr17\t7673776\ta\tG\tC\t.\tPASS\t.\tGT:DP:AD:AF\t0/1:.:9,0:0.2\t0/1:.:9,0:0.2\n";
    let pre_lookup = "(gene = TP53 and allele_fraction >= 0.1) or (clinvar = Pathogenic and depth >= 20 and normal.allele_fraction < 0.1)";
    let plain = run(&[both_unc], &["--json", "--filter", pre_lookup]);
    assert_eq!(
        summary(&plain)["share_not_counted"],
        json!({"maybe": 1, "samples": ["TUMOR"]})
    );
    let post_lookup = "(gene = TP53 and allele_fraction >= 0.1) or (clinvar = Benign and normal.allele_fraction < 0.1)";
    let plain = run(&[both_unc], &["--json", "--filter", post_lookup]);
    assert_eq!(
        summary(&plain)["share_not_counted"],
        json!({"alleles": 1, "samples": ["TUMOR"]})
    );
}

/// Later transcripts and later ClinVar records count both for ordinary filtering and for
/// `--left-out-by-share`.
#[test]
fn later_transcript_and_later_clinvar_record_both_count() {
    let reply = |call: &hgvs_loopback::Call| {
        lookups::reply_to(call, &|_| {
            json!({
                "names": [
                    {"transcript": "NM_004333.6", "gene": "BRAF", "canonical": true, "hgvs_c": "NM_004333.6:c.1A>T"},
                    {"transcript": "NM_005228.5", "gene": "EGFR", "canonical": true, "hgvs_c": "NM_005228.5:c.1A>T"},
                ],
                "clinvar": {"records": [
                    {"variant_id": 1, "classifications": [{"kind": "germline", "text": "Benign", "review_status": "practice guideline"}]},
                    {"variant_id": 2, "classifications": [{"kind": "germline", "text": "Pathogenic", "review_status": "practice guideline"}]},
                ]}
            })
        })
    };
    let unc = "chr7\t100\tunc\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/1:9:9,0:0.2\n";
    let counted = "chr7\t200\tcounted\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/1:20:10,10:0.5\n";
    let stated = "chr7\t300\tstated\tA\tT\t.\tPASS\t.\tGT:DP:AD:AF\t0/1:9:.:0.5\n";
    let vcf = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n{unc}{counted}{stated}"
    );
    let filter = "gene = EGFR and clinvar = Pathogenic and allele_fraction >= 0.1";
    let plain = pipe(
        reply,
        &vcf,
        &[
            "--json",
            "vcf",
            "-",
            "--fields",
            "clinvar.records.variant_id",
            "--filter",
            filter,
        ],
    )
    .0;
    assert_eq!(ids(&plain), ["counted", "stated"]);
    assert_eq!(
        summary(&plain)["share_not_counted"],
        json!({"maybe": 1, "samples": ["S"]})
    );
    assert_eq!(
        summary(&plain)["share_from_the_caller"],
        json!({"alleles": 1, "samples": ["S"]})
    );
    let switched = pipe(
        reply,
        &vcf,
        &[
            "--json",
            "vcf",
            "-",
            "--fields",
            "clinvar.records.variant_id",
            "--filter",
            filter,
            "--left-out-by-share",
        ],
    )
    .0;
    assert_eq!(ids(&switched), ["unc"]);
    assert_eq!(summary(&switched)["alleles_matched"], 1);
    assert_eq!(summary(&switched)["alleles_unknown"], 0);
}

/// Switching on omits plain-filter diagnostics (`genes_not_found`, `clinvar_near_miss`) for rows
/// skipped or ruled out, and marks each transcript line independently.
#[test]
fn left_out_by_share_omits_plain_diagnostics_and_marks_each_transcript() {
    let run = |rows: &[&str], args: &[&str]| {
        let fields = ["vcf", "-", "--fields", "clinvar"];
        let args = [&args[..1], &fields, &args[1..], &NAMES].concat();
        pipe(lookups::service, &pair(rows), &args).0
    };
    let tp53_counted =
        "chr17\t7673776\tcounted_tp53\tG\tC\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0\t0/1:10,10:0.5\n";
    let other = "chr7\t100\tother\tT\tTA\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0.044\t0/1:10,0:0.167\n";
    let none_in_tp53 = run(
        &[tp53_counted, other],
        &[
            "--json",
            "--filter",
            "gene = TP53 and allele_fraction >= 0.1",
            "--left-out-by-share",
        ],
    );
    assert!(ids(&none_in_tp53).is_empty());
    assert!(
        summary(&none_in_tp53)["genes_not_found"].is_null(),
        "{}",
        summary(&none_in_tp53)
    );

    let braf = "chr7\t140753336\tbraf\tA\tT\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0\t0/1:10,0:0.167\n";
    let near = run(
        &[braf],
        &[
            "--json",
            "--filter",
            r#"clinvar = "Pathogenic" and allele_fraction < 0.1"#,
            "--left-out-by-share",
        ],
    );
    assert!(ids(&near).is_empty());
    assert!(
        summary(&near)["clinvar_near_miss"].is_null(),
        "{}",
        summary(&near)
    );

    // On an allele with two genes, each table line marks whether that transcript was left out.
    let two_genes = "chr2\t1\ttwo_genes\tG\tT\t.\tPASS\t.\tGT:AD:AF\t0/0:20,0:0\t0/1:10,0:0.167\n";
    let tsv = pipe(
        lookups::service,
        &pair(&[two_genes]),
        &[
            &[
                "--tsv",
                "vcf",
                "-",
                "--filter",
                "gene = LEFT and allele_fraction >= 0.1",
                "--left-out-by-share",
                "--columns",
                "id,gene,matched",
            ],
            &NAMES[..],
        ]
        .concat(),
    )
    .0;
    assert_eq!(tsv.status.code(), Some(0));
    let lines: Vec<&str> = std::str::from_utf8(&tsv.stdout)
        .unwrap()
        .lines()
        .skip(1)
        .collect();
    assert_eq!(lines, ["two_genes\tLEFT\tyes", "two_genes\tRIGHT\tno"]);
}

/// A lookup decides about the rows that a condition in an `or` leaves open. Only those that it leaves
/// out are counted, and `--left-out-by-share` lists exactly those.
#[test]
fn a_lookup_beside_the_share_decides_what_was_left_out() {
    let row = |id: &str, place: &str, depth: &str| {
        format!(
            "{place}\t{id}\tG\tC\t.\tPASS\t.\tGT:DP:AD:AF\t0/0:60:60,0:0\t0/1:{depth}:9,0:0.2\n"
        )
    };
    let known = row("known", "chr17\t7673776", "9");
    let (deep, shallow) = (
        row("deep", "chr7\t100", "30"),
        row("shallow", "chr7\t200", "9"),
    );
    let run = |rows: &[&str], args: &[&str]| {
        let fields = ["vcf", "-", "--fields", "clinvar.records.variant_id"];
        let args = [&args[..1], &fields, &args[1..], &NAMES].concat();
        pipe(lookups::service, &pair(rows), &args).0
    };
    let filter = "clinvar = \"Pathogenic\" or allele_fraction >= 0.1 or depth >= 20";
    let out = run(&[&known, &deep, &shallow], &["--json", "--filter", filter]);
    assert_eq!(ids(&out), ["known", "deep"]);
    let said = &summary(&out)["share_not_counted"];
    assert_eq!(*said, json!({"alleles": 1, "samples": ["TUMOR"]}));
    let out = run(&[&known, &deep, &shallow], &["-q", "--filter", filter]);
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(
        text.contains("the filter left it out. Add --left-out-by-share to see it."),
        "{text}"
    );
    let listed = run(
        &[&known, &deep, &shallow],
        &["--json", "--filter", filter, "--left-out-by-share"],
    );
    assert_eq!(ids(&listed), ["shallow"]);
    assert_eq!(summary(&listed)["alleles_matched"], 1);
    // The lookup would have left it out anyway.
    let gene = "clinvar = \"Pathogenic\" and (allele_fraction >= 0.1 or gene = BRCA1)";
    let out = run(&[&shallow], &["--json", "--filter", gene]);
    assert!(summary(&out)["share_not_counted"].is_null());
    let listed = run(
        &[&shallow],
        &["--json", "--filter", gene, "--left-out-by-share"],
    );
    assert!(ids(&listed).is_empty());

    // Nobody knows about the deletion, and it is kept with `--keep-unknown` (and unknown without).
    let unknown = shallow.replace("\tG\tC\t", "\tG\t<DEL>\t");
    let keeps = ["--json", "--keep-unknown", "--filter", filter];
    let out = run(&[&unknown], &keeps);
    assert_eq!(ids(&out), ["shallow"]);
    assert!(summary(&out)["share_not_counted"].is_null());
    let listed = run(
        &[&unknown],
        &["--json", "--filter", filter, "--left-out-by-share"],
    );
    assert!(ids(&listed).is_empty());
}

const WITHOUT_READ: &str = "The caller found and passed 1 allele, but the file counts no read for it in TUMOR, so allele_fraction is 0 and the filter left it out. Add --left-out-by-share to see it.";

#[test]
fn every_summary_and_a_page_name_what_was_left_out() {
    let vcf = pair(&[LONG, FOUND]);
    let said = |form: &[&str], filter: &str| {
        let args = [
            form,
            &["vcf", "-", "--no-lookup", "--filter", filter],
            &NAMES,
        ]
        .concat();
        String::from_utf8(pipe(service, &vcf, &args).0.stderr).unwrap()
    };
    assert!(said(&["--format", "text"], BY_SHARE).contains(WITHOUT_READ));
    // A script that asks for quiet hears of it too.
    assert_eq!(said(&["-q"], BY_SHARE), format!("{WITHOUT_READ}\n"));
    let quiet: Json = serde_json::from_str(&said(&["-q", "--json"], BY_SHARE)).unwrap();
    let one = json!({"alleles": 1, "samples": ["TUMOR"]});
    assert_eq!(quiet, json!({"share_not_counted": one}));
    assert_eq!(said(&["-q"], "pass and caller_fraction >= 0.1"), "");

    // The share is on screen in both, and only the first filter asks for it.
    for (filter, wanted) in [(BY_SHARE, one), ("depth >= 1", Json::Null)] {
        let asked = json!({"filter": filter, "roles": {"tumor": "TUMOR", "normal": "NORMAL"},
            "columns": ["id", "allele_fraction", "normal.allele_fraction"]});
        let mut page = Page::open(&service, &vcf, &asked).unwrap();
        let progress = page.progress();
        assert_eq!(progress["summary"]["share_not_counted"], wanted);
        let notes = progress["notes"].as_array().unwrap();
        assert_eq!(notes.contains(&json!(WITHOUT_READ)), !wanted.is_null());
    }

    // Switching leftOutByShare on, off and on again returns the left-out row and never re-reads.
    let base = json!({"filter": BY_SHARE, "roles": {"tumor": "TUMOR", "normal": "NORMAL"},
        "columns": ["id", "allele_fraction"]});
    let switched = json!({"filter": BY_SHARE, "leftOutByShare": true,
        "roles": {"tumor": "TUMOR", "normal": "NORMAL"},
        "columns": ["id", "allele_fraction"]});
    let mut page = Page::open(&service, &vcf, &base).unwrap();
    assert_eq!(page.progress()["results"], 1);
    page.ask(&json!({"do": "ask", "ask": switched})).unwrap();
    page.work().unwrap();
    assert_eq!(page.progress()["results"], 1);
    assert!(page.progress()["summary"]["share_not_counted"].is_null());
    assert_eq!(page.cells(), [json!(["long", "0"])]);
    // With leftOutByShare on, choices keeps the whole filter instead of omitting its own field.
    let choices = page
        .wait(&json!({"do": "choices", "field": "allele_fraction"}))
        .unwrap();
    assert_eq!(choices["scope"], "filter");
    assert_eq!(choices["range"], json!({"from": 0.0, "to": 0.0}));
    page.ask(&json!({"do": "ask", "ask": base})).unwrap();
    page.work().unwrap();
    assert_eq!(page.cells(), [json!(["found", "0.25"])]);
    page.ask(&json!({"do": "ask", "ask": switched})).unwrap();
    page.work().unwrap();
    assert_eq!(page.cells(), [json!(["long", "0"])]);
}

#[test]
fn caller_somatic_requires_exact_program_names() {
    let pair = file(&[[".", "A", "C", "SQ", "9.8", "40.1"]]);
    for header in [
        "##DRAGENVersion=<ID=otherdragen>",
        "##source=DRAGEN",
        "##DRAGENVersion=<ID=dragen>\n##source=OtherSelectVariants",
    ] {
        let sq = r#"##FORMAT=<ID=SQ,Number=1,Type=Float,Description="Somatic quality">"#;
        let vcf = pair.replace("#CHROM", &format!("{header}\n{sq}\n#CHROM"));
        assert_eq!(table(&vcf, "position,caller_somatic"), ["100 "], "{header}");
    }
}

#[test]
fn caller_somatic_agrees_with_each_program_on_each_allele() {
    let files = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/files");
    let questions: Json =
        serde_json::from_slice(&std::fs::read(files.join("questions.json")).unwrap()).unwrap();
    for case in questions["menuAnswers"].as_array().unwrap() {
        let Some(calls) = case["calls"].as_array() else {
            continue;
        };
        let name = case["file"].as_str().unwrap();
        let vcf = std::fs::read_to_string(files.join(name)).unwrap();
        let file = hgvs_sh::Vcf::open(files.join(name)).unwrap();
        let tests = [
            ("caller_somatic", "true"),
            ("not caller_somatic", "false"),
            ("caller_somatic = missing", ""),
        ];
        for ((test, cell), expected) in tests.into_iter().zip(calls) {
            let args = [
                "vcf",
                "-",
                "--no-lookup",
                "--tsv",
                "--filter",
                test,
                "--columns",
                "position,alt,caller_somatic",
            ];
            let (out, requests) = pipe(service, &vcf, &args);
            let report = summary(&out);
            assert_eq!(out.status.code(), Some(0), "{name} {test}: {report}");
            assert!(requests.is_empty());
            let mut want = String::from("position\talt\tcaller_somatic\n");
            for change in expected.as_array().unwrap() {
                let pair = change.as_str().unwrap().replace(' ', "\t");
                want.push_str(&format!("{pair}\t{cell}\n"));
            }
            assert_eq!(
                String::from_utf8(out.stdout).unwrap(),
                want,
                "{name} {test}"
            );
            let indexed = file
                .rows()
                .filter(test)
                .columns(["position", "alt", "caller_somatic"])
                .collect()
                .unwrap();
            let actual = indexed
                .iter()
                .flat_map(|row| &row.lines)
                .collect::<Vec<_>>();
            let ask = json!({"filter": test, "columns": ["position", "alt", "caller_somatic"]});
            let mut page = Page::open(&service, &vcf, &ask).unwrap();
            let rows: Vec<_> = want
                .lines()
                .skip(1)
                .map(|line| json!(line.split('\t').collect::<Vec<_>>()))
                .collect();
            assert_eq!(json!(actual), json!(rows), "{name} {test}");
            assert_eq!(page.cells(), rows, "{name} {test}");
            assert_eq!(
                page.progress()["summary"]["caller_somatic"],
                report["caller_somatic"]
            );
            let reason = report["caller_somatic"].as_str().unwrap();
            assert!(
                reason.contains(case["reason"].as_str().unwrap()),
                "{name}: {reason}"
            );
        }
    }
}

#[test]
fn caller_somatic_requires_mutect2_filtering_even_after_variant_filtration() {
    // Made-up pair with shortened header lines from cfdna/cfdna-unfiltered.vcf,
    // mito/unfiltered.vcf and mito/filtered.vcf.
    // https://github.com/broadinstitute/gatk/tree/322bbd1303c9f205e184740cd0416619d2c77e2b/src/test/resources/org/broadinstitute/hellbender/tools/mutect
    let warning = "##filtering_status=Warning: unfiltered Mutect 2 calls.";
    let mito = "##filtering_status=Warning: unfiltered Mutect2 calls.";
    let filtered = "##filtering_status=These calls have been filtered by FilterMutectCalls";
    let caller = "##source=Mutect2";
    let later = "##source=VariantFiltration";
    let own = "##source=FilterMutectCalls";
    let raw = format!("{caller}\n{warning}");
    let passed = format!("{own}\n{caller}\n{filtered}");
    let pair = file(&[[".", "A", "C", "GT", "0/0", "0/1"]]);
    for (header, filter, cell) in [
        (format!("{raw}\n{later}"), "PASS", ""),
        (raw.clone(), ".", ""),
        (passed.clone(), "PASS", "true"),
        (format!("{passed}\n{later}"), "PASS", "true"),
        (format!("{later}\n{mito}\n{caller}"), "PASS", ""),
        (format!("{raw}\n{later}"), "LowQual", ""),
        (format!("{warning}\n{passed}"), "PASS", ""),
        (format!("{own}\n{caller}\n{later}"), "PASS", "true"),
        (format!("{caller}\n{later}"), "PASS", "true"),
        // GATK's tests also include a warning without a source and one after a merge.
        // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/test/resources/org/broadinstitute/hellbender/tools/mutect/expected.testExposureOfSmithWatermanParameters.M2.gatk4.vcf
        // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/test/resources/org/broadinstitute/hellbender/tools/walkers/GenotypeGVCFs/combined.MT.g.vcf
        (warning.into(), ".", ""),
        (format!("{raw}\n##source=CombineGVCFs"), ".", ""),
    ] {
        let vcf = pair.replace("PASS", filter).replace(
            "#CHROM",
            &format!("##tumor_sample=TUMOR\n##normal_sample=NORMAL\n{header}\n#CHROM"),
        );
        let args = [
            "vcf",
            "-",
            "--no-lookup",
            "--tsv",
            "--columns",
            "position,caller_somatic",
        ];
        let (out, _) = pipe(service, &vcf, &args);
        let report = summary(&out);
        assert_eq!(out.status.code(), Some(0), "{report}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("position\tcaller_somatic\n100\t{cell}\n"),
            "{header} {filter}"
        );
        if cell.is_empty() {
            assert_eq!(
                report["caller_somatic"],
                "caller_somatic is missing because Mutect2 reports unfiltered calls, so run FilterMutectCalls."
            );
        }
    }
}

#[test]
fn caller_somatic_recognizes_mutect2_from_its_filter_after_a_header_merge() {
    // Made-up pair with header lines from the selected GATK example.
    // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/test/resources/org/broadinstitute/hellbender/tools/mutect/dream/vcfs/sample_4.false_positives.vcf
    let source = "##source=FilterMutectCalls";
    let status = "##filtering_status=These calls have been filtered by FilterMutectCalls to label false positives with a list of failed filters and true positives with PASS.";
    let pair = file(&[[".", "A", "C", "GT", "0/0", "0/1"]]).replace("PASS\t.", "PASS\tSOMATIC");
    let strelka =
        "##source=strelka\n##INFO=<ID=SOMATIC,Number=0,Type=Flag,Description=\"Somatic mutation\">";
    for (header, expected) in [
        (format!("{source}\n##source=SelectVariants"), "100 true"),
        (
            format!("{status}\n##source=LeftAlignAndTrimVariants"),
            "100 true",
        ),
        (format!("{source}\n{status}"), "100 true"),
        (format!("{source}\n{strelka}"), "100 "),
        (format!("{strelka}\n{status}"), "100 "),
        (format!("{status} extra"), "100 "),
        ("##MutectVersion=2.1".into(), "100 "),
    ] {
        let vcf = pair.replace(
            "#CHROM",
            &format!("##tumor_sample=TUMOR\n##normal_sample=NORMAL\n{header}\n#CHROM"),
        );
        assert_eq!(
            table(&vcf, "position,caller_somatic"),
            [expected],
            "{header}"
        );
    }
}

#[test]
fn caller_somatic_keeps_gatk3_calls_with_a_mutect2_warning() {
    let vcf = include_str!("../../../../conformance/files/caller-gatk3.vcf").replace(
        "#CHROM",
        "##filtering_status=Warning: unfiltered Mutect 2 calls.\n#CHROM",
    );
    assert_eq!(
        table(&vcf, "position,caller_somatic"),
        ["10 true", "20 false"]
    );
}

#[test]
fn caller_somatic_keeps_strelka2_calls_with_a_mutect2_warning() {
    let pair = file(&[[".", "A", "C", "GT", "0/0", "0/1"]]);
    let vcf = pair.replace("PASS\t.", "PASS\tSOMATIC").replace(
        "#CHROM",
        "##source=strelka\n##INFO=<ID=SOMATIC,Number=0,Type=Flag,Description=\"Somatic mutation\">\n##filtering_status=Warning: unfiltered Mutect 2 calls.\n#CHROM",
    );
    assert_eq!(table(&vcf, "position,caller_somatic"), ["100 true"]);
}
