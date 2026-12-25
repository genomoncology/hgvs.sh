//! Who is who in a file: a child with its parents, or a tumor with its normal.

use super::in_a_page::{Page, agrees, fault};
use super::{HEADER, ids, pipe, rows, service, summary};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Output;
use std::sync::atomic::{AtomicUsize, Ordering};

const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT";
const PED: &str = "FAM\tKID\tDAD\tMUM\t2\t2\nFAM\tDAD\t0\t0\t1\t1\nFAM\tMUM\t0\t0\t2\t1\n";

/// An ID, then the values of KID, DAD and MUM: genotype, depth, quality and reads.
const FAMILY: &[(&str, &str, [&str; 3])] = &[
    (
        "new",
        "A",
        ["0/1:30:99:15,15", "0/0:34:99:34,0", "0/0:28:80:28,0"],
    ),
    (
        "dads",
        "A",
        ["0/1:31:99:15,16", "0/1:33:99:16,17", "0/0:29:80:29,0"],
    ),
    (
        "unread",
        "A",
        ["0/1:32:99:16,16", "./.:.:.:.", "0/0:28:80:28,0"],
    ),
    (
        "shallow",
        "A",
        ["0/1:33:99:17,16", "0/0:4:9:4,0", "0/0:28:80:28,0"],
    ),
    (
        "both",
        "A",
        ["1/1:34:99:0,34", "0/1:20:99:10,10", "0/1:28:80:14,14"],
    ),
    (
        "two",
        "A,C",
        [
            "1/2:30:99:1,14,15",
            "0/1:30:99:15,15,0",
            "0/2:30:99:14,0,16",
        ],
    ),
];

/// The same for the tumor and the normal. The caller writes 0/0 for every normal.
const PAIR: &[(&str, &str, [&str; 2])] = &[
    ("clean", "A", ["0/1:80:.:60,20", "0/0:40:.:40,0"]),
    ("inherited", "A", ["0/1:80:.:40,40", "0/0:71:.:62,9"]),
    ("few", "A", ["0/1:80:.:77,3", "0/0:40:.:40,0"]),
];

/// A file with the samples in the order of their `names`. Each name says whose values it gets.
fn file<const N: usize>(
    lines: &str,
    rows: &[(&str, &str, [&str; N])],
    names: &[(&str, usize)],
) -> String {
    let mut vcf = format!("{HEADER}{lines}{COLUMNS}");
    for (name, _) in names {
        vcf += &format!("\t{name}");
    }
    for (place, (id, alt, values)) in rows.iter().enumerate() {
        vcf += &format!(
            "\nchr2\t{}\t{id}\tG\t{alt}\t50\tPASS\t.\tGT:DP:GQ:AD",
            100 + place
        );
        for (_, whose) in names {
            vcf += &format!("\t{}", values[*whose]);
        }
    }
    vcf + "\n"
}

#[test]
fn no_reads_leave_only_that_person_uncalled() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\tT\tN
chr2\t1\thom\tG\tA\t50\tPASS\tDP=20\tGT:DP\t1/1:0\t0/0:20
chr2\t2\ttwo\tG\tA,C\t50\tPASS\t.\tGT:AD\t1/2:0,0,0\t0/0:20,0,0
chr2\t3\tone\tG\tA\t50\tPASS\t.\tGT:DP\t1:1\t0/0:0
chr2\t4\tdot\tG\tA\t50\tPASS\t.\tGT:DP\t1/1:.\t0/0:.
chr2\t5\tpanel\tG\tA\t50\tPASS\tDP=0\tGT\t1|1\t0|0\n"
    );
    let args = |line| ["--tumor", "T", "--normal", "N", "--filter", line];
    let hom = args("genotype = hom");
    assert_eq!(found(&vcf, &hom), ["one", "dot", "panel"]);
    let counts = summary(&ask(&vcf, &hom));
    assert_eq!(counts["rows_unknown"], 2);
    assert_eq!(counts["alleles_unknown"], 3);
    assert_eq!(
        found(&vcf, &args("tumor.genotype = missing")),
        ["hom", "two"]
    );
    assert_eq!(found(&vcf, &args("normal.genotype = missing")), ["one"]);
    assert_eq!(
        found(&vcf, &args("normal.genotype = ref")),
        ["hom", "two", "dot", "panel"]
    );
}

#[test]
fn when_the_file_says_there_are_no_reads() {
    let mut vcf = format!("{HEADER}{COLUMNS}\tS\n");
    let mut missing = Vec::new();
    let mut called = Vec::new();
    // Each column asks whether GT is unknown, in order of DP absent, dot, zero, positive.
    for (ad, unknown) in [
        ("", [false, false, true, false]),
        (".", [false, false, true, false]),
        ("0,0", [true, false, true, false]),
        ("0,.", [false, false, true, false]),
        (".,3", [false, false, false, false]),
        ("10,.", [false, false, false, false]),
        ("10,0", [false, false, false, false]),
    ] {
        for (dp, unread) in ["", ".", "0", "5"].into_iter().zip(unknown) {
            let mut keys = vec!["GT"];
            let mut values = vec!["0/1"];
            for (key, value) in [("DP", dp), ("AD", ad)] {
                if !value.is_empty() {
                    keys.push(key);
                    values.push(value);
                }
            }
            let id = format!("dp{dp}-ad{}", ad.replace(',', "_"));
            vcf += &format!(
                "chr2\t100\t{id}\tG\tA\t50\tPASS\t.\t{}\t{}\n",
                keys.join(":"),
                values.join(":")
            );
            if unread {
                missing.push(id);
            } else {
                called.push(id);
            }
        }
    }
    assert_eq!(found(&vcf, &["--filter", "genotype = missing"]), missing);
    let het = ["--filter", "genotype = het"];
    assert_eq!(found(&vcf, &het), called);
    assert_eq!(summary(&ask(&vcf, &het))["rows_unknown"], 5);
}

#[test]
fn a_partial_count_keeps_the_call_without_filling_in_a_share_or_depth() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\tS
chr2\t1\talt\tG\tA\t50\tPASS\t.\tGT:DP:AD\t0/1:0:.,3
chr2\t2\tref\tG\tA\t50\tPASS\t.\tGT:DP:AD\t0/1:0:10,.
chr2\t3\tother\tG\tA,C\t50\tPASS\t.\tGT:DP:AD\t0/1:0:.,0,3
chr2\t4\tomitted\tG\tA\t50\tPASS\t.\tGT:AD\t0/1:.,3\n"
    );
    let kept = |line| found(&vcf, &["--filter", line]);
    assert_eq!(
        kept("genotype = het and depth = 0 and allele_fraction = missing"),
        ["alt", "ref", "other"]
    );
    assert_eq!(
        kept("genotype = het and depth = missing and allele_fraction = missing"),
        ["omitted"]
    );
}

