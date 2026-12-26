//! What a child has from its parents: new in the child, on both copies, or on a boy's X.

use super::people::{PedFile, ask, found, refused};
use super::{pipe, service, summary};
use serde_json::{Value, json};

pub(super) const WORDS: [&str; 4] = ["new_in_child", "both_copies", "x_from_mother", "well_read"];
const TRIO: [&str; 6] = ["--child", "KID", "--father", "DAD", "--mother", "MUM"];

/// Genotype, depth, quality and reads of a person who has no copy, one of two, or all.
const REF: &str = "0/0:30:99:30,0";
const HET: &str = "0/1:30:99:15,15";
const HOM: &str = "1/1:30:99:0,30";
/// The same on a man's X or Y.
const ONE: &str = "1:30:99:0,30";
const NONE: &str = "0:30:99:30,0";
const UNCALLED: &str = "./.:.:.:.";

/// Outside the ends that X and Y share, on both genome builds.
const X: (&str, u64) = ("chrX", 100_000_000);
const Y: (&str, u64) = ("chrY", 15_000_000);

struct Case<'a> {
    id: &'a str,
    place: (&'a str, u64),
    alts: &'a str,
    /// The child, the father and the mother.
    people: [&'a str; 3],
    /// The answers to the four words for a boy, and for a girl: yes, no or unknown.
    boy: &'a str,
    girl: &'a str,
}

const fn case<'a>(id: &'a str, people: [&'a str; 3], answers: &'a str) -> Case<'a> {
    Case {
        id,
        place: ("chr2", 1000),
        alts: "A",
        people,
        boy: answers,
        girl: answers,
    }
}

const fn on<'a>(
    place: (&'a str, u64),
    id: &'a str,
    people: [&'a str; 3],
    boy: &'a str,
    girl: &'a str,
) -> Case<'a> {
    Case {
        place,
        boy,
        girl,
        ..case(id, people, "")
    }
}

/// The rows in every order of the three columns don't matter here: `people.rs` has that.
fn file(header: &str, cases: &[Case<'_>]) -> String {
    let mut vcf = format!(
        "##fileformat=VCFv4.2\n{header}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tMUM\tKID\tDAD\n"
    );
    for case in cases {
        let ((chrom, position), [child, father, mother]) = (case.place, case.people);
        vcf += &format!(
            "{chrom}\t{position}\t{}\tG\t{}\t50\tPASS\t.\tGT:DP:GQ:AD\t{mother}\t{child}\t{father}\n",
            case.id, case.alts
        );
    }
    vcf
}

const GRCH38: &str = "##reference=GRCh38\n";

/// The four answers for each line, as a table shows them.
fn answers(vcf: &str, args: &[&str]) -> Vec<(String, String)> {
    let columns = format!("id,{}", WORDS.join(","));
    let form = ["--tsv", "vcf", "-", "--no-lookup", "--columns", &columns];
    let out = pipe(service, vcf, &[&form[..], args].concat()).0;
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {said}");
    let table = String::from_utf8(out.stdout).unwrap();
    let lines = table.lines().skip(1).map(|line| {
        let mut cells = line.split('\t');
        let id = cells.next().unwrap().to_owned();
        let words = cells.map(|cell| match cell {
            "true" => 'y',
            "false" => 'n',
            "" => '?',
            other => panic!("{other}"),
        });
        (id, words.collect())
    });
    lines.collect()
}

fn check(header: &str, cases: &[Case<'_>], args: &[&str], wanted: impl Fn(&Case<'_>) -> String) {
    let vcf = file(header, cases);
    let args = [&TRIO[..], args].concat();
    let wanted: Vec<(&str, String)> = cases.iter().map(|case| (case.id, wanted(case))).collect();
    let found = answers(&vcf, &args);
    for ((id, found), (_, wanted)) in found.iter().zip(&wanted) {
        assert_eq!(found, wanted, "{id} {args:?} {header}");
    }
    assert_eq!(found.len(), wanted.len());
    // A filter with the word keeps the rows whose cell says so, in a page too.
    for (at, word) in WORDS.iter().enumerate() {
        let with = |answers: &str| -> Vec<&str> {
            let rows = wanted.iter();
            let rows = rows.filter(|(_, row)| answers.contains(row.chars().nth(at).unwrap()));
            rows.map(|(id, _)| *id).collect()
        };
        let no = format!("not {word}");
        let missing = format!("{word} = missing");
        for (filter, unknown, kept) in [
            (*word, false, "y"),
            (&*no, false, "n"),
            (*word, true, "y?"),
            (&*missing, false, "?"),
        ] {
            let mut asked = [&["--filter", filter], &args[..]].concat();
            asked.extend(unknown.then_some("--keep-unknown"));
            assert_eq!(super::people::found(&vcf, &asked), with(kept), "{asked:?}");
        }
    }
}

const ANYWHERE: &[Case<'_>] = &[
    case("new", [HET, REF, REF], "ynny"),
    case("dads", [HET, HET, REF], "nnny"),
    case("mums", [HET, REF, HET], "nnny"),
    case("both", [HOM, HET, HET], "nyny"),
    // The father has it on both copies too, so he isn't a healthy carrier.
    case("dad-hom", [HOM, HOM, HET], "nnny"),
    case("one-carrier", [HOM, HET, REF], "nnny"),
    case("hom-and-new", [HOM, REF, REF], "ynny"),
    case("not-in-child", [REF, HET, REF], "nnny"),
    // Each reading missing in turn.
    case("no-dad", [HET, UNCALLED, REF], "?nn?"),
    case("no-dad-but-mum", [HET, UNCALLED, HET], "nnn?"),
    case("no-mum", [HET, REF, UNCALLED], "?nn?"),
    case("no-child", [UNCALLED, REF, REF], "?nn?"),
    case("no-child-of-carriers", [UNCALLED, HET, HET], "n?n?"),
    case("hom-no-mum", [HOM, HET, UNCALLED], "n?n?"),
    case("half-dad", [HET, "0/.:30:99:30,0", REF], "?nn?"),
    // Zero depth rules out well_read. The father's reference reads still support his call.
    case("dad-with-reads", [HET, "0/0:0:99:10,0", REF], "ynnn"),
    case("child-alt", ["0/1:0:99:.,3", REF, REF], "ynnn"),
    case("child-ref", ["0/1:0:99:10,.", REF, REF], "ynnn"),
    case("dad-partial", [HET, "0/0:0:99:10,.", REF], "ynnn"),
    case("mum-partial", [HET, REF, "0/0:0:99:10,."], "ynnn"),
    case("carriers", [HOM, "0/1:0:99:.,3", "0/1:0:99:10,."], "nynn"),
    case("unread-dad", [HET, "0/0:0:99:0,0", REF], "?nnn"),
    case("unread-child", ["1/1:0:99:0,0", REF, REF], "?nnn"),
    case("unread-carrier", [HOM, HET, "0|1:0:99:0,0"], "n?nn"),
    case("unread-dad-by-ad", [HET, "0/0:.:99:0,0", REF], "?nn?"),
    case("dad-without-depth", [HET, "0/0:.:99:30,0", REF], "ynn?"),
    case("dad-without-reads", [HET, "0/0:30:99:.", REF], "ynn?"),
    // One reading over the limit, or right at it.
    case("dad-gq-20", [HET, "0/0:30:20:30,0", REF], "ynny"),
    case("dad-gq-19", [HET, "0/0:30:19:30,0", REF], "ynnn"),
    case("mum-depth-6", [HET, REF, "0/0:6:99:6,0"], "ynny"),
    case("mum-depth-5", [HET, REF, "0/0:5:99:5,0"], "ynnn"),
    case("child-gq-19", ["0/1:30:19:15,15", REF, REF], "ynnn"),
    case("fifth", ["0/1:30:99:24,6", REF, REF], "ynny"),
    case("less", ["0/1:30:99:25,5", REF, REF], "ynnn"),
    case("four-fifths", ["0/1:30:99:6,24", REF, REF], "ynny"),
    case("more", ["0/1:30:99:5,25", REF, REF], "ynnn"),
    // At most one read in both parents together, and a carrier isn't one of them.
    case("dad-1-read", [HET, "0/0:30:99:29,1", REF], "ynny"),
    case("dad-2-reads", [HET, "0/0:30:99:28,2", REF], "ynnn"),
    case(
        "one-each",
        [HET, "0/0:30:99:29,1", "0/0:30:99:29,1"],
        "ynnn",
    ),
    case("carrier-mum", [HET, "0/0:30:99:29,1", HET], "nnny"),
    case("uneven-dad", [HET, "0/1:30:99:28,2", REF], "nnnn"),
    Case {
        alts: "*",
        ..case("star", [HET, REF, REF], "nnnn")
    },
];

/// A boy has one X, from his mother. His father passes nothing on there, and still has to be read well.
const ON_X_AND_Y: &[Case<'_>] = &[
    on(X, "x-mums", [ONE, NONE, HET], "nnyy", "nnny"),
    on(X, "x-as-two", [HOM, REF, HET], "nnyy", "nnny"),
    on(X, "x-new", [ONE, NONE, REF], "ynny", "ynny"),
    on(X, "x-dads", [ONE, ONE, REF], "ynny", "nnny"),
    on(X, "x-dads-too", [ONE, ONE, HET], "nnny", "nnny"),
    on(
        X,
        "x-carriers",
        [HOM, "0/1:30:99:15,15", HET],
        "nnnn",
        "nnnn",
    ),
    on(X, "x-unread", ["1:0:99:0,0", NONE, HET], "nn?n", "nnnn"),
    on(X, "x-no-dad", [ONE, UNCALLED, HET], "nn??", "nnn?"),
    on(X, "x-no-mum", [ONE, NONE, UNCALLED], "?n??", "?nn?"),
    on(X, "x-mum-hom", [ONE, NONE, HOM], "nnny", "nnny"),
    on(X, "x-mum-ref", [NONE, NONE, HET], "nnny", "nnny"),
    // Half of the reads on a single X is mostly a misplaced read.
    on(X, "x-half", [HET, NONE, HET], "nnyn", "nnny"),
    on(X, "x-75", ["1:20:99:5,15", NONE, HET], "nnyn", "nnny"),
    on(X, "x-80", ["1:20:99:4,16", NONE, HET], "nnyy", "nnny"),
    on(
        X,
        "x-boy-gq-19",
        ["1:30:19:0,30", NONE, HET],
        "nnyy",
        "nnnn",
    ),
    // On a single X a low quality mostly doubts between one copy and two, and he has it either way.
    on(
        X,
        "x-boy-gq-10",
        ["1:30:10:0,30", NONE, HET],
        "nnyy",
        "nnnn",
    ),
    on(X, "x-boy-gq-9", ["1:30:9:0,30", NONE, HET], "nnyn", "nnnn"),
    on(X, "x-dad-gq-9", [ONE, "0:30:9:30,0", HET], "nnyn", "nnnn"),
    // A variant that is new in him may be in a part of his cells only.
    on(X, "x-new-30", ["1:20:99:14,6", NONE, REF], "ynnn", "ynny"),
    on(X, "x-new-35", ["1:20:99:13,7", NONE, REF], "ynny", "ynny"),
    on(X, "x-half-no-mum", [HET, NONE, UNCALLED], "?n??", "?nn?"),
    on(
        Y,
        "y-new-35",
        ["1:20:99:13,7", NONE, UNCALLED],
        "ynny",
        "nnnn",
    ),
    on(X, "x-dad-gq-19", [ONE, "0:30:19:30,0", HET], "nnyy", "nnny"),
    on(X, "x-dad-reads", [ONE, "0:30:99:28,2", HET], "nnyn", "nnnn"),
    on(
        X,
        "x-dad-1-read",
        [ONE, "0:30:99:29,1", HET],
        "nnyy",
        "nnny",
    ),
    on(
        X,
        "x-one-each",
        [ONE, "0:30:99:29,1", "0/0:30:99:29,1"],
        "ynnn",
        "ynnn",
    ),
    on(
        X,
        "x-dad-third",
        [ONE, "0:30:99:20,10", HET],
        "nnyn",
        "nnnn",
    ),
    // Three reads already make it sure that a single X lacks it, and callers write the smallest depth nearby.
    on(X, "x-dad-depth-3", [ONE, "0:3:99:3,0", HET], "nnyy", "nnny"),
    on(X, "x-dad-depth-2", [ONE, "0:2:70:2,0", HET], "nnyn", "nnnn"),
    on(
        X,
        "x-new-dad-depth-3",
        [ONE, "0:3:99:3,0", REF],
        "ynny",
        "ynny",
    ),
    on(
        X,
        "x-none-depth-3",
        ["0:3:99:3,0", NONE, HET],
        "nnny",
        "nnnn",
    ),
    on(
        X,
        "x-dads-depth-5",
        [ONE, "1:5:99:0,5", REF],
        "ynnn",
        "nnnn",
    ),
    on(
        X,
        "x-mum-depth-3",
        [ONE, NONE, "0/0:3:99:3,0"],
        "ynnn",
        "ynnn",
    ),
    // A girl has no Y, so what is read there isn't hers.
    on(Y, "y-dads", [ONE, ONE, UNCALLED], "nnny", "nnnn"),
    on(Y, "y-new", [ONE, NONE, UNCALLED], "ynny", "nnnn"),
    on(
        Y,
        "y-dad-depth-3",
        [ONE, "0:3:99:3,0", UNCALLED],
        "ynny",
        "nnnn",
    ),
    on(
        Y,
        "y-dad-depth-2",
        [ONE, "0:2:70:2,0", UNCALLED],
        "ynnn",
        "nnnn",
    ),
    on(Y, "y-half", [HET, ONE, UNCALLED], "nnnn", "nnnn"),
    on(Y, "y-no-dad", [ONE, UNCALLED, UNCALLED], "?nn?", "nnnn"),
    // A mitochondrion comes from the mother, and may be a mixture.
    on(("chrM", 5000), "m-mums", [HOM, REF, HOM], "nnny", "nnny"),
    on(
        ("MT", 5000),
        "m-mixed",
        ["0/1:30:99:27,3", REF, REF],
        "ynny",
        "ynny",
    ),
    on(("chrM", 5000), "m-dads", [HOM, HOM, REF], "ynny", "ynny"),
    on(
        ("chrM", 5000),
        "m-no-dad",
        [HOM, UNCALLED, HOM],
        "nnn?",
        "nnn?",
    ),
    on(
        ("chrM", 5000),
        "m-dad-gq-19",
        [HOM, "0/0:30:19:30,0", HOM],
        "nnnn",
        "nnnn",
    ),
    // Other names for X and Y.
    on(
        ("NC_000023.11", X.1),
        "x-refseq",
        [ONE, NONE, HET],
        "nnyy",
        "nnny",
    ),
    on(("X", X.1), "x-plain", [ONE, NONE, HET], "nnyy", "nnny"),
    on(("23", X.1), "x-number", [ONE, NONE, HET], "nnyy", "nnny"),
    on(
        ("24", Y.1),
        "y-number",
        [ONE, ONE, UNCALLED],
        "nnny",
        "nnnn",
    ),
];

#[test]
fn each_word_says_yes_no_or_unknown() {
    check(GRCH38, ANYWHERE, &[], |case| case.girl.to_owned());
    for sex in ["male", "female"] {
        let of = |case: &Case<'_>| if sex == "male" { case.boy } else { case.girl }.to_owned();
        check(GRCH38, ON_X_AND_Y, &["--sex", sex], of);
    }
    // Without the sex only what holds for both is known.
    check(GRCH38, ON_X_AND_Y, &[], |case| {
        let both = case.boy.chars().zip(case.girl.chars());
        both.map(|(boy, girl)| if boy == girl { boy } else { '?' })
            .collect()
    });
}

/// The rows of an invented family with a boy that this filter keeps.
pub(super) fn found_in_a_family(filter: &str) -> Vec<String> {
    let rows = [file(GRCH38, ANYWHERE), file(GRCH38, ON_X_AND_Y)];
    let args = [&["--filter", filter, "--sex", "male"], &TRIO[..]].concat();
    rows.iter().flat_map(|vcf| found(vcf, &args)).collect()
}

#[test]
fn each_allele_of_a_row_has_its_own_answers() {
    let row = |alts, people| Case {
        alts,
        ..case("row", people, "")
    };
    let of = |case: Case<'_>| {
        let found = answers(&file(GRCH38, &[case]), &TRIO);
        found
            .into_iter()
            .map(|(_, words)| words)
            .collect::<Vec<_>>()
    };
    let people = [
        "1/2:30:99:0,15,15",
        "0/1:30:99:15,15,0",
        "0/2:30:99:15,0,15",
    ];
    assert_eq!(of(row("A,C", people)), ["nnny", "nnny"]);
    let people = ["1/2:30:99:0,15,15", "0/1:30:99:15,15,0", "0/0:30:99:30,0,0"];
    assert_eq!(of(row("A,C", people)), ["nnny", "ynny"]);
    assert_eq!(of(row("A,*", people)), ["nnny", "nnnn"]);
    let without = "0/0:30:99:30,0,0";
    let unread = ["1/1:0:99:0,0,0", without, without];
    assert_eq!(of(row("A,C", unread)), ["?nnn", "?nnn"]);
}