#[test]
fn zero_depth_can_still_have_reads() {
    let vcf = format!(
        "{HEADER}{COLUMNS}\tS
chr2\t1\tempty\tG\tA\t50\tPASS\t.\tGT:DP:AD\t0/1:0:0,0
chr2\t2\tno-ad\tG\tA\t50\tPASS\t.\tGT:DP:AF\t0/1:0:0.25
chr2\t3\tno-dp\tG\tA\t50\tPASS\t.\tGT:AD\t0/1:0,0
chr2\t4\treads\tG\tA\t50\tPASS\t.\tGT:DP:AD\t0/1:0:10,0
chr2\t5\tdot\tG\tA\t50\tPASS\t.\tGT:DP:AD\t0/1:.:0,0
chr2\t6\tother\tG\tA,C\t50\tPASS\t.\tGT:DP:AD\t0|1:0:0,0,3\n"
    );
    let kept = |line| found(&vcf, &["--filter", line]);
    assert_eq!(kept("genotype = het"), ["reads", "dot", "other"]);
    assert_eq!(kept("genotype = missing"), ["empty", "no-ad", "no-dp"]);
    assert_eq!(kept("depth = 0 and genotype = ref"), ["other"]);
    let counts = summary(&ask(&vcf, &["--filter", "genotype = het"]));
    assert_eq!(counts["rows_unknown"], 3);
    assert_eq!(counts["alleles_unknown"], 3);
}

/// Every order of three columns.
fn orders<T: Copy>([a, b, c]: [T; 3]) -> [[T; 3]; 6] {
    [
        [a, b, c],
        [a, c, b],
        [b, a, c],
        [b, c, a],
        [c, a, b],
        [c, b, a],
    ]
}

const KIN: [(&str, usize); 3] = [("KID", 0), ("DAD", 1), ("MUM", 2)];

/// A PED file on disk, for as long as a test needs it.
pub(super) struct PedFile(PathBuf);

impl PedFile {
    pub(super) fn new(text: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("hgvs-people-{}-{number}.ped", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, text).unwrap();
        Self(path)
    }

    pub(super) fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for PedFile {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.0));
    }
}

pub(super) fn ask(vcf: &str, args: &[&str]) -> Output {
    let shown = ["--json", "vcf", "-", "--no-lookup"];
    pipe(service, vcf, &[&shown[..], args].concat()).0
}

/// What the command finds, once a page has found the same.
pub(super) fn found(vcf: &str, args: &[&str]) -> Vec<String> {
    assert!(agrees(&service, vcf, args), "{args:?}");
    let out = ask(vcf, args);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(matches!(out.status.code(), Some(0)), "{args:?}: {said}");
    ids(&out)
}

/// Why the command stops, once a page has the same as data: a code for each message about people,
/// and every name in it.
pub(super) fn refused(vcf: &str, args: &[&str]) -> String {
    let out = ask(vcf, args);
    assert_eq!(out.status.code(), Some(2), "{args:?}");
    assert!(out.stdout.is_empty(), "{args:?}");
    let error = &summary(&out)["error"];
    assert_eq!(error["code"], "usage", "{args:?}");
    let message = error["message"].as_str().unwrap();
    let fault = fault(&service, vcf, args).unwrap();
    assert_eq!(fault["message"], message, "{args:?}");
    let why = &fault["why"];
    assert!(why["code"].is_string(), "{message}: {fault}");
    let words = message.split([' ', ',', '.']);
    let named = words.filter_map(|word| word.strip_prefix('\'')?.strip_suffix('\''));
    for name in named {
        let facts = why.to_string();
        assert!(facts.contains(&format!("\"{name}\"")), "{name} in {facts}");
    }
    message.to_owned()
}

fn person(role: &str, sample: &str, source: &str) -> Value {
    json!({"role": role, "sample": sample, "source": source})
}

const NEW: &str =
    "genotype = het and father.genotype = ref and father.gq >= 20 and mother.genotype = ref";

#[test]
fn a_family_is_who_somebody_says_it_is_in_any_order_of_columns() {
    let ped = PedFile::new(PED);
    let line = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n";
    let old_line = "##PEDIGREE=<Child=KID,Mother=MUM,Father=DAD>\n";
    let options = ["--child", "KID", "--father", "DAD", "--mother", "MUM"];
    let with_ped = ["--ped", ped.path()];
    for order in orders(KIN) {
        for (header, args, source, sex) in [
            ("", &options[..], "asked", None),
            ("", &with_ped[..], "ped", Some("female")),
            (line, &[][..], "header", None),
            (old_line, &[][..], "header", None),
        ] {
            let vcf = file(header, FAMILY, &order);
            let args = [&["--filter", NEW], args].concat();
            assert_eq!(found(&vcf, &args), ["new"], "{order:?} {args:?}");
            let mut child = person("child", "KID", source);
            if let Some(sex) = sex {
                child["sex"] = json!(sex);
            }
            let wanted = json!([
                child,
                person("father", "DAD", source),
                person("mother", "MUM", source)
            ]);
            assert_eq!(summary(&ask(&vcf, &args))["people"], wanted, "{args:?}");
        }
    }
}

#[test]
fn a_tumor_and_its_normal_are_who_somebody_says_whatever_their_names() {
    // The names say the opposite of what is true.
    let names = [("NORMAL", 0), ("TUMOR", 1)];
    let line = "##tumor_sample=NORMAL\n##normal_sample=TUMOR\n";
    let filter = "alt_reads >= 10 and normal.alt_reads = 0 and normal.depth >= 20";
    let options = ["--tumor", "NORMAL", "--normal", "TUMOR"];
    for order in [names, [names[1], names[0]]] {
        for (header, args, source) in [("", &options[..], "asked"), (line, &[][..], "header")] {
            let vcf = file(header, PAIR, &order);
            let args = [&["--filter", filter], args].concat();
            assert_eq!(found(&vcf, &args), ["clean"], "{order:?} {args:?}");
            let wanted = json!([
                person("tumor", "NORMAL", source),
                person("normal", "TUMOR", source)
            ]);
            assert_eq!(summary(&ask(&vcf, &args))["people"], wanted);
        }
    }
}

#[test]
fn nobody_is_guessed_from_an_order_or_a_name() {
    let family = file("", FAMILY, &[("CHILD", 0), ("FATHER", 1), ("MOTHER", 2)]);
    let here = "This file has 3 samples: CHILD, FATHER, MOTHER.";
    for (filter, args, message) in [
        (
            "father.genotype = ref",
            &[][..],
            "Nothing says who the father is. Add --child NAME and --father NAME, or --ped FILE.",
        ),
        (
            "child.genotype = het",
            &[][..],
            "Nothing says who the child is. Add --child NAME, or --ped FILE.",
        ),
        (
            "father.genotype = ref and mother.genotype = ref",
            &["--child", "CHILD", "--father", "FATHER"][..],
            "Nothing says who the mother is. Add --mother NAME.",
        ),
    ] {
        let args = [&["--filter", filter], args].concat();
        assert_eq!(refused(&family, &args), format!("{message} {here}"));
    }
    let pair = file("", PAIR, &[("TUMOR", 0), ("NORMAL", 1)]);
    let here = "This file has 2 samples: TUMOR, NORMAL.";
    for (filter, args, message) in [
        (
            "tumor.depth > 1",
            &[][..],
            "Nothing says who the tumor is. Add --tumor NAME.",
        ),
        (
            "normal.depth > 1",
            &[][..],
            "Nothing says who the normal is. Add --tumor NAME and --normal NAME.",
        ),
        (
            "depth > 1 and normal.depth > 1",
            &["--tumor", "TUMOR"][..],
            "Nothing says who the normal is. Add --normal NAME.",
        ),
    ] {
        let args = [&["--filter", filter], args].concat();
        assert_eq!(refused(&pair, &args), format!("{message} {here}"));
    }
    assert_eq!(
        refused(&pair, &["--filter", "depth > 1"]),
        "This file has 2 samples: TUMOR, NORMAL. The filter reads one sample's values, so add --sample NAME."
    );
}