/// The ends of X that Y has too come from both parents. They lie elsewhere on each build.
#[test]
fn the_shared_ends_of_x_follow_the_build() {
    let both = [HOM, HET, HET];
    let grch37 = "##reference=GRCh37\n";
    let named = |build| ["--sex", "male", "--assembly", build];
    for (position, on_38, on_37) in [
        (10_000, false, false),
        (10_001, true, false),
        (60_000, true, false),
        (60_001, true, true),
        (2_699_520, true, true),
        (2_699_521, true, false),
        (2_781_479, true, false),
        (2_781_480, false, false),
        (154_931_043, false, false),
        (154_931_044, false, true),
        (155_260_560, false, true),
        (155_260_561, false, false),
        (155_701_382, false, false),
        (155_701_383, true, false),
        (156_030_895, true, false),
        (156_030_896, false, false),
    ] {
        let vcf = |header: &str| file(header, &[on(("X", position), "end", both, "", "")]);
        let of = |vcf: &str, args: &[&str]| answers(vcf, &[&TRIO[..], args].concat())[0].1.clone();
        // Half of his reads fit two copies, and not his only X.
        let words = |shared| if shared { "nyny" } else { "nnnn" };
        let male = &["--sex", "male"];
        assert_eq!(of(&vcf(GRCH38), male), words(on_38), "{position}");
        assert_eq!(of(&vcf(grch37), male), words(on_37), "{position}");
        assert_eq!(of(&vcf(""), &named("GRCh38")), words(on_38), "{position}");
        assert_eq!(of(&vcf(""), &named("GRCh37")), words(on_37), "{position}");
        let either = if on_38 == on_37 { words(on_38) } else { "n?n?" };
        assert_eq!(of(&vcf(""), male), either, "{position}");
        // A girl has two X everywhere.
        let girl = ["--sex", "female"];
        assert_eq!(
            of(&vcf(GRCH38), &girl),
            "nyny".replace('y', if on_38 { "y" } else { "n" }).replacen(
                "nnnn",
                if on_38 { "nyny" } else { "nnnn" },
                1
            ),
            "{position}"
        );
    }
}

/// The reference took these ends from X, base for base, so a row there says the same as one on X.
#[test]
fn the_shared_ends_of_y_answer_as_those_of_x() {
    let from_his_mother = [HET, REF, HET];
    let one_from_each = [HOM, HET, HET];
    let grch37 = "##reference=GRCh37\n";
    for (position, on_38, on_37) in [
        (10_000, false, false),
        (10_001, true, true),
        (2_649_520, true, true),
        (2_649_521, true, false),
        (2_781_479, true, false),
        (2_781_480, false, false),
        (56_887_902, false, false),
        (56_887_903, true, false),
        (57_217_415, true, false),
        (57_217_416, false, false),
        (59_034_049, false, false),
        (59_034_050, false, true),
        (59_363_566, false, true),
        (59_363_567, false, false),
    ] {
        let cases = [
            on(("Y", position), "his-mother", from_his_mother, "", ""),
            on(("Y", position), "one-from-each", one_from_each, "", ""),
        ];
        let of = |header: &str, sex: &str| -> Vec<String> {
            let args = [&TRIO[..], &["--sex", sex]].concat();
            let found = answers(&file(header, &cases), &args);
            found.into_iter().map(|(_, answers)| answers).collect()
        };
        // Behind the ends only the father counts, and half of his reads on a single Y is too few.
        let words = |shared| {
            if shared {
                ["nnny", "nyny"]
            } else {
                ["ynny", "nnnn"]
            }
        };
        assert_eq!(of(GRCH38, "male"), words(on_38), "{position}");
        assert_eq!(of(grch37, "male"), words(on_37), "{position}");
        let either = if on_38 == on_37 {
            words(on_38)
        } else {
            ["?nny", "n?n?"]
        };
        assert_eq!(of("", "male"), either, "{position}");
        // A girl has no Y, but reads from her two X can lie in these ends.
        let girls = |shared| {
            if shared {
                ["nnny", "nyny"]
            } else {
                ["nnnn"; 2]
            }
        };
        assert_eq!(of(GRCH38, "female"), girls(on_38), "{position}");
        assert_eq!(of(grch37, "female"), girls(on_37), "{position}");
    }
}