#[test]
fn a_header_that_leaves_it_open_is_no_answer() {
    let trio = |lines: &str| file(lines, FAMILY, &KIN);
    let here = "This file has 3 samples: KID, DAD, MUM.";
    for (lines, filter, message) in [
        (
            "##PEDIGREE=<ID=KID,Original=DAD>\n",
            "tumor.depth > 1",
            "Nothing says who the tumor is. Add --tumor NAME.",
        ),
        (
            "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n##PEDIGREE=<ID=MUM,Father=DAD>\n",
            "father.depth > 1",
            "The file's header names 2 children who are in this file: KID, MUM. Add --child NAME and --father NAME, or --ped FILE.",
        ),
        (
            "##tumor_sample=KID\n##tumor_sample=DAD\n##normal_sample=MUM\n",
            "tumor.depth > 1",
            "The file's header names 2 tumors: KID, DAD. Add --tumor NAME.",
        ),
        (
            "##tumor_sample=T1\n",
            "tumor.depth > 1",
            "The file's header names 'T1' as the tumor, and no sample has that name. Add --tumor NAME.",
        ),
    ] {
        let args = ["--filter", filter];
        assert_eq!(refused(&trio(lines), &args), format!("{message} {here}"));
    }
    // With two children in it, the one that a person names has the parents of its own line.
    let two = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n##PEDIGREE=<ID=MUM,Father=DAD>\n";
    let args = ["--filter", NEW, "--child", "KID"];
    assert_eq!(found(&trio(two), &args), ["new"]);
    let people = summary(&ask(&trio(two), &args))["people"].clone();
    assert_eq!(people[0], person("child", "KID", "asked"));
    assert_eq!(people[1], person("father", "DAD", "header"));
}

#[test]
fn two_that_disagree_are_both_shown() {
    let trio = |lines: &str| file(lines, FAMILY, &KIN);
    let line = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n";
    let ped = |text: &str| PedFile::new(text);
    let (right, swapped) = (
        ped(PED),
        ped(&PED.replace("KID\tDAD\tMUM", "KID\tMUM\tDAD")),
    );
    let one = ped("FAM KID DAD 0 0 2\n");
    let (boy, uncle) = (
        ped(&PED.replace("MUM\t2\t2", "MUM\t1\t2")),
        ped(&PED.replace("KID\tDAD", "KID\tUNCLE")),
    );
    for (lines, args, message) in [
        (
            line,
            &["--child", "KID", "--father", "MUM"][..],
            "The father of 'KID' is 'MUM' by --father and 'DAD' by the file's header. Correct one of them.",
        ),
        (
            "",
            &["--child", "KID", "--father", "DAD", "--ped", uncle.path()],
            "The father of 'KID' is 'DAD' by --father and 'UNCLE' by the PED file. Correct one of them.",
        ),
        (
            line,
            &["--ped", uncle.path()],
            "The father of 'KID' is 'UNCLE' by the PED file and 'DAD' by the file's header. Correct one of them.",
        ),
        (
            "",
            &["--ped", swapped.path()],
            "'MUM' is the father by the PED file and female by the PED file. Correct one of them.",
        ),
        (
            "",
            &["--child", "DAD", "--father", "KID", "--ped", right.path()],
            "'DAD' is the child by --child and the father of 'KID' by the PED file. Correct one of them.",
        ),
        (
            line,
            &["--child", "DAD"],
            "'DAD' is the child by --child and the father of 'KID' by the file's header. Correct one of them.",
        ),
        (
            "",
            &["--father", "KID", "--ped", right.path()],
            "'KID' is the father by --father and the child by the PED file. Correct one of them.",
        ),
        (
            line,
            &["--mother", "KID"],
            "'KID' is the mother by --mother and the child by the file's header. Correct one of them.",
        ),
        (
            "",
            &["--mother", "DAD", "--ped", one.path()],
            "'DAD' is the mother by --mother and the father by the PED file. Correct one of them.",
        ),
        (
            "##PEDIGREE=<ID=KID,Father=DAD>\n##PEDIGREE=<ID=DAD,Mother=MUM>\n",
            &["--child", "DAD", "--father", "KID"],
            "'KID' is the father by --father and a child of 'DAD' by the file's header. Correct one of them.",
        ),
        (
            "",
            &["--ped", boy.path(), "--sex", "female"],
            "'KID' is female by --sex and male by the PED file. Correct one of them.",
        ),
        (
            "##tumor_sample=KID\n",
            &["--normal", "KID"],
            "'KID' is the normal by --normal and the tumor by the file's header. Correct one of them.",
        ),
        (
            "##tumor_sample=KID\n##normal_sample=DAD\n",
            &["--tumor", "DAD", "--normal", "KID"],
            "'DAD' is the tumor by --tumor and the normal by the file's header. Correct one of them.",
        ),
        (
            "",
            &["--child", "KID", "--father", "KID"],
            "'KID' is both the child and the father. Each needs a sample of its own.",
        ),
        (
            "",
            &["--child", "KID", "--father", "DAN"],
            "This file has no sample 'DAN'. It has KID, DAD, MUM.",
        ),
        (
            "",
            &["--sex", "male"],
            "The sex is the child's, and nothing says who the child is. Add --child NAME, or --ped FILE.",
        ),
    ] {
        let args = [&["--filter", "genotype = het"], args].concat();
        assert_eq!(refused(&trio(lines), &args), message, "{args:?}");
    }
}