/// Nothing here knows which ends X and Y share on another genome build, such as T2T's.
#[test]
fn on_another_build_x_and_y_say_only_what_holds_either_way() {
    let cases = [
        // On T2T this place lies in a shared end, so the father can pass it on.
        on(
            ("chrX", 154_000_000),
            "his-father",
            [ONE, HET, REF],
            "?nn?",
            "",
        ),
        on(X, "far-from-the-ends", [ONE, HET, REF], "?nn?", ""),
        on(X, "his-mother", [ONE, REF, HET], "nn?y", ""),
        on(X, "nobody", [ONE, REF, REF], "ynny", ""),
        on(X, "without-it", [REF, HET, HET], "nnn?", ""),
        on(Y, "on-y", [ONE, REF, HET], "?nny", ""),
        case("elsewhere", [HET, REF, REF], "ynny"),
    ];
    let note = "The header names another genome build than GRCh37 and GRCh38. Which ends X and Y share there isn't known here, so an answer on X or Y that depends on it is unknown.";
    for header in [
        "##reference=file:///refs/chm13v2.0.fa\n",
        "##contig=<ID=chr1,length=248387328>\n",
    ] {
        // With a lookup the command refuses such a file, so there is no page to compare.
        let args = [&TRIO[..], &["--sex", "male"]].concat();
        let found = answers(&file(header, &cases), &args);
        let wanted = cases
            .iter()
            .map(|case| (case.id.to_owned(), case.boy.to_owned()));
        assert_eq!(found, wanted.collect::<Vec<_>>(), "{header}");
        let said = |case: &Case<'_>| {
            let vcf = file(header, std::slice::from_ref(case));
            let args = ["--filter", "new_in_child and well_read", "--sex", "male"];
            let family = &summary(&ask(&vcf, &[&args[..], &TRIO].concat()))["family"];
            family["notes"] == json!([note])
        };
        assert!(said(&cases[0]) && said(&cases[5]), "{header}");
        assert!(!said(&cases[6]), "{header}");
    }
}

#[test]
fn the_words_join_with_everything_else() {
    let vcf = file(GRCH38, ANYWHERE);
    let with = |filter: &str| found(&vcf, &[&["--filter", filter], &TRIO[..]].concat());
    assert_eq!(with("both_copies and well_read"), ["both"]);
    assert_eq!(
        with("new_in_child and well_read and father.gq < 30"),
        ["dad-gq-20"]
    );
    assert_eq!(
        with("(new_in_child or both_copies) and genotype = hom"),
        ["both", "hom-and-new", "carriers"]
    );
    // A table shows what the filter names.
    let args = ["--tsv", "vcf", "-", "--no-lookup", "--filter"];
    let args = [&args[..], &["both_copies and well_read"], &TRIO].concat();
    let out = pipe(service, &vcf, &args).0.stdout;
    let table = String::from_utf8(out).unwrap();
    let cells = |line: usize| -> Vec<_> {
        let line = table.lines().nth(line).unwrap();
        line.split('\t').rev().take(2).collect()
    };
    assert_eq!(cells(0), ["well_read", "both_copies"]);
    assert_eq!(cells(1), ["true", "true"]);

    let ped = PedFile::new("F KID DAD MUM 1 2\n");
    let args = [
        "--filter",
        "x_from_mother and well_read",
        "--ped",
        ped.path(),
    ];
    let found = found(&file(GRCH38, ON_X_AND_Y), &args);
    assert_eq!(
        found,
        [
            "x-mums",
            "x-as-two",
            "x-80",
            "x-boy-gq-19",
            "x-boy-gq-10",
            "x-dad-gq-19",
            "x-dad-1-read",
            "x-dad-depth-3",
            "x-refseq",
            "x-plain",
            "x-number"
        ]
    );
}

#[test]
fn all_three_people_are_needed() {
    let vcf = file(GRCH38, ANYWHERE);
    let here = "This file has 3 samples: MUM, KID, DAD.";
    for (args, message) in [
        (
            &TRIO[..4],
            format!("Nothing says who the mother is. Add --mother NAME. {here}"),
        ),
        (
            &[][..],
            format!("Nothing says who the child is. Add --child NAME, or --ped FILE. {here}"),
        ),
    ] {
        for word in WORDS {
            let asked = [&["--filter", word], args].concat();
            assert_eq!(refused(&vcf, &asked), message, "{word}");
        }
    }
}

/// The notes under the results, without those that every question has.
fn notes(vcf: &str, args: &[&str]) -> Vec<String> {
    // The usual output needs lookups, and they need a build.
    if vcf.contains("##reference") {
        assert!(super::in_a_page::agrees(&service, vcf, args), "{args:?}");
    }
    let args = [&["vcf", "-", "--no-lookup"], args].concat();
    let said = String::from_utf8(pipe(service, vcf, &args).0.stderr).unwrap();
    let family = [
        "well read",
        "well_read",
        "can't come",
        "affected",
        "--sex",
        "--assembly",
    ];
    let is_ours = |line: &&str| family.iter().any(|word| line.contains(word));
    said.lines().filter(is_ours).map(str::to_owned).collect()
}

const MEANING: &str = "well_read asks all three, but on Y not the mother. It wants quality 20 and depth 6. On a single X or Y, quality 10 and, for a man called without the allele, 3 reads are enough. 20 to 80% of the reads for one of two copies, and for a single X or Y more than 75%, or more than 30% if it is new in the child. At most one read in all of those called without it.";