#[test]
fn a_ped_file_reads_as_other_tools_read_it() {
    let vcf = file("", FAMILY, &KIN);
    let with = |text: &str, filter: &str| {
        let ped = PedFile::new(text);
        let args = ["--filter", filter, "--ped", ped.path()];
        let out = ask(&vcf, &args);
        match out.status.code() {
            Some(0) => Ok((ids(&out), summary(&out)["people"].clone())),
            _ => Err(refused(&vcf, &args)),
        }
    };
    for text in [
        PED.replace('\t', "  "),
        PED.replace('\n', "\r\n"),
        format!("\u{feff}#family person father mother sex state\n\n{PED}"),
        PED.replace("\t2\t2\n", "\tf\t2\n"),
        PED.replace("\t2\t2\n", "\tFemale\t2\n"),
        // Somebody else's family is wrong, and nobody asks about it.
        format!("{PED}F2 SIS UNCLE UNCLE 2 1\nF2 BRO MUM DAD 1 1\n"),
        // A family without a name.
        PED.replace("FAM", ""),
        "\tKID\tDAD\tMUM\t2\t2\n".to_owned(),
        // Relatives who aren't in the file, and grandparents who aren't either.
        format!("{PED}FAM SIS DAD MUM 2 1\nFAM GRAN 0 0 2 1\n")
            .replace("DAD\t0\t0", "DAD\tGRANDAD\tGRAN"),
    ] {
        let (found, people) = with(&text, NEW).unwrap();
        assert_eq!(found, ["new"], "{text}");
        assert_eq!(people[0]["sex"], "female", "{text}");
    }
    // One parent is enough.
    let one = "FAM KID DAD 0 0 2\n";
    let (found, people) = with(one, "genotype = het and father.genotype = ref").unwrap();
    assert_eq!(found, ["new", "shallow", "two"]);
    assert_eq!(
        people,
        json!([
            person("child", "KID", "ped"),
            person("father", "DAD", "ped")
        ])
    );
    let here = "This file has 3 samples: KID, DAD, MUM.";
    for (text, message) in [
        (
            one,
            format!("The PED file names no mother for 'KID'. Add --mother NAME. {here}"),
        ),
        (
            "FAM KID DAD AUNT 0 2\n",
            format!(
                "The PED file names 'AUNT' as the mother, and no sample has that name. Add --mother NAME. {here}"
            ),
        ),
        (
            "FAM KID DAD MUM 0 2\nFAM MUM DAD 0 2 2\n",
            format!(
                "The PED file names 2 children who are in this file: KID, MUM. Add --child NAME and --mother NAME, or --ped FILE. {here}"
            ),
        ),
        (
            "FAM A B C 0 2\n",
            "The PED file names none of this file's samples: KID, DAD, MUM.".to_owned(),
        ),
        ("# nothing\n", "The PED file names nobody.".to_owned()),
        (
            "FAM KID DAD DAD 2 2\n",
            "'DAD' is a father and a mother in the PED file. Correct one of them.".to_owned(),
        ),
        (
            "FAM KID DAD MUM 2 2\nFAM MUM GRAN DAD 2 1\n",
            "'DAD' is a father and a mother in the PED file. Correct one of them.".to_owned(),
        ),
        (
            "FAM KID DAD MUM 2 2\nFAM DAD 0 0 F 1\n",
            "'DAD' is the father by the PED file and female by the PED file. Correct one of them."
                .to_owned(),
        ),
        (
            "FAM KID DAD MUM 0 2\nFAM KID DAD\n",
            format!("Line 2 of the PED file has 3 columns. {SIX_COLUMNS}"),
        ),
        (
            "FAM KID DAD MUM 1 2\nFAM KID DAD MUM 2 2\n",
            "The PED file has several lines for 'KID', and they differ.".to_owned(),
        ),
    ] {
        assert_eq!(with(text, "mother.genotype = ref"), Err(message), "{text}");
    }
}

#[test]
fn each_person_has_values_of_their_own_and_a_missing_one_stays_unknown() {
    let vcf = file("", FAMILY, &KIN);
    let roles = ["--child", "KID", "--father", "DAD", "--mother", "MUM"];
    let kept = |filter: &str, more: &[&str]| {
        found(&vcf, &[&["--filter", filter], &roles[..], more].concat())
    };
    assert_eq!(kept("father.alt_reads = 0", &[]), ["new", "shallow", "two"]);
    assert_eq!(
        kept("mother.alt_reads >= 14 and alt_reads >= 15", &[]),
        ["both", "two"]
    );
    assert_eq!(kept("father.allele_fraction > 0.5", &[]), ["dads"]);
    // The father of `unread` has no reading, so nobody knows.
    assert_eq!(
        kept("not father.genotype = het", &[]),
        ["new", "shallow", "two"]
    );
    assert_eq!(
        kept("not father.genotype = het", &["--keep-unknown"]),
        ["new", "unread", "shallow", "two"]
    );
    assert_eq!(kept("father.genotype = missing", &[]), ["unread"]);
    // Without a name in front, a field is the child's, and `child.` says the same.
    assert_eq!(kept("genotype = hom", &[]), ["both"]);
    assert_eq!(kept("child.genotype = hom", &[]), ["both"]);
    // Two alleles of one row have readings of their own.
    let args = [
        &["--filter", "father.genotype = ref and genotype = het"],
        &roles[..],
    ]
    .concat();
    let rows = rows(&ask(&vcf, &args));
    let two = rows.iter().find(|row| row["id"] == "two").unwrap();
    assert_eq!(two["matched"], json!(["C"]));

    let columns = "id,genotype,father.genotype,father.alt_reads,mother.depth,mother.gq";
    let args = [&["--tsv", "vcf", "-", "--columns", columns], &roles[..]].concat();
    let (out, _) = pipe(service, &vcf, &args);
    let table = String::from_utf8(out.stdout).unwrap();
    let mut lines = table.lines();
    assert_eq!(lines.next().unwrap(), columns.replace(',', "\t"));
    assert_eq!(lines.nth(2).unwrap(), "unread\thet\t\t\t28\t80");
}

const SIX_COLUMNS: &str = "It needs six: family, person, father, mother, sex and affected. If the family is missing, put one in front, such as FAM. Only if the last is missing, add a 0 at the end.";

/// Without the family's column each cell would count for the one after it, and DAD would be the
/// child of MUM. Such a line has five.
#[test]
fn a_ped_file_without_families_gives_nobody_another_place() {
    let five = format!("Line 1 of the PED file has 5 columns. {SIX_COLUMNS}");
    let psam = "Line 1 of the PED file is the header of a PLINK 2 .psam file. Write a .fam with plink2 --psam FILE --make-just-fam. Or delete that line if the columns are family, person, father, mother, sex and affected, in this order.";
    let no_family = PED.replace("FAM\t", "");
    let numbers = [("1", 1), ("2", 2), ("3", 0)];
    for (names, text, message) in [
        (KIN, no_family.as_str(), &*five),
        (KIN, &no_family.replace('\t', " "), &five),
        (KIN, "KID DAD MUM 2 2\n", &five),
        (KIN, "KID\tDAD\tMUM\t2\t2\t\n", &five),
        (KIN, "KID DAD MUM 0 2\n", &five),
        (KIN, "KID DAD MUM -9 2\n", &five),
        (KIN, "KID DAD MUM other 2\n", &five),
        (numbers, "3 1 2 1 2\n", &five),
        // With a family, but as some tools read it: nobody can tell the two apart.
        (KIN, "FAM KID DAD MUM 2\n", &five),
        (KIN, "#IID PAT MAT SEX P1 P2\nKID DAD MUM 2 2 1\n", psam),
        (
            KIN,
            "#FID\tIID\tPAT\tMAT\tSEX\nFAM\tKID\tDAD\tMUM\t2\n",
            psam,
        ),
        (
            KIN,
            "#FID IID PAT MAT SEX PHENO\nFAM KID DAD MUM 2 2\n",
            psam,
        ),
        (
            KIN,
            "FAM\t\tDAD\tMUM\t2\t2\n",
            "Line 1 of the PED file names no person. Its columns are family, person, father, mother, sex and affected.",
        ),
    ] {
        let ped = PedFile::new(text);
        let args = ["--filter", "depth >= 20", "--ped", ped.path()];
        assert_eq!(refused(&file("", FAMILY, &names), &args), message, "{text}");
    }
    // Numbers are names too, and a parent may be missing in the VCF.
    let father_is_ref = "id = \"new\" and genotype = het and father.genotype = ref";
    let without_mother = [("1", 1), ("9", 2), ("3", 0)];
    for (names, text, filter) in [
        (numbers, "1 3 1 2 2 2\n", NEW),
        (numbers, "3 3 1 2 0 2\n", NEW),
        (without_mother, "F1 3 1 2 2 2\n", father_is_ref),
        (without_mother, "9 3 1 0 0 2\n", father_is_ref),
        (KIN, "KID KID DAD 0 0 2\n", father_is_ref),
    ] {
        let ped = PedFile::new(text);
        let args = ["--filter", filter, "--ped", ped.path()];
        assert_eq!(found(&file("", FAMILY, &names), &args), ["new"], "{text}");
    }
}

/// Merging files keeps the header lines of the first, and renaming samples keeps the old names.
#[test]
fn a_header_from_before_a_merge_or_a_new_name_chooses_nobody() {
    let pair = "##tumor_sample=T1\n##normal_sample=N1\n";
    let kin = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n";
    let merged = file(pair, PAIR, &[("N1", 1), ("T1", 0), ("N2", 1), ("T2", 0)]);
    let renamed = file(pair, PAIR, &[("PN", 1), ("PT", 0)]);
    let with_sister = [("SIS", 1), ("KID", 0), ("DAD", 1), ("MUM", 2)];
    let with_sister = file(kin, FAMILY, &with_sister);
    let new_names = file(kin, FAMILY, &[("K", 0), ("D", 1), ("M", 2)]);

    // As in a file whose header says nothing.
    for vcf in [&merged, &renamed, &with_sister, &new_names] {
        let bare: String = vcf
            .split_inclusive('\n')
            .filter(|line| !line.contains("_sample=") && !line.contains("PEDIGREE"))
            .collect();
        let args = ["--filter", "depth >= 20"];
        assert_eq!(refused(vcf, &args), refused(&bare, &args));
    }
    for (vcf, args, message) in [
        (
            &merged,
            &["tumor.depth > 1"][..],
            "The file's header names 'T1' as the tumor and says nothing about N2, T2. Add --tumor NAME. This file has 4 samples: N1, T1, N2, T2.",
        ),
        (
            &merged,
            &["normal.depth > 1", "--tumor", "T2"],
            "The file's header names 'N1' as the normal and says nothing about N2, T2. Add --normal NAME. This file has 4 samples: N1, T1, N2, T2.",
        ),
        (
            &with_sister,
            &["child.depth > 1"],
            "The file's header names 'KID' as the child and says nothing about SIS. Add --child NAME, or --ped FILE. This file has 4 samples: SIS, KID, DAD, MUM.",
        ),
        (
            &merged,
            &["depth > 1", "--tumor", "N1"],
            "'N1' is the tumor by --tumor and the normal by the file's header. Correct one of them.",
        ),
        (
            &merged,
            &["depth > 1", "--tumor", "T2", "--normal", "T1"],
            "'T1' is the normal by --normal and the tumor by the file's header. Correct one of them.",
        ),
    ] {
        assert_eq!(refused(vcf, &[&["--filter"], args].concat()), message);
    }
    let somatic = "alt_reads >= 10 and normal.alt_reads = 0 and normal.depth >= 20";
    for (vcf, tumor, normal) in [
        (&merged, "T2", "N2"),
        (&merged, "T1", "N1"),
        (&merged, "T2", "N1"),
        (&renamed, "PT", "PN"),
    ] {
        let args = ["--filter", somatic, "--tumor", tumor, "--normal", normal];
        assert_eq!(found(vcf, &args), ["clean"], "{tumor} {normal}");
    }
    let options = ["--child", "K", "--father", "D", "--mother", "M"];
    let args = [&["--filter", NEW], &options[..]].concat();
    assert_eq!(found(&new_names, &args), ["new"]);
    // The child has a line of its own there, whoever else is in the file.
    let args = ["--filter", NEW, "--child", "KID"];
    assert_eq!(found(&with_sister, &args), ["new"]);
    // Only the father has a new name.
    let father = file(kin, FAMILY, &[("KID", 0), ("D", 1), ("MUM", 2)]);
    let args = [&args[..], &["--father", "D"]].concat();
    assert_eq!(found(&father, &args), ["new"]);
}

/// Without this line a script would never hear that the header chose the sample.
#[test]
fn quiet_still_names_a_person_whom_only_the_header_gives() {
    let lines = "##tumor_sample=T1\n##normal_sample=N1\n";
    let vcf = file(lines, PAIR, &[("N1", 1), ("T1", 0)]);
    let filter = "depth >= 80 and normal.alt_reads = 0";
    let both = "depth is the tumor's: sample T1, from the file's header. normal is sample N1, from the file's header.\n";
    let normal = "normal is sample N1, from the file's header.\n";
    for (args, said) in [
        (&["--filter", filter][..], both),
        (&["--filter", filter, "--tumor", "T1"], normal),
        (&["--filter", filter, "--tumor", "T1", "--normal", "N1"], ""),
        (&["--filter", "depth >= 80", "--sample", "T1"], ""),
        (&["--filter", "position > 1"], ""),
    ] {
        let run = |form: &[&str]| {
            let args = [form, &["vcf", "-", "--no-lookup"], args].concat();
            let out = pipe(service, &vcf, &args).0;
            assert_eq!(out.status.code(), Some(0), "{args:?}");
            String::from_utf8(out.stderr).unwrap()
        };
        assert_eq!(run(&["--quiet"]), said, "{args:?}");
        let json = run(&["--quiet", "--json"]);
        let people = serde_json::from_str::<Value>(&json).unwrap_or_default();
        let count = people["people"].as_array().map_or(0, Vec::len);
        assert_eq!(count, said.matches("sample").count(), "{args:?} {json}");
    }
}

#[test]
fn a_chosen_sample_wins_for_a_field_without_a_name() {
    let lines = "##tumor_sample=T1\n##normal_sample=N1\n";
    let vcf = file(lines, PAIR, &[("N1", 1), ("T1", 0)]);
    assert_eq!(found(&vcf, &["--filter", "depth >= 80"]).len(), 3);
    assert_eq!(
        found(&vcf, &["--filter", "depth >= 41", "--sample", "N1"]),
        ["inherited"]
    );
    assert_eq!(
        found(
            &vcf,
            &[
                "--filter",
                "depth >= 41 and tumor.depth = 80",
                "--sample",
                "N1"
            ]
        ),
        ["inherited"]
    );
}

#[test]
fn a_value_that_belongs_to_no_person_takes_no_name() {
    let vcf = file("", FAMILY, &KIN);
    let refuse = |filter: &str| {
        let out = ask(&vcf, &["--filter", filter]);
        let error = summary(&out)["error"].clone();
        assert_eq!(error["code"], "invalid_filter", "{filter}");
        error
    };
    for (filter, message, place) in [
        (
            "father.gene = TP53",
            "'gene' belongs to the variant and not to a person. Write it without 'father.'.",
            json!({"position": 1, "length": 11, "suggestion": "gene"}),
        ),
        (
            "pass and father.dept > 3",
            "Unknown field 'dept' at character 17. Did you mean 'depth'?",
            json!({"position": 17, "length": 4, "suggestion": "depth"}),
        ),
        (
            "dad.depth > 3",
            "Unknown person 'dad' at character 1. Did you mean 'father'?",
            json!({"position": 1, "length": 3, "suggestion": "father"}),
        ),
        (
            "aunt.depth > 3",
            "Unknown person 'aunt' at character 1. Use child, father, mother, tumor or normal.",
            json!({"position": 1, "length": 4}),
        ),
    ] {
        let error = refuse(filter);
        assert_eq!(error["message"], message, "{filter}");
        assert_eq!(error["details"], place, "{filter}");
    }
}