#[test]
fn a_question_without_well_read_hears_what_it_would_leave_out() {
    let note = |cases: &[Case<'_>], filter: &str, args: &[&str]| {
        let asked = [&["--filter", filter], &TRIO[..], args].concat();
        let said = notes(&file(GRCH38, cases), &asked);
        said.into_iter()
            .filter(|line| !line.contains("can't come"))
            .collect::<Vec<_>>()
    };
    let rows = [
        case("good", [HET, REF, REF], ""),
        case("dad-gq-19", [HET, "0/0:30:19:30,0", REF], ""),
        case("dad-2-reads", [HET, "0/0:30:99:28,2", REF], ""),
        case("dad-without-depth", [HET, "0/0:.:99:30,0", REF], ""),
    ];
    let advice = |line: &str| vec![line.to_owned(), MEANING.to_owned()];
    assert_eq!(
        note(&rows[..3], "new_in_child", &[]),
        advice("3 rows. 2 of them aren't well read: add `and well_read`.")
    );
    assert_eq!(
        note(&rows[..2], "new_in_child", &[]),
        advice("2 rows. 1 of them isn't well read: add `and well_read`.")
    );
    assert_eq!(
        note(&rows[1..2], "new_in_child", &[]),
        advice("1 row. It isn't well read: add `and well_read`.")
    );
    assert_eq!(
        note(&rows, "new_in_child", &[]),
        advice(
            "4 rows. 2 of them aren't well read, and 1 lacks a reading that would tell: add `and well_read`."
        )
    );
    assert_eq!(
        note(&rows[3..], "new_in_child", &[]),
        advice(
            "1 row. It lacks a reading that would tell whether it is well read. `and well_read` leaves it out."
        )
    );
    assert_eq!(
        note(&rows[..3], "new_in_child or both_copies", &[]),
        advice(
            "3 rows. 2 of them aren't well read: put the filter in brackets and add `and well_read`."
        )
    );
    // Nothing to say.
    assert_eq!(note(&rows[..1], "new_in_child", &[]), [""; 0]);
    assert_eq!(note(&rows, "genotype = het", &[]), [""; 0]);
    // The word itself comes with its meaning.
    assert_eq!(note(&rows, "new_in_child and well_read", &[]), [MEANING]);
    // A boy whose single X shows it in half of the reads.
    let boy = [on(X, "x-half", [HET, NONE, HET], "", "")];
    assert_eq!(
        note(&boy, "x_from_mother", &["--sex", "male"]),
        advice("1 row. It isn't well read: add `and well_read`.")
    );
}

const TOO_FEW: &str = " That's too few places to tell whether these are the parents.";
const ODD: &str = " That's more than usual, but too few places to tell: check who is who.";

#[test]
fn the_summary_counts_where_the_child_cannot_come_from_these_parents() {
    let cases = |father: usize| -> Vec<Case<'static>> {
        let fathers = [
            // His own, and a stranger's.
            [HET, REF, HET, HOM, REF, HET, UNCALLED, REF],
            [REF, HOM, HET, REF, HOM, REF, HET, REF],
        ];
        let others = [
            (HET, REF),
            (HET, HET),
            (HOM, HET),
            (HET, REF),
            (REF, HET),
            (REF, REF),
            (HET, REF),
            (REF, REF),
        ];
        let rows = others.iter().zip(fathers[father]);
        rows.map(|((child, mother), father)| case("row", [child, father, mother], ""))
            .collect()
    };
    let count = |cases: &[Case<'_>], args: &[&str]| {
        let args = [&["--filter", "new_in_child"], &TRIO[..], args].concat();
        let vcf = file(GRCH38, cases);
        let family = summary(&ask(&vcf, &args))["family"].clone();
        let line = notes(&vcf, &args)
            .into_iter()
            .find(|line| line.contains("can't come"));
        (
            family["places_not_inherited"].as_u64().unwrap(),
            family["places_checked"].as_u64().unwrap(),
            line,
        )
    };
    let line = |wrong: u64, checked: u64| {
        let noun = if checked == 1 { "place" } else { "places" };
        // None of these has enough of them to be many.
        // Six places are too few to tell, whatever they say.
        let few = if wrong > 0 { ODD } else { TOO_FEW };
        Some(format!(
            "The child's genotype can't come from these parents in {wrong} of {checked} {noun} where it could be checked and one of the three differs from the reference.{few}"
        ))
    };
    assert_eq!(count(&cases(0), &[]), (0, 6, line(0, 6)));
    assert_eq!(count(&cases(1), &[]), (3, 6, line(3, 6)));

    let boy = ["--sex", "male"];
    let girl = ["--sex", "female"];
    for (row, of_boy, of_girl) in [
        // One copy too many for a single X.
        (on(X, "x", [HET, NONE, HET], "", ""), (1, 1), (0, 1)),
        // His father's X isn't his.
        (on(X, "x", [ONE, ONE, REF], "", ""), (1, 1), (1, 1)),
        (on(X, "x", [ONE, UNCALLED, HET], "", ""), (0, 1), (0, 0)),
        (on(Y, "y", [ONE, NONE, UNCALLED], "", ""), (1, 1), (0, 0)),
        (on(Y, "y", [ONE, ONE, UNCALLED], "", ""), (0, 1), (0, 0)),
        // In the end that Y shares with X, a variant can come from the mother.
        (
            on(("chrY", 1_000_000), "end", [HET, REF, HET], "", ""),
            (0, 1),
            (0, 1),
        ),
        (
            on(("chrY", 1_000_000), "end", [HET, REF, REF], "", ""),
            (1, 1),
            (1, 1),
        ),
        // A mixture is nothing odd in a mitochondrion.
        (
            on(("chrM", 9), "m", [HET, REF, REF], "", ""),
            (0, 1),
            (0, 1),
        ),
        (
            on(("chrM", 9), "m", [HOM, HOM, REF], "", ""),
            (1, 1),
            (1, 1),
        ),
        // One parent is enough to see that it can't be.
        (case("row", [HOM, UNCALLED, REF], ""), (1, 1), (1, 1)),
        // The father has ten reference reads despite DP=0.
        (case("row", [HET, "0/0:0:99:10,0", REF], ""), (1, 1), (1, 1)),
        // No read in the child or the father.
        (case("row", ["1/1:0:99:0,0", REF, REF], ""), (0, 0), (0, 0)),
        (case("row", [HET, "0/0:0:9:0,0", REF], ""), (0, 0), (0, 0)),
        (
            Case {
                alts: "A,C",
                ..case(
                    "row",
                    ["1/2:9:9:0,4,5", "0/1:9:9:4,5,0", "0/1:9:9:4,5,0"],
                    "",
                )
            },
            (1, 1),
            (1, 1),
        ),
    ] {
        let rows = [row];
        for (args, (wrong, checked)) in [(boy, of_boy), (girl, of_girl)] {
            let (found, of, said) = count(&rows, &args);
            assert_eq!((found, of), (wrong, checked), "{args:?} {}", rows[0].id);
            let none = "The child's genotype could be checked nowhere against these parents.";
            let wanted = if checked == 0 {
                None
            } else {
                line(wrong, checked)
            };
            assert_eq!(said, wanted, "{none}");
        }
    }
}