#[test]
fn the_summary_says_whose_values_decided() {
    let lines = "##tumor_sample=T1\n##normal_sample=N1\n";
    let said = |vcf: &str, args: &[&str]| {
        let args = [&["vcf", "-", "--no-lookup"], args].concat();
        String::from_utf8(pipe(service, vcf, &args).0.stderr).unwrap()
    };
    let pair = file(lines, PAIR, &[("N1", 1), ("T1", 0)]);
    let trio = file("", FAMILY, &KIN);
    for (vcf, args, note) in [
        (
            &pair,
            &["--filter", "depth >= 80"][..],
            "depth is the tumor's: sample T1, from the file's header.",
        ),
        (
            &pair,
            &["--filter", "depth >= 80 and normal.alt_reads = 0"],
            "depth is the tumor's: sample T1, from the file's header. normal is sample N1, from the file's header.",
        ),
        (
            &trio,
            &[
                "--filter",
                "genotype = het and gq > 9 and father.genotype = ref",
                "--child",
                "KID",
                "--father",
                "DAD",
            ],
            "genotype and gq are the child's: sample KID, from --child. father is sample DAD, from --father.",
        ),
    ] {
        let said = said(vcf, args);
        assert!(said.lines().any(|line| line == note), "{args:?}: {said}");
    }
}

/// A header that names people changes nothing for a question that reads nobody's values.
#[test]
fn a_question_about_no_person_is_answered_as_before() {
    let names = [("N1", 1), ("T1", 0)];
    let lines = "##tumor_sample=T1\n##normal_sample=N1\n";
    for args in [
        &["--filter", "pass and position > 100"][..],
        &["--filter", "gene = missing"],
        &["--sort", "position desc"],
        &["--filter", "depth > 41", "--sample", "N1"],
        &[],
    ] {
        for form in [
            &["vcf", "-"][..],
            &["--json", "vcf", "-"],
            &["--tsv", "vcf", "-"],
        ] {
            let run = |lines: &str| {
                let vcf = file(lines, PAIR, &names);
                let out = pipe(service, &vcf, &[form, args].concat()).0;
                (out.status.code(), out.stdout, out.stderr)
            };
            assert_eq!(run(lines), run(""), "{form:?} {args:?}");
        }
    }
}

/// The IDs of a page's results.
fn shown(page: &mut Page<'_>) -> String {
    page.work().unwrap();
    page.save("tsv").unwrap().replace('\n', " ")
}

#[test]
fn a_page_always_hears_who_is_who_and_whose_values_it_reads() {
    let line = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n";
    let vcf = file(line, FAMILY, &KIN);
    let people = |source: &str, in_use: [bool; 3]| {
        let roles = [("child", "KID"), ("father", "DAD"), ("mother", "MUM")];
        let people = roles.iter().zip(in_use).map(|((role, sample), in_use)| {
            json!({"role": role, "sample": sample, "source": source, "inUse": in_use})
        });
        people.collect::<Value>()
    };
    let mut page = Page::open(&service, &vcf, &json!({"columns": ["id"]})).unwrap();
    let opened = page.ask(&json!({"do": "header"})).unwrap();
    assert_eq!(opened["people"], people("header", [false; 3]));
    assert_eq!(page.progress()["summary"]["people"], Value::Null);

    // Each question is about somebody new, or about fewer than before.
    for (filter, found, in_use) in [
        ("genotype = hom", "id both ", [true, false, false]),
        (
            "genotype = het and father.genotype = ref",
            "id new shallow two ",
            [true, true, false],
        ),
        (NEW, "id new ", [true, true, true]),
        ("father.gq < 20", "id shallow ", [true, true, false]),
        ("mother.alt_reads >= 16", "id two ", [true, false, true]),
    ] {
        let ask = json!({"do": "ask", "ask": {"columns": ["id"], "filter": filter}});
        page.ask(&ask).unwrap();
        assert_eq!(shown(&mut page), found, "{filter}");
        assert_eq!(
            page.progress()["people"],
            people("header", in_use),
            "{filter}"
        );
    }
    let ask = json!({"columns": ["id"], "filter": NEW, "ped": PED, "roles": {"child": " "}});
    page.ask(&json!({"do": "ask", "ask": ask})).unwrap();
    assert_eq!(shown(&mut page), "id new ");
    let found = page.progress()["people"].clone();
    assert_eq!(found[0]["sex"], "female");
    assert_eq!(found[1], people("ped", [true; 3])[1]);
}

#[test]
fn a_page_hears_what_to_ask_the_person_for() {
    let vcf = file("", FAMILY, &KIN);
    let open = |ask: &Value| match Page::open(&service, &vcf, ask) {
        Ok(_) => panic!("{ask} is answered"),
        Err(fault) => fault,
    };
    let samples = json!(["KID", "DAD", "MUM"]);
    for (ask, code, samples) in [
        (json!({"filter": "father.gq > 1"}), "role_needed", &samples),
        (json!({"columns": ["mother.gq"]}), "role_needed", &samples),
        (
            json!({"filter": "gq > 1", "roles": {"child": "KID", "tumor": "DAD"}}),
            "sample_needed",
            &samples,
        ),
        (
            json!({"roles": {"child": "KID", "father": "MUM"}, "ped": PED}),
            "role_conflict",
            &Value::Null,
        ),
        (json!({"roles": {"child": "DAN"}}), "usage", &Value::Null),
        (json!({"ped": "KID DAD"}), "invalid_ped", &Value::Null),
    ] {
        let fault = open(&ask);
        assert_eq!((&fault["code"], &fault["samples"]), (&json!(code), samples));
    }
}

/// Which variants count may depend on whose values the columns hold, and a page shows its own.
#[test]
fn a_page_saves_no_other_rows_than_it_shows() {
    let lines = "##tumor_sample=T1\n##normal_sample=N1\n";
    let vcf = file(lines, PAIR, &[("N1", 1), ("T1", 0)]);
    let ask = json!({"filter": "gene = missing", "columns": ["id"]});
    let mut page = Page::open(&service, &vcf, &ask).unwrap();
    let fault = page.save_as("tsv", &json!(["id", "depth"])).unwrap_err();
    assert_eq!(fault["code"], "usage");
    let ask = json!({"filter": "gene = missing", "columns": ["id", "depth"]});
    page.ask(&json!({"do": "ask", "ask": ask})).unwrap();
    page.work().unwrap();
    page.save_as("tsv", &json!(["id", "depth"])).unwrap();
}

#[test]
fn a_child_and_a_tumor_in_one_file_are_not_mixed_up() {
    let vcf = file("", FAMILY, &KIN);
    let both = ["--child", "KID", "--tumor", "DAD"];
    let filter = ["--filter", "depth >= 30"];
    assert_eq!(
        refused(&vcf, &[&filter[..], &both].concat()),
        "This file has a child and a tumor, and depth could be either's. Write child.depth or tumor.depth, or add --sample NAME."
    );
    let filter = ["--filter", "child.depth >= 34 and tumor.depth = 20"];
    assert_eq!(found(&vcf, &[&filter[..], &both].concat()), ["both"]);
}

/// Two children with the same parents, and another man.
const SIBLINGS: &str =
    "F KID DAD MUM 1 2\nF SIS DAD MUM 2 0\nF DAD 0 0 1 1\nF MUM 0 0 2 2\nF MAN 0 0 1 1\n";

/// The family with a sister and somebody who isn't related. SIS has her father's values.
fn siblings(lines: &str) -> String {
    let names = [("KID", 0), ("DAD", 1), ("MUM", 2), ("SIS", 1), ("MAN", 2)];
    file(lines, FAMILY, &names)
}

fn opened(vcf: &str, ask: &Value) -> Value {
    let mut page = Page::open(&service, vcf, ask).unwrap();
    let opened = page.ask(&json!({"do": "header"})).unwrap();
    let progress = page.progress();
    for part in ["people", "children", "unclear", "overruled"] {
        assert_eq!(opened[part], progress[part], "{part}");
    }
    opened
}

#[test]
fn a_page_hears_which_children_there_are_to_choose_from() {
    let kid = json!({"sample": "KID", "sex": "male", "affected": true});
    let sis = json!({"sample": "SIS", "sex": "female"});
    let vcf = siblings("");
    let nobody = opened(&vcf, &json!({"ped": SIBLINGS}));
    assert_eq!(nobody["children"], json!([kid, sis]));
    assert_eq!(nobody["people"], json!([]));
    let why = json!({"code": "several_children", "source": "ped", "children": [kid, sis]});
    let unclear = ["child", "father", "mother"].map(|role| json!({"role": role, "why": why}));
    assert_eq!(nobody["unclear"], json!(unclear));

    // Whoever is chosen, the others can be chosen after that.
    for (child, sex) in [("KID", "male"), ("SIS", "female")] {
        let ask = json!({"ped": SIBLINGS, "roles": {"child": child}});
        let chosen = opened(&vcf, &ask);
        assert_eq!(chosen["children"], json!([kid, sis]));
        assert_eq!(chosen["unclear"], json!([]));
        assert_eq!(chosen["people"][0]["sex"], sex);
        assert_eq!(chosen["people"][1]["sample"], "DAD");
    }
    // The question itself is refused with the same children.
    let ask = json!({"ped": SIBLINGS, "filter": "new_in_child"});
    let fault = Page::open(&service, &vcf, &ask).err().unwrap();
    assert_eq!(fault["code"], "role_needed");
    assert_eq!((&fault["role"], &fault["why"]), (&json!("child"), &why));

    // A header knows neither the sex nor who is ill. One that isn't about everybody proves nothing.
    let lines = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n##PEDIGREE=<ID=MUM,Father=DAD>\n";
    let trio = file(lines, FAMILY, &KIN);
    let both = json!([{"sample": "KID"}, {"sample": "MUM"}]);
    assert_eq!(opened(&trio, &json!({}))["children"], both);
    assert_eq!(opened(&siblings(lines), &json!({}))["children"], json!([]));
    // One child is no choice, but it is a child.
    assert_eq!(
        opened(&vcf, &json!({"ped": PED}))["children"][0]["sample"],
        "KID"
    );
    // The PED file counts more than the header.
    let one = opened(&trio, &json!({"ped": PED}));
    assert_eq!(one["children"].as_array().unwrap().len(), 1);
    // Nobody says anything about a tumor, so nothing is unclear.
    assert_eq!(opened(&vcf, &json!({}))["unclear"], json!([]));
}

/// The words about a family assume healthy parents, so a page has to know who isn't.
#[test]
fn a_page_hears_whom_the_ped_file_marks_as_affected() {
    let vcf = file("", FAMILY, &KIN);
    let affected = |codes: [&str; 3]| {
        let [kid, dad, mum] = codes;
        let ped = format!("F KID DAD MUM 1 {kid}\nF DAD 0 0 1 {dad}\nF MUM 0 0 2 {mum}\n");
        let people = opened(&vcf, &json!({"ped": ped}))["people"].clone();
        let people = people.as_array().unwrap().iter();
        people
            .map(|person| person["affected"].clone())
            .collect::<Vec<_>>()
    };
    let (yes, no) = (Value::Bool(true), Value::Null);
    assert_eq!(
        affected(["2", "1", "1"]),
        [yes.clone(), no.clone(), no.clone()]
    );
    assert_eq!(
        affected(["2", "1", "2"]),
        [yes.clone(), no.clone(), yes.clone()]
    );
    // Nobody says it: 0, -9 and any other word.
    assert_eq!(affected(["0", "-9", "ill"]), [no.clone(), no.clone(), no]);
}

/// What a header or a PED file says about somebody who isn't in the file.
#[test]
fn a_page_hears_why_a_role_is_open() {
    let open = |lines: &str, ask: &Value| {
        let unclear = opened(&file(lines, FAMILY, &KIN), ask)["unclear"].clone();
        unclear.as_array().unwrap().clone()
    };
    assert_eq!(
        open("##tumor_sample=T1\n", &json!({})),
        [json!({"role": "tumor", "why":
            {"code": "not_in_file", "role": "tumor", "names": ["T1"], "source": "header"}})]
    );
    let ped = "F KID UNCLE 0 1 2\nF UNCLE 0 0 1 1\n";
    assert_eq!(
        open("", &json!({"ped": ped})),
        [] as [Value; 0],
        "without a parent in the file nobody is a child"
    );
    let ask = json!({"ped": ped, "roles": {"child": "KID"}});
    assert_eq!(
        open("", &ask),
        [
            json!({"role": "father", "why":
                {"code": "not_in_file", "role": "father", "names": ["UNCLE"], "source": "ped"}}),
            json!({"role": "mother", "why":
                {"code": "parent_not_named", "role": "mother", "child": "KID", "source": "ped"}}),
        ]
    );
    // The header fills what the PED file leaves open.
    let line = "##PEDIGREE=<ID=KID,Mother=MUM,Father=UNCLE>\n";
    let left = open(line, &ask);
    assert_eq!((left.len(), &left[0]["role"]), (1, &json!("father")));
}

/// Everybody whose role is known: the role, the sample, the sex and who says so.
fn who(vcf: &str, ask: &Value) -> Vec<String> {
    let people = opened(vcf, ask)["people"].clone();
    let person = |person: &Value| {
        let sex = person["sex"].as_str().unwrap_or("-");
        let part = |name: &str| person[name].as_str().unwrap();
        format!(
            "{} {} {sex} {}",
            part("role"),
            part("sample"),
            part("source")
        )
    };
    people.as_array().unwrap().iter().map(person).collect()
}