/// Many is more than one place in 20, and at least five. Under 25 places a stranger can pass for a
/// parent, and four can be bad luck, so nobody can tell. A page has it as a word.
#[test]
fn the_summary_says_whether_the_places_that_cannot_be_inherited_are_many() {
    let few = " A few such places are usual.";
    let many = " That's many: check who is who.";
    for (wrong, right, word, advice) in [
        (0, 3, "unsure", TOO_FEW),
        (0, 24, "unsure", TOO_FEW),
        (1, 23, "unsure", TOO_FEW),
        (0, 25, "none", ""),
        (1, 24, "few", few),
        (1, 0, "unsure", ODD),
        (4, 0, "unsure", ODD),
        (3, 17, "unsure", ODD),
        (4, 75, "unsure", ODD),
        (4, 76, "few", few),
        (5, 0, "many", many),
        (5, 94, "many", many),
        (5, 95, "few", few),
        (6, 114, "few", few),
        (7, 113, "many", many),
    ] {
        let new = std::iter::repeat_n([HET, REF, REF], wrong);
        let cases: Vec<_> = new
            .chain(std::iter::repeat_n([HET, HET, REF], right))
            .map(|people| case("row", people, ""))
            .collect();
        let vcf = file(GRCH38, &cases);
        let args = [&["--filter", "new_in_child"], &TRIO[..]].concat();
        let family = summary(&ask(&vcf, &args))["family"].clone();
        assert_eq!(family["places_checked"], json!(wrong + right));
        assert_eq!(family["not_inherited"], word, "{wrong} and {right}");
        let said = notes(&vcf, &args);
        let line = said
            .iter()
            .find(|line| line.contains("can't come"))
            .unwrap();
        assert!(line.ends_with(&format!("the reference.{advice}")), "{line}");
    }
    // Nothing could be checked.
    let vcf = file(GRCH38, &[case("row", [HET, UNCALLED, REF], "")]);
    let args = [&["--filter", "new_in_child"], &TRIO[..]].concat();
    let family = &summary(&ask(&vcf, &args))["family"];
    assert_eq!(family["places_checked"], 0);
    assert_eq!(family["not_inherited"], Value::Null);
}

#[test]
fn the_summary_says_what_is_missing_for_x_and_y() {
    let rows = |place| {
        [
            on(place, "row", [ONE, NONE, HET], "", ""),
            case("new", [HET, REF, REF], ""),
        ]
    };
    let said = |header: &str, place, args: &[&str]| {
        let args = [&["--filter", "new_in_child and well_read"], &TRIO[..], args].concat();
        let vcf = file(header, &rows(place));
        let summary = summary(&ask(&vcf, &args));
        let family = summary["family"]["notes"].clone();
        let needs = summary["family"]["needs"].to_string();
        let mut said = notes(&vcf, &args);
        for (word, need) in [
            ("--sex male or", "sex"),
            ("--assembly GRCh38 or", "assembly"),
        ] {
            let is_said = said.iter().any(|line| line.contains(word));
            assert_eq!(needs.contains(need), is_said, "{needs}");
        }
        said.retain(|line| line != MEANING && !line.contains("can't come"));
        assert_eq!(
            json!(said),
            if family.is_null() { json!([]) } else { family }
        );
        said
    };
    let sex = "On X and Y the answers depend on the child's sex: add --sex male or --sex female.";
    let build = "The ends that X and Y share lie elsewhere on each genome build: add --assembly GRCh38 or --assembly GRCh37.";
    assert_eq!(said(GRCH38, X, &[]), [sex]);
    assert_eq!(said(GRCH38, Y, &[]), [sex]);
    assert_eq!(said(GRCH38, X, &["--sex", "male"]), [""; 0]);
    assert_eq!(said(GRCH38, ("chr3", 5), &[]), [""; 0]);
    assert_eq!(said("", ("X", 2_700_000), &["--sex", "male"]), [build]);
    assert_eq!(said("", X, &["--sex", "male"]), [""; 0]);
    let args = ["--sex", "male", "--assembly", "GRCh38"];
    assert_eq!(said("", ("X", 2_700_000), &args), [""; 0]);
}

/// The words assume that both parents are healthy.
#[test]
fn an_affected_parent_comes_with_the_filter_for_that() {
    let vcf = file(GRCH38, ANYWHERE);
    let said = |father: u8, mother: u8| {
        let ped = PedFile::new(&format!(
            "F KID DAD MUM 2 2\nF DAD 0 0 1 {father}\nF MUM 0 0 2 {mother}\n"
        ));
        let args = [
            "--filter",
            "new_in_child and well_read",
            "--ped",
            ped.path(),
        ];
        let mut said = notes(&vcf, &args);
        said.retain(|line| line.contains("affected"));
        let family = summary(&ask(&vcf, &args))["family"]["notes"].clone();
        assert_eq!(
            family,
            if said.is_empty() {
                Value::Null
            } else {
                json!(said)
            }
        );
        said
    };
    let note = |who: &str, filter: &str| {
        format!(
            "The PED file marks the {who} as affected, and new_in_child, both_copies and x_from_mother assume healthy parents. For a variant from the {who}: {filter}"
        )
    };
    let from_mother =
        "child.genotype in (het, hom) and mother.genotype in (het, hom) and father.genotype = ref";
    let from_father =
        "child.genotype in (het, hom) and father.genotype in (het, hom) and mother.genotype = ref";
    assert_eq!(said(1, 1), [""; 0]);
    assert_eq!(said(1, 2), [note("mother", from_mother)]);
    assert_eq!(said(2, 1), [note("father", from_father)]);
    let both = "child.genotype in (het, hom) and father.genotype in (het, hom)";
    assert_eq!(
        said(2, 2),
        [
            note("father", both),
            note("mother", &both.replace("father", "mother"))
        ]
    );
    let ped = PedFile::new("F KID DAD MUM 2 2\n");
    let args = ["--filter", from_mother, "--ped", ped.path()];
    assert_eq!(found(&vcf, &args), ["mums", "carrier-mum"]);
}