/// A person who sees who is who can say that it is wrong.
#[test]
fn a_persons_roles_replace_the_others_only_if_they_say_so() {
    let vcf = siblings("");
    let line = "##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>\n";
    let by_header = file(line, FAMILY, &KIN);
    let kid_ped = json!(PED);
    let all = json!(SIBLINGS);
    for (vcf, ped, mut roles, people) in [
        // Another father. The mother and the sex are still the PED file's.
        (
            &vcf,
            &all,
            json!({"child": "KID", "father": "MAN"}),
            &[
                "child KID male asked",
                "father MAN - asked",
                "mother MUM - ped",
            ][..],
        ),
        // The parents swapped.
        (
            &vcf,
            &all,
            json!({"child": "KID", "father": "MUM", "mother": "DAD"}),
            &[
                "child KID male asked",
                "father MUM - asked",
                "mother DAD - asked",
            ],
        ),
        // The PED file's father is the child, and has no parents there.
        (
            &vcf,
            &kid_ped,
            json!({"child": "DAD", "mother": "KID"}),
            &["child DAD male asked", "mother KID - asked"],
        ),
        (
            &vcf,
            &kid_ped,
            json!({"child": "KID", "sex": "male"}),
            &[
                "child KID male asked",
                "father DAD - ped",
                "mother MUM - ped",
            ],
        ),
        // The file's own child is somebody's father now, and nobody says whose.
        (
            &vcf,
            &kid_ped,
            json!({"father": "KID"}),
            &["father KID - asked"],
        ),
        // Somebody whom the PED file doesn't know.
        (
            &vcf,
            &kid_ped,
            json!({"child": "SIS", "father": "DAD"}),
            &["child SIS - asked", "father DAD - asked"],
        ),
        (
            &by_header,
            &Value::Null,
            json!({"child": "KID", "father": "MUM", "mother": "DAD"}),
            &[
                "child KID - asked",
                "father MUM - asked",
                "mother DAD - asked",
            ],
        ),
        // The father that a person names is the mother elsewhere, so nobody is the mother.
        (
            &by_header,
            &Value::Null,
            json!({"child": "KID", "father": "MUM"}),
            &["child KID - asked", "father MUM - asked"],
        ),
    ] {
        let refused = Page::open(&service, vcf, &json!({"ped": ped, "roles": roles}));
        let refused = refused.err().unwrap();
        let code = &refused["code"];
        assert!(code == "role_conflict" || code == "usage", "{roles}");
        roles["overrule"] = json!(true);
        let ask = json!({"ped": ped, "roles": roles});
        assert_eq!(who(vcf, &ask), people, "{roles}");
        // What stopped the page is now what it may tell the person.
        assert_eq!(opened(vcf, &ask)["overruled"][0], refused["why"], "{roles}");
    }
    let pair = file(
        "##tumor_sample=T1\n##normal_sample=N1\n",
        PAIR,
        &[("N1", 1), ("T1", 0)],
    );
    let roles = json!({"tumor": "N1", "normal": "T1", "overrule": true});
    assert_eq!(
        who(&pair, &json!({"roles": roles})),
        ["tumor N1 - asked", "normal T1 - asked"]
    );
}

/// Everything that doesn't count, each once.
#[test]
fn a_page_hears_what_a_persons_roles_overrule() {
    let vcf = siblings("");
    let roles = json!({"child": "KID", "father": "MUM", "mother": "DAD", "sex": "female",
        "overrule": true});
    let overruled = opened(&vcf, &json!({"ped": SIBLINGS, "roles": roles}))["overruled"].clone();
    let parent = |role: &str, asked: &str, ped: &str| {
        json!({"code": "parents_differ", "child": "KID", "role": role, "says": [
            {"source": "asked", "name": asked}, {"source": "ped", "name": ped}]})
    };
    let sex = |name: &str, own: Value, ped: &str| json!({"code": "roles_differ", "name": name, "says": [own, {"source": "ped", "sex": ped}]});
    let father = json!({"source": "asked", "role": "father"});
    let mother = json!({"source": "asked", "role": "mother"});
    let girl = json!({"source": "asked", "sex": "female"});
    let wanted = json!([
        parent("father", "MUM", "DAD"),
        parent("mother", "DAD", "MUM"),
        sex("MUM", father, "female"),
        sex("DAD", mother, "male"),
        sex("KID", girl, "male"),
    ]);
    assert_eq!(overruled, wanted);
    // A PED file of another family gives nobody a role.
    let roles = json!({"child": "KID", "father": "DAD", "overrule": true});
    let ask = json!({"ped": "F A B C 1 1\n", "roles": roles});
    let lacks = json!([{"code": "ped_lacks_child", "name": "KID"}]);
    assert_eq!(opened(&vcf, &ask)["overruled"], lacks);
}

/// It says who counts more, and no more than that.
#[test]
fn a_persons_roles_still_have_to_make_sense() {
    let vcf = siblings("");
    let agreed = json!({"ped": PED, "roles": {"child": "KID", "overrule": true}});
    let plain = json!({"ped": PED, "roles": {"child": "KID"}});
    assert_eq!(who(&vcf, &agreed), who(&vcf, &plain));
    assert_eq!(opened(&vcf, &agreed)["overruled"], json!([]));
    let mut codes = Vec::new();
    for (ped, roles) in [
        (json!(PED), json!({"father": "DAN", "overrule": true})),
        (
            json!(PED),
            json!({"child": "KID", "father": "KID", "overrule": true}),
        ),
        (json!("F A B C 1 1\n"), json!({"overrule": true})),
        (json!(PED), json!({"overrule": true})),
    ] {
        let page = Page::open(&service, &vcf, &json!({"ped": ped, "roles": roles}));
        codes.push(
            page.err()
                .map_or(Value::Null, |fault| fault["why"]["code"].clone()),
        );
    }
    let wanted = ["no_such_sample", "two_roles", "ped_of_others"];
    assert_eq!(codes[..3], wanted.map(|code| json!(code)));
    assert_eq!(codes[3], Value::Null);
}

#[test]
fn a_page_hears_both_sides_and_each_line_of_a_ped_file() {
    let vcf = file("", FAMILY, &KIN);
    for (ped, roles, why) in [
        (
            PED,
            json!({"child": "KID", "father": "MUM"}),
            json!({"code": "parents_differ", "child": "KID", "role": "father",
                "says": [{"source": "asked", "name": "MUM"}, {"source": "ped", "name": "DAD"}]}),
        ),
        (
            PED,
            json!({"child": "DAD"}),
            json!({"code": "roles_differ", "name": "DAD", "says":
                [{"source": "asked", "role": "child"}, {"source": "ped", "role": "father", "of": "KID"}]}),
        ),
        (
            PED,
            json!({"child": "KID", "sex": "male"}),
            json!({"code": "roles_differ", "name": "KID", "says":
                [{"source": "asked", "sex": "male"}, {"source": "ped", "sex": "female"}]}),
        ),
        (
            "KID DAD\n",
            json!({}),
            json!({"code": "ped_columns", "line": 1, "count": 2}),
        ),
        ("\n# none\n", json!({}), json!({"code": "ped_empty"})),
    ] {
        let ask = json!({"ped": ped, "roles": roles});
        let fault = Page::open(&service, &vcf, &ask).err().unwrap();
        assert_eq!(fault["why"], why, "{ask}");
    }
}

/// The names of the samples and all that a PED file says stay with the person.
#[test]
fn no_lookup_holds_a_name_of_the_family() {
    let vcf = siblings("");
    let sent = std::sync::Mutex::new(Vec::new());
    let listening = |call: &hgvs_loopback::Call| {
        sent.lock().unwrap().push(format!("{call:?}"));
        service(call)
    };
    let filter = "new_in_child or clinvar = missing or father.depth > 0";
    let ask = json!({"ped": SIBLINGS, "roles": {"child": "SIS", "father": "MAN", "overrule": true},
        "filter": filter, "columns": ["id", "gene", "mother.genotype"]});
    let mut page = Page::open(&listening, &vcf, &ask).unwrap();
    page.cells();
    page.save("vcf").unwrap();
    let sent = sent.lock().unwrap();
    assert!(!sent.is_empty());
    for name in [
        "KID", "DAD", "MUM", "SIS", "MAN", "child", "father", "mother",
    ] {
        assert!(!sent.iter().any(|call| call.contains(name)), "{name}");
    }
}