/// Nobody who asks something else sees any of this.
#[test]
fn a_question_without_these_words_is_answered_as_before() {
    let vcf = file(GRCH38, ANYWHERE);
    let args = [
        &["--filter", "genotype = het and father.genotype = ref"],
        &TRIO[..],
    ]
    .concat();
    assert_eq!(summary(&ask(&vcf, &args))["family"], Value::Null);
    assert_eq!(notes(&vcf, &args), [""; 0]);
}

/// On autosomes `new_in_child and genotype = het` keeps one-copy variants only, but a boy's single
/// copy on X or Y and a homoplasmic call on MT read as `hom`, while `or chromosome in (X, Y, MT)`
/// would keep two new copies in PAR and on a girl's X. Both `hgvs filter-fields` and docs/details.md must
/// state that honestly rather than claiming one line matches GATK and slivar everywhere.
#[test]
fn new_in_child_and_genotype_het_on_boy_and_girl_matches_docs() {
    let par_x = ("chrX", 100_000);
    let par_y = ("chrY", 100_000);
    let mt = ("chrM", 3243);
    let cases = [
        case("auto-het", [HET, REF, REF], ""),
        case("auto-hom", [HOM, REF, REF], ""),
        on(par_x, "par-x-het", [HET, REF, REF], "", ""),
        on(par_x, "par-x-hom", [HOM, REF, REF], "", ""),
        on(par_y, "par-y-het", [HET, REF, REF], "", ""),
        on(par_y, "par-y-hom", [HOM, REF, REF], "", ""),
        on(X, "x-hap", [ONE, NONE, REF], "", ""),
        on(X, "x-hom", [HOM, NONE, REF], "", ""),
        on(X, "x-het", [HET, NONE, REF], "", ""),
        on(Y, "y-hap", [ONE, NONE, UNCALLED], "", ""),
        on(Y, "y-hom", [HOM, NONE, UNCALLED], "", ""),
        on(mt, "mt-hap", [ONE, NONE, REF], "", ""),
        on(mt, "mt-hom", [HOM, NONE, REF], "", ""),
        on(mt, "mt-het", [HET, NONE, REF], "", ""),
    ];
    let vcf = file(GRCH38, &cases);
    let kept = |sex: &str, filter: &str| {
        let args = [&["--sex", sex, "--filter", filter], &TRIO[..]].concat();
        found(&vcf, &args)
    };

    assert_eq!(
        kept("male", "new_in_child"),
        [
            "auto-het",
            "auto-hom",
            "par-x-het",
            "par-x-hom",
            "par-y-het",
            "par-y-hom",
            "x-hap",
            "x-hom",
            "x-het",
            "y-hap",
            "y-hom",
            "mt-hap",
            "mt-hom",
            "mt-het",
        ]
    );
    assert_eq!(
        kept("female", "new_in_child"),
        [
            "auto-het",
            "auto-hom",
            "par-x-het",
            "par-x-hom",
            "par-y-het",
            "par-y-hom",
            "x-hap",
            "x-hom",
            "x-het",
            "mt-hap",
            "mt-hom",
            "mt-het",
        ]
    );

    // `genotype = het` drops a boy's haploid/hom X and Y calls and homoplasmic MT calls.
    let het_only = ["auto-het", "par-x-het", "par-y-het", "x-het", "mt-het"];
    assert_eq!(kept("male", "new_in_child and genotype = het"), het_only);
    assert_eq!(kept("female", "new_in_child and genotype = het"), het_only);

    // Widening by chromosome wrongly keeps diploid 1/1 in PAR (both sexes) and on a girl's X.
    let wide = "new_in_child and (genotype = het or chromosome in (X, Y, MT))";
    assert!(kept("male", wide).contains(&"par-x-hom".to_owned()));
    assert!(kept("female", wide).contains(&"x-hom".to_owned()));

    let fields = super::super::command()
        .args(["filter-fields"])
        .output()
        .unwrap();
    assert!(fields.status.success());
    let help = String::from_utf8(fields.stdout).unwrap();
    let line = help
        .lines()
        .find(|line| line.starts_with("new_in_child"))
        .unwrap();
    let details = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/details.md"),
    )
    .unwrap();
    let bullet = details
        .lines()
        .find(|line| line.contains("Two new copies are new as well"))
        .unwrap();
    for (where_name, text) in [("filter-fields", line), ("docs/details.md", bullet)] {
        assert!(
            !text.contains("For theirs, write new_in_child and genotype = het")
                && !text.contains("gives theirs")
                && !text.contains("no single filter line"),
            "{where_name} still makes unproven claim: {text}"
        );
        assert!(
            text.contains("autosomes")
                && text.contains("X or Y")
                && text.contains("MT")
                && text.contains("hom"),
            "{where_name} must state the X, Y and MT limit: {text}"
        );
    }
}
