//! Conditions on how common a variant is in gnomAD's exomes.
//!
//! `gnomad.json` holds what the service says about each allele of the files here. The counts
//! are copied from gnomAD's public exome rows, release 4.1, and `hemizygotes` is its XY count where
//! it marks the place as outside the shared ends of X and Y. The files hold real alleles of an
//! invented person.

use super::{asked, command, ids, in_a_page, lookups, pipe, row_of, rows, summary};
use hgvs_loopback::Call;
use serde_json::{Map, Value, json};
use std::process::Output;
use std::sync::LazyLock;

const ONE_EXOME: &str = include_str!("one-exome.vcf");
const TINY_HIGHEST_GROUP: &str = include_str!("tiny-highest-group.vcf");
const ONE_X_ONE_Y: &str = include_str!("one-x-one-y.vcf");
/// Two alleles that hardly anyone was read for in the groups that gnomAD compares, among others.
const HARDLY_READ: &str = include_str!("hardly-read.vcf");
const RARE: &str = "gnomad_max_af < 0.01 or gnomad_max_an < 2000";

const NOT_HELD: &str = "This service holds no gnomAD counts for this chromosome";
const SHALLOW: &str = "gnomAD read too few people well enough here";
const FEW_PEOPLE: &str = "gnomAD lists the change, but read only 50 people well enough here";
const FEW_COMPARED: &str = "gnomAD read hardly anyone in the groups that it compares";

static GNOMAD: LazyLock<Map<String, Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("gnomad.json")).unwrap());

type Reply = (u16, String, Vec<(String, String)>);

/// A service that holds gnomAD for GRCh38 alone.
pub(super) fn service(call: &Call) -> Reply {
    with_gnomad(call, &lookups::service)
}

/// The same with someone else's names and ClinVar records.
pub(super) fn with_gnomad(call: &Call, others: in_a_page::Service<'_>) -> Reply {
    if call.path.ends_with("/info") {
        return (200, info().to_string(), Vec::new());
    }
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let fields = body["fields"].as_array().unwrap().iter();
    let fields: Vec<_> = fields.map(|field| field.as_str().unwrap()).collect();
    let (status, reply, headers) = in_a_page::complete(others, call);
    let mut reply: Value = serde_json::from_str(&reply).unwrap();
    reply["assembly"] = body["assembly"].clone();
    if !fields.iter().any(|field| is_under("gnomad", field)) {
        return (status, reply.to_string(), headers);
    }
    if body["assembly"] != "GRCh38" {
        let error = json!({"error": {"code": "source_unavailable", "message": "The selected source is unavailable for this input."}});
        return (422, error.to_string(), headers);
    }
    reply["releases"]["gnomad"] = json!("4.1 exomes");
    for row in reply["results"].as_array_mut().unwrap() {
        if row["status"] == "ok" {
            let variant = row["input"].as_str().unwrap();
            let none = json!({"status": "not_covered", "reason": "This service holds no gnomAD counts for this chromosome"});
            let mut known = GNOMAD.get(row_of(variant)).cloned().unwrap_or(none);
            // The service always includes the marks that qualify a count.
            known.as_object_mut().unwrap().retain(|key, _| {
                let path = format!("gnomad.{key}");
                matches!(key.as_str(), "status" | "warnings" | "reason")
                    || fields.iter().any(|field| is_under(field, &path))
            });
            row["gnomad"] = known;
        }
    }
    (200, reply.to_string(), headers)
}

fn is_under(parent: &str, path: &str) -> bool {
    let rest = path.strip_prefix(parent);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

fn info() -> Value {
    let build = |name: &str, sources: &[&str]| {
        let release = |source: &&str| ((*source).to_owned(), json!("test"));
        let releases: Map<_, _> = sources.iter().map(release).collect();
        let fields: Vec<_> = sources.iter().map(|source| format!("{source}.x")).collect();
        json!({"name": name, "sources": sources, "fields": fields, "releases": releases, "catalogs": ["refseq"], "transcript_ranking": true})
    };
    json!({
        "version": "0.1.0", "transports": ["json"],
        "assemblies": [build("GRCh38", &["names", "clinvar", "gnomad"]), build("GRCh37", &["names", "clinvar"])],
        "limits": {"max_batch_size": 500, "max_hgvs_len": 1000, "max_indel_span": 100_000, "max_literal_insert_len": 10_000, "max_body_bytes": 1_048_576}
    })
}

/// The command's answer. A web page must give the same.
fn run(vcf: &str, args: &[&str]) -> (Output, Vec<Call>) {
    in_a_page::agrees(&service, vcf, args);
    let form: &[_] = if args.contains(&"--columns") {
        &["--tsv", "vcf", "-"]
    } else {
        &["--json", "vcf", "-"]
    };
    let (out, calls) = pipe(service, vcf, &[form, args].concat());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
    (out, calls)
}

/// The names of the rows that a filter keeps, once for each allele.
fn kept(vcf: &str, filter: &str) -> String {
    let (out, _) = run(vcf, &["--columns", "id", "--filter", filter]);
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines().skip(1).collect::<Vec<_>>().join(" ")
}

#[test]
fn leaves_out_the_common_variants_and_keeps_every_rare_one() {
    let line = format!("gq >= 20 and ({RARE})");
    let (out, calls) = run(ONE_EXOME, &["--fields", "gnomad", "--filter", &line]);
    assert_eq!(
        ids(&out).join(" "),
        "ROW_ZERO ROW_FINN ROW_UNSEEN ROW_INSERTED ROW_TWO ROW_FEW"
    );
    assert_eq!(
        rows(&out)[4]["matched"],
        json!(["A"]),
        "three in four have the other allele of that row"
    );
    assert_eq!(
        asked(&calls),
        [json!([
            "chr1|942934|G|T",
            "chr7|117559401|G|A",
            "chr7|117559420|G|T",
            "chr7|117559590|ATCT|A",
            "chr17|7669496|C|T",
            "chr17|7669497|T|G",
            "chr17|7670501|T|TG",
            "chr17|7675397|T|C",
            "chr17|7676154|G|A",
            "chr17|7676154|G|C",
            "chr17|7686806|A|G"
        ])],
        "the file goes first"
    );
    assert_eq!(
        summary(&out),
        json!({"rows_read": 11, "rows_kept": 6, "rows_unknown": 2, "alleles_matched": 6, "alleles_unknown": 2, "alleles_unknown_reasons": {"a value is missing": 2}, "alleles_looked_up": 11,
            "alleles_not_looked_up": 0, "alleles_refused": 0, "alleles_not_carried": 0,
            "alleles_skipped_by_filter": 1,
            "alleles_in_gnomad": {"seen": 7, "zero": 1, "not_seen": 1, "not_covered": 2},
            "gnomad_cannot_say": {"alleles": 2, "filter": "gq >= 20 and gnomad_max_af = missing", "reasons": {NOT_HELD: 1, SHALLOW: 1}}})
    );
}

#[test]
fn the_notes_say_what_gnomad_could_not_tell_and_what_it_never_saw() {
    let notes = |filter: &str| {
        let (out, _) = pipe(service, ONE_EXOME, &["vcf", "-", "--filter", filter]);
        let text = String::from_utf8(out.stderr).unwrap();
        let lines = text.lines().filter(|line| line.contains("gnomAD"));
        lines.map(str::to_owned).collect::<Vec<_>>()
    };
    let cannot_say = |finds: &str| {
        format!(
            "gnomAD can't say how common 2 of the alleles looked up are, so the filter left them out. {finds} finds them. Reasons: {NOT_HELD} (1), {SHALLOW} (1)."
        )
    };
    let not_seen = "gnomAD never saw 1 of the alleles looked up, which counts as a frequency of 0. gnomad = not_seen finds it.";
    assert_eq!(
        notes(RARE),
        [&cannot_say("gnomad_max_af = missing"), not_seen]
    );
    // This one rules both out, and no row is unknown.
    assert_eq!(
        notes("gnomad = seen"),
        [&cannot_say("gnomad = not_covered"), not_seen]
    );
    assert_eq!(
        notes("chromosome = 17 and gnomad_max_af < 0.01"),
        [
            &format!(
                "gnomAD can't say how common 1 of the alleles looked up is, so the filter left it out. chromosome = 17 and gnomad_max_af = missing finds it. Reason: {SHALLOW}."
            ),
            not_seen
        ]
    );
    assert!(notes("chromosome = 7 and gnomad_max_af < 0.01").is_empty());
    assert!(
        notes("clinvar = missing").is_empty(),
        "nobody asked about it"
    );
}

/// The same service, where ClinVar calls all but one variant something close to pathogenic.
fn with_clinvar(call: &Call) -> Reply {
    let known = |variant: &str| {
        let text = match variant {
            "chr17|7669497|T|G" => "Pathogenic",
            _ => "Pathogenic/Likely pathogenic",
        };
        json!({"names": [], "clinvar": {"records": [lookups::record(1, "germline", text, lookups::TWO_STARS)]}})
    };
    with_gnomad(call, &|call| lookups::reply_to(call, &known))
}

#[test]
fn the_note_on_related_classifications_leaves_the_frequency_alone() {
    let wanted = ["#", "ROW_FINN", "ROW_COMMON", "ROW_SHALLOW", "ROW_UNSEEN"];
    let lines = ONE_EXOME.lines();
    let lines = lines.filter(|line| wanted.iter().any(|name| line.contains(name)));
    let vcf: String = lines.map(|line| format!("{line}\n")).collect();
    let ask = |filter: &str| {
        let args = ["--columns", "id", "--filter", filter];
        in_a_page::agrees(&with_clinvar, &vcf, &args);
        let said =
            |form: &[&str], args: &[&str]| pipe(with_clinvar, &vcf, &[form, args].concat()).0;
        let rows = said(&["--tsv", "vcf", "-"], &args).stdout;
        let notes = said(&["vcf", "-"], &["--filter", filter]).stderr;
        (
            String::from_utf8(rows).unwrap(),
            String::from_utf8(notes).unwrap(),
        )
    };
    // One variant is common, and nobody knows about another. `has` wouldn't bring back either.
    let (rows, notes) = ask("clinvar = \"Pathogenic\" and gnomad_max_af < 0.01");
    assert_eq!(rows, "id\nROW_UNSEEN\n");
    let note = "1 row was left out with a related ClinVar classification, \"Pathogenic/Likely pathogenic\". To see it, write has in place of = or in, as in clinvar has \"Pathogenic\".\n";
    assert!(notes.contains(note), "{notes}");
    assert!(!notes.contains("can't say"), "{notes}");
    let (rows, notes) = ask("clinvar has \"Pathogenic\" and gnomad_max_af < 0.01");
    assert_eq!(rows, "id\nROW_FINN\nROW_UNSEEN\n");
    assert!(!notes.contains("related"), "{notes}");
    // Now the frequency is all that keeps the last one out.
    let note = format!(
        "gnomAD can't say how common 1 of the alleles looked up is, so the filter left it out. clinvar has \"Pathogenic\" and gnomad_max_af = missing finds it. Reason: {SHALLOW}.\n"
    );
    assert!(notes.contains(&note), "{notes}");
}

#[test]
fn a_common_variant_is_never_rare_because_gnomads_highest_group_is_tiny() {
    assert_eq!(kept(TINY_HIGHEST_GROUP, RARE), "ROW_FEW");
    let common = "gnomad_max_af >= 0.01 and gnomad_max_an >= 2000";
    assert_eq!(
        kept(TINY_HIGHEST_GROUP, common),
        "ROW_7_55019062 ROW_7_55110006 ROW_7_55180795 ROW_7_140740273 ROW_7_140783603 ROW_7_140799012 ROW_17_7668783 ROW_17_7668836 ROW_17_7675397 ROW_17_7676336 ROW_17_43067255 ROW_17_43119276"
    );
}

/// 264 copies in 14,748 alleles, and 14,558 of those are Finnish. The six groups that gnomAD
/// compares have 102 alleles together and no copy.
#[test]
fn any_group_sorts_and_filters_on_the_number_before_rounding() {
    let columns = "id,gnomad_any_group_af,gnomad_any_group";
    let (out, _) = run(
        HARDLY_READ,
        &[
            "--columns",
            columns,
            "--filter",
            "gnomad_any_group_af > 0.018",
            "--sort",
            "gnomad_any_group_af desc",
        ],
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "id\tgnomad_any_group_af\tgnomad_any_group\n\
         ROW_ON_X\t0.020498\teas\nROW_LEFT_OUT\t0.0180657\tfin\n"
    );
    assert_eq!(kept(HARDLY_READ, "gnomad_any_group = fin"), "ROW_LEFT_OUT");
    assert_eq!(kept(HARDLY_READ, "gnomad_any_group_af > 0.03"), "");
}

#[test]
fn no_copy_among_almost_nobody_is_no_frequency() {
    let columns = "id,gnomad,gnomad_max_af,gnomad_max_group,gnomad_max_an,gnomad_af,gnomad_hom,gnomad_left_out_af";
    let (out, _) = run(HARDLY_READ, &["--columns", columns]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        text.lines().skip(1).collect::<Vec<_>>(),
        [
            "ROW_ELSEWHERE\tnot_covered\t\t\t\t\t\t",
            "ROW_ZERO\tzero\t0\t\t\t0\t0\t0",
            "ROW_LEFT_OUT\tseen\ttoo few read\ttoo few read\ttoo few read\t0.0179007\t2\t0.0180657",
            "ROW_SHALLOW\tnot_covered\t\t\t\t\t\t",
            "ROW_FEW\tseen\t0.0769231\tafr\t26\t0.00584795\t0\t0",
            "ROW_HARDLY_READ\tnot_covered\t\t\t\t\t\t",
            "ROW_ON_X\tseen\t0.020498\teas\t30198\t0.000588486\t8\t0.000260654",
        ]
    );
    // A page takes a cell for the number, so there it stays empty. gnomAD's answer tells the two
    // apart, and `none` stands where nobody in gnomAD has the variant.
    let ask = json!({"columns": ["id", "gnomad", "gnomad_max_af", "gnomad_max_an", "gnomad_af"]});
    let mut page = in_a_page::Page::open(&service, HARDLY_READ, &ask).unwrap();
    assert_eq!(
        page.cells()[..4],
        [
            json!(["ROW_ELSEWHERE", "not_covered", "", "", ""]),
            json!(["ROW_ZERO", "zero", "0", "", "0"]),
            json!(["ROW_LEFT_OUT", "seen", "", "", "0.0179007"]),
            json!(["ROW_SHALLOW", "not_covered", "", "", ""]),
        ]
    );
    let ask = json!({"columns": ["id", "gnomad_af"]});
    let mut page = in_a_page::Page::open(&service, HARDLY_READ, &ask).unwrap();
    assert_eq!(page.cells()[0], json!(["ROW_ELSEWHERE", ""]));
    // Without gnomAD's own answer, each number says it.
    let (out, _) = run(HARDLY_READ, &["--columns", "id,gnomad_af"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.starts_with("id\tgnomad_af\nROW_ELSEWHERE\tnot covered\nROW_ZERO\t0\n"),
        "{text}"
    );
    assert_eq!(kept(HARDLY_READ, RARE), "ROW_ZERO ROW_FEW");
    assert_eq!(
        kept(HARDLY_READ, "gnomad_max_af = missing"),
        "ROW_ELSEWHERE ROW_LEFT_OUT ROW_SHALLOW ROW_HARDLY_READ"
    );
}

/// Nobody may lose a candidate without a word, so the summary has the filter that shows them.
#[test]
fn what_gnomad_cannot_say_is_counted_with_the_filter_that_shows_it() {
    for (filter, finds, lost) in [
        (
            &*format!("gq >= 20 and ({RARE})"),
            "gq >= 20 and gnomad_max_af = missing",
            "ROW_ELSEWHERE ROW_LEFT_OUT ROW_HARDLY_READ",
        ),
        (
            "(gq < 50 or chromosome = 7) and not gnomad_max_af >= 0.01 and clinvar = missing",
            "(gq < 50 or chromosome = 7) and clinvar = missing and gnomad_max_af = missing",
            "ROW_LEFT_OUT ROW_SHALLOW",
        ),
        // The frequency in everybody is known, whatever the groups are.
        (
            "gnomad_af < 0.01",
            "gnomad = not_covered",
            "ROW_ELSEWHERE ROW_SHALLOW ROW_HARDLY_READ",
        ),
        (
            "gnomad = seen and gq >= 20",
            "gq >= 20 and gnomad = not_covered",
            "ROW_ELSEWHERE ROW_HARDLY_READ",
        ),
    ] {
        let (out, _) = run(HARDLY_READ, &["--filter", filter]);
        let said = &summary(&out)["gnomad_cannot_say"];
        assert_eq!(said["filter"], finds, "{filter}");
        assert_eq!(said["filter_finds_others"], Value::Null, "{filter}");
        assert_eq!(kept(HARDLY_READ, finds), lost, "{filter}");
        assert_eq!(said["alleles"], lost.split(' ').count(), "{filter}");
    }
    let (out, _) = run(HARDLY_READ, &["--filter", RARE]);
    assert_eq!(
        summary(&out)["gnomad_cannot_say"]["reasons"],
        json!({NOT_HELD: 1, SHALLOW: 1, FEW_PEOPLE: 1, FEW_COMPARED: 1})
    );
    // Each row that it finds says why.
    let found = rows(&out_of("gnomad = not_covered"));
    assert_eq!(
        found[2]["alts"][0]["result"]["gnomad"]["reason"],
        FEW_PEOPLE
    );
}

fn out_of(filter: &str) -> Output {
    run(HARDLY_READ, &["--filter", filter]).0
}

/// A condition of the file's own may stand in the same brackets, or another number may decide.
/// Then no short filter finds those alone, and the note says so.
#[test]
fn the_note_admits_that_its_filter_finds_others_too() {
    for (filter, lost, found) in [
        (
            "gq < 20 or gnomad_max_af < 0.01",
            "ROW_ELSEWHERE ROW_LEFT_OUT ROW_HARDLY_READ",
            "ROW_ELSEWHERE ROW_LEFT_OUT ROW_SHALLOW ROW_HARDLY_READ",
        ),
        (
            "gnomad_max_af < 0.01 or gnomad_af < 0.1",
            "ROW_ELSEWHERE ROW_SHALLOW ROW_HARDLY_READ",
            "ROW_ELSEWHERE ROW_LEFT_OUT ROW_SHALLOW ROW_HARDLY_READ",
        ),
    ] {
        let out = out_of(filter);
        let said = &summary(&out)["gnomad_cannot_say"];
        assert_eq!(said["alleles"], lost.split(' ').count(), "{filter}");
        assert_eq!(said["filter_finds_others"], true, "{filter}");
        assert_eq!(said["filter"], "gnomad_max_af = missing", "{filter}");
        assert_eq!(kept(HARDLY_READ, "gnomad_max_af = missing"), found);
        let (out, _) = pipe(service, HARDLY_READ, &["vcf", "-", "--filter", filter]);
        let notes = String::from_utf8(out.stderr).unwrap();
        let line =
            "so the filter left them out. gnomad_max_af = missing finds them, and others too.";
        assert!(notes.contains(line), "{notes}");
    }
    // Whoever asks for them, or for no frequency, loses none.
    for filter in ["gnomad_max_af = missing", "clinvar = missing"] {
        let said = &summary(&out_of(filter))["gnomad_cannot_say"];
        assert!(said.is_null() || said["alleles"] == 0, "{filter}: {said}");
    }
    let args = ["vcf", "-", "--keep-unknown", "--filter", RARE];
    let notes = String::from_utf8(pipe(service, HARDLY_READ, &args).0.stderr).unwrap();
    assert!(
        notes.contains("gnomAD can't say how common 4 of the alleles looked up are. gnomad_max_af = missing finds them. Reasons: "),
        "{notes}"
    );
}

#[test]
fn a_table_shows_where_each_number_comes_from() {
    let columns = "id,alt,gnomad,gnomad_max_af,gnomad_max_group,gnomad_max_an,gnomad_af,gnomad_hom,gnomad_left_out_af";
    let (out, calls) = run(ONE_EXOME, &["--columns", columns]);
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<_> = text.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "ROW_ELSEWHERE\tT\tnot_covered\t\t\t\t\t\t",
            "ROW_ZERO\tA\tzero\t0\t\t\t0\t0\t0",
            "ROW_FINN\tT\tseen\t0\t\t\t0.000000906643\t0\t0.0000191681",
            "ROW_COMMON\tA\tseen\t0.0149816\tnfe\t1110560\t0.0123531\t57\t0.0100921",
            "ROW_SHALLOW\tT\tnot_covered\t\t\t\t\t\t",
            "ROW_UNSEEN\tG\tnot_seen\t0\t\t\t0\t0\t0",
            "ROW_INSERTED\tTG\tseen\t0.0000825191\tsas\t60592\t0.00000818604\t0\t0",
            "ROW_TINY_GROUP\tC\tseen\t0.0892498\tsas\t5972\t0.0823291\t6\t0.078744",
            "ROW_TWO\tA\tseen\t0.000000899277\tnfe\t1112004\t0.000000684196\t0\t0",
            "ROW_TWO\tC\tseen\t0.74774\tnfe\t1111994\t0.716318\t380188\t0.732571",
            "ROW_LOWGQ\tC\tseen\t0.74774\tnfe\t1111994\t0.716318\t380188\t0.732571",
            "ROW_FEW\tG\tseen\t0.0769231\tafr\t26\t0.00584795\t0\t0",
        ]
    );
    let body: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(
        body["fields"],
        json!([
            "gnomad.status",
            "gnomad.groups",
            "gnomad.frequency",
            "gnomad.homozygotes",
            // What makes a frequency doubtful comes with it.
            "gnomad.warnings"
        ])
    );
}

#[test]
fn each_word_works_alone() {
    // Exactly at the limit of the first two.
    for (filter, wanted) in [
        (
            "gnomad_max_af < 0.0149816",
            "ROW_ZERO ROW_FINN ROW_UNSEEN ROW_INSERTED ROW_TWO",
        ),
        (
            "gnomad_max_af <= 0.0149816",
            "ROW_ZERO ROW_FINN ROW_COMMON ROW_UNSEEN ROW_INSERTED ROW_TWO",
        ),
        ("gnomad_max_an < 2000", "ROW_FEW"),
        (
            "gnomad_af >= 0.01",
            "ROW_COMMON ROW_TINY_GROUP ROW_TWO ROW_LOWGQ",
        ),
        (
            "gnomad_hom > 0",
            "ROW_COMMON ROW_TINY_GROUP ROW_TWO ROW_LOWGQ",
        ),
        (
            "gnomad_max_group = NFE",
            "ROW_COMMON ROW_TWO ROW_TWO ROW_LOWGQ",
        ),
        ("gnomad_max_af = 0 and gnomad_left_out_af > 0", "ROW_FINN"),
        ("gnomad in (zero, not_seen)", "ROW_ZERO ROW_UNSEEN"),
        ("gnomad_max_af = missing", "ROW_ELSEWHERE ROW_SHALLOW"),
    ] {
        assert_eq!(kept(ONE_EXOME, filter), wanted, "{filter}");
    }
}

#[test]
fn people_with_one_x_have_a_count_of_their_own() {
    let columns = ["--columns", "id,gnomad_hom,gnomad_hemi"];
    let (out, _) = run(ONE_X_ONE_Y, &columns);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "id\tgnomad_hom\tgnomad_hemi\n\
         ROW_COMMON\t57\t\n\
         ROW_UNSEEN\t0\t0\n\
         ROW_SHARED_END\t29\t\n\
         ROW_ON_X\t8\t206\n\
         ROW_ON_Y\t0\t2036\n"
    );
    let few = "gnomad_hemi < 500";
    assert_eq!(kept(ONE_X_ONE_Y, few), "ROW_UNSEEN ROW_ON_X");
    assert_eq!(
        kept(ONE_X_ONE_Y, &format!("{few} or gnomad_hemi = missing")),
        "ROW_COMMON ROW_UNSEEN ROW_SHARED_END ROW_ON_X"
    );
}

/// The service before it knew the field at `path`. Asked for the field by name it refuses. Asked
/// for a parent it leaves the field out, and says nothing.
fn before(path: &'static str) -> impl Fn(&Call) -> Reply + Send + Sync + Copy {
    fn drop_field(value: &mut Value, path: &[&str]) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(|item| drop_field(item, path)),
            Value::Object(map) => match path {
                [name] => drop(map.remove(*name)),
                [name, rest @ ..] => {
                    if let Some(value) = map.get_mut(*name) {
                        drop_field(value, rest);
                    }
                }
                [] => {}
            },
            _ => {}
        }
    }
    move |call| {
        if call.body.contains(&format!("\"{path}\"")) {
            let error = json!({"error": {"code": "invalid_input", "message": format!("Unknown field: {path}")}});
            return (422, error.to_string(), Vec::new());
        }
        let (status, body, headers) = service(call);
        let mut body: Value = serde_json::from_str(&body).unwrap();
        let path: Vec<_> = path.split('.').collect();
        drop_field(&mut body["results"], &path);
        (status, body.to_string(), headers)
    }
}

/// Every word whose value a reply may lack, because gnomAD, ClinVar or the change has none.
const MAY_LACK: [(&str, &str); 7] = [
    ("gnomad_hemi", "gnomad.hemizygotes"),
    ("gnomad_hom", "gnomad.homozygotes"),
    ("gnomad_af", "gnomad.frequency"),
    ("consequence", "names.consequence"),
    ("protein", "names.protein.hgvs_p"),
    (
        "clinvar_stars",
        "clinvar.records.classifications.review_status",
    ),
    (
        "clinvar_tumor_stars",
        "clinvar.records.classifications.review_status",
    ),
];

#[test]
fn a_service_that_does_not_know_a_value_never_passes_for_one_that_has_none() {
    for (word, path) in MAY_LACK {
        let service = before(path);
        let message = format!("Unknown field: {path}");
        let filter = format!("{word} = missing");
        let whole = "names,clinvar,gnomad";
        let mut questions: Vec<Vec<&str>> = vec![
            vec!["--tsv", "vcf", "-", "--columns", "id", "--filter", &filter],
            vec!["--tsv", "vcf", "-", "--columns", word],
            vec!["vcf", "-", "--filter", &filter],
            vec!["--json", "vcf", "-", "--filter", &filter],
            vec!["--json", "vcf", "-", "--fields", whole, "--filter", &filter],
        ];
        // A sort needs one value for each row.
        let sorts = !matches!(word, "consequence" | "protein");
        if sorts {
            questions.push(vec!["--json", "vcf", "-", "--sort", word]);
            questions.push(vec![
                "--json", "vcf", "-", "--fields", whole, "--sort", word,
            ]);
        }
        for args in questions {
            let (out, _) = pipe(service, ONE_X_ONE_Y, &args);
            let said = String::from_utf8_lossy(&out.stderr);
            assert_ne!(out.status.code(), Some(0), "{args:?}: {said}");
            assert!(said.contains(&message), "{args:?}: {said}");
        }
        let mut asks = vec![
            json!({"filter": filter}),
            json!({"filter": "pass", "columns": ["id", word]}),
        ];
        if sorts {
            asks.push(json!({"sort": word}));
        }
        for ask in asks {
            let mut page = in_a_page::Page::start(&service, ONE_X_ONE_Y, &ask, None).unwrap();
            page.read().unwrap();
            if ask["columns"].is_array() {
                page.wait(&json!({"do": "page", "from": 0, "count": 25}))
                    .unwrap();
            }
            parts(&mut page);
            assert_eq!(page.progress()["held"]["message"], message, "{ask}");
        }
    }
}

/// The list for a column's header reads that column although no condition names it. A reply that was
/// never asked for the value doesn't show that a variant has none.
#[test]
fn the_list_for_a_header_never_takes_a_value_that_nobody_asked_for_as_missing() {
    let list = json!({"do": "choices", "field": "gnomad_hemi"});
    let ask = json!({"filter": "gnomad_hom >= 0"});
    for service in [
        &before("gnomad.hemizygotes") as in_a_page::Service<'_>,
        &service,
    ] {
        let mut page = in_a_page::Page::open(service, ONE_X_ONE_Y, &ask).unwrap();
        let found = page.wait(&list).unwrap();
        assert_eq!([&found["missing"], &found["range"]], [&Value::Null; 2]);
    }
    let ask = json!({"filter": "gnomad_hom >= 0 and gnomad_hemi >= 0"});
    let mut page = in_a_page::Page::open(&service, ONE_X_ONE_Y, &ask).unwrap();
    let found = page.wait(&list).unwrap();
    assert_eq!(found["missing"], 2);
    assert_eq!(found["range"], json!({"from": 0.0, "to": 2036.0}));
}

#[test]
fn the_other_words_work_without_the_count_of_people_with_one_x() {
    let older = before("gnomad.hemizygotes");
    for word in ["gnomad_max_af", "gnomad_af", "gnomad_hom"] {
        let filter = format!("{word} > 0 or gnomad = zero");
        assert!(in_a_page::agrees(
            &older,
            ONE_X_ONE_Y,
            &["--filter", &filter]
        ));
        let (out, _) = pipe(
            older,
            ONE_X_ONE_Y,
            &["--json", "vcf", "-", "--filter", &filter],
        );
        assert_eq!(out.status.code(), Some(0), "{word}");
    }
}

/// `gnomad.frequency` alone is empty for a variant that nobody has and for one that gnomAD doesn't
/// cover.
#[test]
fn an_annotated_vcf_says_which_answer_an_empty_value_stands_for() {
    let args = ["vcf", "-", "--out-format", "vcf", "--fields"];
    let written = |field: &str| {
        let (out, _) = pipe(service, ONE_EXOME, &[&args[..], &[field]].concat());
        let text = String::from_utf8(out.stdout).unwrap();
        move |id: &str| {
            let line = text.lines().find(|line| line.contains(id)).unwrap();
            let info = line.split('\t').nth(7).unwrap();
            let ours = info.split(';').filter(|item| item.contains("gnomad"));
            ours.collect::<Vec<_>>().join(" ")
        }
    };
    let line = written("gnomad.frequency");
    assert_eq!(
        [line("ROW_UNSEEN"), line("ROW_SHALLOW"), line("ROW_TWO")],
        [
            "HGVS_gnomad_status=not_seen HGVS_gnomad_frequency=.",
            "HGVS_gnomad_status=not_covered HGVS_gnomad_frequency=.",
            "HGVS_gnomad_status=seen,seen HGVS_gnomad_frequency=0.000000684196,0.716318",
        ]
    );
    // Whoever names it gets it once, in the place they gave it.
    let line = written("gnomad.frequency,gnomad.status");
    assert_eq!(
        line("ROW_UNSEEN"),
        "HGVS_gnomad_frequency=. HGVS_gnomad_status=not_seen"
    );
}

#[test]
fn rows_that_gnomad_cannot_answer_for_can_be_seen() {
    let line = "gq >= 20 and gnomad = not_covered";
    let (out, _) = run(ONE_EXOME, &["--fields", "gnomad", "--filter", line]);
    let rows = rows(&out);
    let said: Vec<_> = rows
        .iter()
        .map(|row| (&row["id"], &row["alts"][0]["result"]["gnomad"]))
        .collect();
    assert_eq!(
        said,
        [
            (
                &json!("ROW_ELSEWHERE"),
                &json!({"status": "not_covered", "reason": "This service holds no gnomAD counts for this chromosome"})
            ),
            (
                &json!("ROW_SHALLOW"),
                &json!({"status": "not_covered", "reason": "gnomAD read too few people well enough here"})
            )
        ]
    );
    assert_eq!(summary(&out)["rows_unknown"], 0);
    let line = format!("gq >= 20 and ({RARE})");
    let (out, _) = run(ONE_EXOME, &["--filter", &line, "--keep-unknown"]);
    assert_eq!(
        ids(&out).join(" "),
        "ROW_ELSEWHERE ROW_ZERO ROW_FINN ROW_SHALLOW ROW_UNSEEN ROW_INSERTED ROW_TWO ROW_FEW"
    );
}

#[test]
fn json_rows_hold_gnomads_answer_when_the_filter_or_the_sort_asks_for_it() {
    let first = |args: &[&str]| {
        let (out, _) = run(ONE_EXOME, args);
        rows(&out)[0]["alts"][0]["result"].clone()
    };
    let result = first(&["--filter", "gnomad = not_seen"]);
    assert_eq!(result["gnomad"], json!({"status": "not_seen"}));
    assert_eq!(result["releases"]["gnomad"], "4.1 exomes");
    assert!(result["names"].is_array() && result["clinvar"].is_object());
    let result = first(&["--filter", "gnomad = seen"]);
    assert_eq!(result["gnomad"], GNOMAD["chr7|117559420|G|T"]);
    let result = first(&["--sort", "gnomad_af desc"]);
    assert_eq!(result["gnomad"], GNOMAD["chr17|7676154|G|A"]);
    // Whoever names the fields gets those.
    let result = first(&["--filter", "gnomad = not_seen", "--fields", "clinvar"]);
    assert_eq!(result["gnomad"], Value::Null);
    assert_eq!(result["releases"], json!({"clinvar": "test"}));
    let result = first(&["--filter", "clinvar = missing"]);
    assert_eq!(result["gnomad"], Value::Null);
}

#[test]
fn the_numbers_sort_and_a_variant_without_one_comes_last() {
    let sorted = |sort: &str| {
        let args = ["--columns", "id", "--sort", sort];
        let text = String::from_utf8(run(ONE_EXOME, &args).0.stdout).unwrap();
        text.lines().skip(1).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        sorted("gnomad_max_af desc"),
        "ROW_TWO ROW_LOWGQ ROW_TINY_GROUP ROW_FEW ROW_COMMON ROW_INSERTED ROW_TWO ROW_ZERO ROW_FINN ROW_UNSEEN ROW_ELSEWHERE ROW_SHALLOW"
    );
    assert_eq!(
        sorted("gnomad_max_an, gnomad_hom desc"),
        "ROW_FEW ROW_TINY_GROUP ROW_INSERTED ROW_COMMON ROW_TWO ROW_LOWGQ ROW_TWO ROW_ZERO ROW_FINN ROW_UNSEEN ROW_ELSEWHERE ROW_SHALLOW"
    );
    for sort in ["gnomad", "gnomad_max_group"] {
        let (out, calls) = pipe(service, ONE_EXOME, &["--json", "vcf", "-", "--sort", sort]);
        assert_eq!(out.status.code(), Some(2), "{sort}");
        assert!(calls.is_empty());
    }
}

#[test]
fn a_build_without_gnomad_stops_with_the_reason() {
    let vcf = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140453136\tbraf\tA\tT\t50\tPASS\t.\n";
    let with = |question: &[&str]| {
        let args = [&["--json", "vcf", "-", "--assembly", "GRCh37"], question].concat();
        pipe(service, vcf, &args).0
    };
    for question in [
        &["--filter", RARE][..],
        &["--sort", "gnomad_max_af", "--fields", "names"],
        &["--filter", "gnomad_any_group_af = missing"],
        &["--filter", "gnomad_any_group = fin"],
        &["--fields", "gnomad"],
    ] {
        let out = with(question);
        assert_eq!(out.status.code(), Some(1), "{question:?}");
        assert!(out.stdout.is_empty(), "nobody may take it for an answer");
        let error = summary(&out)["error"].clone();
        assert_eq!(error["code"], "source_unavailable");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.starts_with(
                "The service has gnomAD's frequencies for GRCh38 only, and this is GRCh37."
            ),
            "{message}"
        );
    }
    let out = with(&["--filter", "clinvar = missing"]);
    assert_eq!(ids(&out), ["braf"]);
}

#[test]
fn a_wrong_word_is_refused_with_the_right_one() {
    let refused = |filter: &str| {
        let args = ["--json", "vcf", "-", "--filter", filter];
        let (out, calls) = pipe(service, ONE_EXOME, &args);
        assert_eq!(out.status.code(), Some(2), "{filter}");
        assert!(calls.is_empty());
        let error = summary(&out)["error"].clone();
        (
            error["message"].clone(),
            error["details"]["suggestion"].clone(),
        )
    };
    for (filter, meant) in [
        ("gnomad = notseen", json!("not_seen")),
        ("gnomad = rare", Value::Null),
        ("gnomad_popmax < 0.01", json!("gnomad_max_af")),
        ("grpmax < 0.01", json!("gnomad_max_af")),
        ("maf < 0.01", json!("gnomad_max_af")),
        ("homozygotes = 0", json!("gnomad_hom")),
        ("hemizygotes = 0", json!("gnomad_hemi")),
    ] {
        assert_eq!(refused(filter).1, meant, "{filter}: {}", refused(filter).0);
    }
    // Finnish people are in no comparison, so no filter may wait for them in vain.
    let (message, _) = refused("gnomad_max_group = fin");
    let message = message.as_str().unwrap();
    assert!(
        message.contains("afr, amr, eas, mid, nfe, sas"),
        "{message}"
    );
}

#[test]
fn a_table_and_a_vcf_take_the_words_and_not_the_lists() {
    for field in ["gnomad", "gnomad.highest", "gnomad.groups"] {
        for (args, json_err) in [
            (&["--tsv", "vcf", "-"][..], true),
            (&["vcf", "-", "--out-format", "vcf"], false),
            (&["--tsv", "annotate", "chr17|7669497|T|G"], true),
        ] {
            let args = [args, &["--fields", field]].concat();
            let (out, calls) = pipe(service, ONE_EXOME, &args);
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(out.stdout.is_empty() && calls.is_empty());
            if json_err {
                let error = summary(&out)["error"].clone();
                assert_eq!(error["code"], "usage");
                let message = error["message"].as_str().unwrap();
                assert!(message.starts_with(&format!("{field} holds ")), "{message}");
            } else {
                let err = String::from_utf8(out.stderr).unwrap();
                assert!(err.starts_with(&format!("usage: {field} holds ")), "{err}");
            }
        }
    }
    // One value fits.
    let fields = ["--fields", "gnomad.status,gnomad.frequency,gnomad.reason"];
    let out = pipe(
        service,
        ONE_EXOME,
        &[&["--tsv", "vcf", "-"][..], &fields].concat(),
    )
    .0;
    let text = String::from_utf8(out.stdout).unwrap();
    let mut lines = text
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let header = lines.next().unwrap();
    let place = |name: &str| header.iter().position(|cell| *cell == name).unwrap();
    let [status, frequency, reason] =
        ["status", "frequency", "reason"].map(|name| place(&format!("gnomad.{name}")));
    let found: Vec<_> = lines
        .map(|line| [line[status], line[frequency], line[reason]])
        .collect();
    assert_eq!(
        found[..3],
        [
            [
                "not_covered",
                "",
                "This service holds no gnomAD counts for this chromosome"
            ],
            ["zero", "0", ""],
            ["seen", "0.000000906643", ""]
        ]
    );
    let vcf = ["vcf", "-", "--out-format", "vcf"];
    let out = pipe(service, ONE_EXOME, &[&vcf[..], &fields].concat()).0;
    let text = String::from_utf8(out.stdout).unwrap();
    let line = |id: &str| text.lines().find(|line| line.contains(id)).unwrap();
    assert!(line("ROW_TWO").contains("HGVS_gnomad_frequency=0.000000684196,0.716318"));
    assert!(line("ROW_ELSEWHERE").contains("HGVS_gnomad_status=not_covered"));
}

#[test]
fn an_answer_that_this_version_does_not_know_is_no_answer() {
    let newer = |call: &Call| {
        let (status, body, headers) = service(call);
        (status, body.replace("\"zero\"", "\"guessed\""), headers)
    };
    let args = ["--json", "vcf", "-", "--filter", "gnomad_af < 0.01"];
    let (out, _) = pipe(newer, ONE_EXOME, &args);
    let counts = summary(&out);
    assert_eq!(counts["faults"], 1, "{counts}");
    assert_eq!(counts["rows_unknown"], 3, "it isn't taken for a rare one");
}

#[test]
fn gnomad_is_named_among_the_fields() {
    let out = command()
        .args(["filter-fields", "--json"])
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let fields = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let named = fields.filter(|field| field["name"].as_str().unwrap().starts_with("gnomad"));
    let named: Vec<_> = named.collect();
    let names: Vec<_> = named
        .iter()
        .map(|field| field["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "gnomad",
            "gnomad_max_af",
            "gnomad_max_group",
            "gnomad_max_an",
            "gnomad_any_group_af",
            "gnomad_any_group",
            "gnomad_af",
            "gnomad_hom",
            "gnomad_hemi",
            "gnomad_left_out_af"
        ]
    );
    assert_eq!(
        named[0]["values"],
        json!(["seen", "zero", "not_seen", "not_covered"])
    );
    let meaning = named[1]["meaning"].as_str().unwrap();
    assert!(
        meaning.contains("2,000 alleles") && meaning.contains("gnomAD's site"),
        "it can differ from the number there: {meaning}"
    );
}

/// The parts of a reply that a page asks for next.
fn parts(page: &mut in_a_page::Page<'_>) -> Value {
    let batch = page.ask(&json!({"do": "next_lookup"})).unwrap();
    let body: Value = serde_json::from_str(batch["body"].as_str().unwrap_or("{}")).unwrap();
    let reply = (!batch.is_null()).then(|| page.answer(&batch));
    if let Some(reply) = reply {
        page.ask(&reply).unwrap();
    }
    body["fields"].clone()
}

#[test]
fn a_page_asks_for_gnomad_only_when_something_needs_it() {
    let mut page = in_a_page::Page::start(&service, ONE_EXOME, &json!({}), None).unwrap();
    page.read().unwrap();
    let show = json!({"do": "page", "from": 0, "count": 25});
    page.wait(&show).unwrap();
    assert_eq!(parts(&mut page), json!(in_a_page::ASKED));
    let ask = |filter: &str, columns: Value| json!({"do": "ask", "ask": {"filter": filter, "columns": columns}});
    let usual = json!(["id", "gene"]);
    page.ask(&ask("gnomad_af < 0.01", usual.clone())).unwrap();
    page.read().unwrap();
    let gnomad = [
        "gnomad",
        "gnomad.status",
        "gnomad.groups",
        "gnomad.frequency",
        "gnomad.homozygotes",
    ];
    let mut wanted = [&in_a_page::ASKED[..], &gnomad].concat();
    assert_eq!(parts(&mut page), json!(wanted));
    page.read().unwrap();
    assert_eq!(page.progress()["results"], 6);
    // Those replies have everything, so nothing is asked again.
    for (filter, columns) in [
        ("clinvar = missing", usual),
        ("gnomad = seen", json!(["id", "gnomad", "gnomad_max_af"])),
    ] {
        page.ask(&ask(filter, columns)).unwrap();
        page.read().unwrap();
        page.wait(&show).unwrap();
        assert_eq!(parts(&mut page), Value::Null, "{filter}");
    }
    assert_eq!(page.progress()["done"], true);
    // A service can lack this one, so nothing asks for it before a person does.
    page.ask(&ask("gnomad_hemi = missing", json!(["id"])))
        .unwrap();
    page.read().unwrap();
    wanted.push("gnomad.hemizygotes");
    assert_eq!(parts(&mut page), json!(wanted));
}

#[test]
fn a_page_says_why_a_build_has_no_frequencies() {
    let vcf = "##fileformat=VCFv4.2\n##reference=GRCh37\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140453136\tbraf\tA\tT\t50\tPASS\t.\n";
    let ask = json!({"filter": RARE});
    let mut page = in_a_page::Page::start(&service, vcf, &ask, None).unwrap();
    page.read().unwrap();
    parts(&mut page);
    let progress = page.progress();
    assert_eq!(progress["done"], false, "it is no empty answer");
    assert_eq!(
        progress["held"]["message"],
        "The service has no gnomAD frequencies for GRCh37."
    );
    // Without the filter the page works.
    page.ask(&json!({"do": "ask", "ask": {"filter": "clinvar = missing"}}))
        .unwrap();
    page.ask(&json!({"do": "try_again"})).unwrap();
    page.work().unwrap();
    assert_eq!(page.progress()["results"], 1);
}

/// Synthetic gnomAD replies covering every status and boundary `frequency.rs` knows,
/// including `zero` with no large compared group, exact 0.01 / 2000 thresholds,
/// `not_covered` with no reason, and a refused variant.
fn boundary_vcf_and_gnomad() -> (String, Map<String, Value>) {
    let header = "##fileformat=VCFv4.2\n##reference=GRCh38\n\
        #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n";
    let rows = [
        "chr1\t100\tB_NOT_SEEN\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t200\tB_ZERO_LARGE\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t300\tB_ZERO_SMALL\tA\tC\t50\tLowQual\t.\tGT:GQ\t0/1:30",
        "chr1\t400\tB_NOT_COVERED\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t500\tB_NO_REASON\tA\tC\t50\tLowQual\t.\tGT:GQ\t0/1:30",
        "chr1\t600\tB_EXACT_COMMON\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t700\tB_JUST_UNDER_AF\tA\tC\t50\tLowQual\t.\tGT:GQ\t0/1:30",
        "chr1\t800\tB_JUST_UNDER_AN\tA\tC\t50\tLowQual\t.\tGT:GQ\t0/1:30",
        "chr1\t900\tB_TINY_AND_LARGE_COMMON\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t1000\tB_TINY_AND_LARGE_RARE\tA\tC\t50\tLowQual\t.\tGT:GQ\t0/1:30",
        "chr1\t1100\tB_LEFT_OUT_LARGE\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t1200\tB_LEFT_OUT_SMALL\tA\tC\t50\t.\t.\tGT:GQ\t0/1:30",
        "chr1\t1300\tB_MULTI\tA\tC,G\t50\tLowQual\t.\tGT:GQ\t1/2:30",
        "chr1\t1400\tB_LOW_GQ\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:10",
        "chr1\t1500\tB_SYMBOLIC\tA\t<DEL>\t50\tLowQual\t.\tGT:GQ\t0/1:30",
        "chr1\t1600\tB_REFUSED\tA\tN\t50\tLowQual\t.\tGT:GQ\t0/1:30",
    ];
    let g = |name: &str, ac: u64, an: u64, af: f64| json!({"group": name, "allele_count": ac, "allele_number": an, "frequency": af, "homozygotes": 0});
    let seen = |af: f64, groups: Value| json!({"status": "seen", "allele_count": 10, "allele_number": 4000, "frequency": af, "homozygotes": 0, "highest": null, "groups": groups, "warnings": []});
    let zero = |an: u64| json!({"status": "zero", "allele_count": 0, "allele_number": an, "frequency": 0.0, "homozygotes": 0, "highest": null, "groups": [g("nfe", 0, an, 0.0)], "warnings": ["AC0"]});
    let entries = [
        ("chr1|100|A|C", json!({"status": "not_seen"})),
        ("chr1|200|A|C", zero(2000)),
        ("chr1|300|A|C", zero(500)),
        (
            "chr1|400|A|C",
            json!({"status": "not_covered", "reason": SHALLOW}),
        ),
        (
            "chr1|500|A|C",
            json!({"status": "not_covered", "reason": FEW_PEOPLE}),
        ),
        // Exact 0.01 / 2000 threshold -> NOT rare; just below AF or AN -> rare.
        (
            "chr1|600|A|C",
            seen(0.01, json!([g("nfe", 20, 2000, 0.01)])),
        ),
        (
            "chr1|700|A|C",
            seen(0.00999, json!([g("nfe", 20, 2000, 0.00999)])),
        ),
        (
            "chr1|800|A|C",
            seen(0.01, json!([g("nfe", 20, 1999, 0.01)])),
        ),
        // Large group beats tiny high-AF group (both common and rare outcomes).
        (
            "chr1|900|A|C",
            seen(
                0.02,
                json!([g("mid", 10, 100, 0.1), g("nfe", 40, 2000, 0.02)]),
            ),
        ),
        (
            "chr1|1000|A|C",
            seen(
                0.005,
                json!([g("mid", 10, 100, 0.1), g("nfe", 10, 2000, 0.005)]),
            ),
        ),
        // Left-out group (fin) with large 0 compared group -> rare; without large -> missing.
        (
            "chr1|1100|A|C",
            seen(
                0.002,
                json!([g("fin", 50, 10000, 0.005), g("nfe", 0, 2000, 0.0)]),
            ),
        ),
        (
            "chr1|1200|A|C",
            seen(
                0.02,
                json!([g("fin", 50, 10000, 0.005), g("nfe", 0, 100, 0.0)]),
            ),
        ),
        // Multi-allelic row: C is rare, G is common.
        (
            "chr1|1300|A|C",
            seen(0.001, json!([g("nfe", 2, 2000, 0.001)])),
        ),
        (
            "chr1|1300|A|G",
            seen(0.25, json!([g("nfe", 500, 2000, 0.25)])),
        ),
        ("chr1|1400|A|C", json!({"status": "not_seen"})),
    ];
    let map: Map<String, Value> = entries.into_iter().map(|(k, v)| (k.into(), v)).collect();
    (format!("{header}{}\n", rows.join("\n")), map)
}

static BOUNDARIES: LazyLock<(String, Map<String, Value>)> = LazyLock::new(boundary_vcf_and_gnomad);

/// Service serving custom gnomAD replies, optionally on both GRCh38 and GRCh37.
fn custom_gnomad_service(
    table: &'static Map<String, Value>,
    both_builds: bool,
) -> impl Fn(&Call) -> Reply + Send + Sync + Copy {
    move |call: &Call| {
        if call.path.ends_with("/info") {
            let mut body = info();
            if both_builds {
                body["assemblies"][1]["sources"] = json!(["names", "clinvar", "gnomad"]);
                body["assemblies"][1]["fields"] = json!(["names.x", "clinvar.x", "gnomad.x"]);
                body["assemblies"][1]["releases"]["gnomad"] = json!("test");
            }
            return (200, body.to_string(), Vec::new());
        }
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let fields: Vec<_> = body["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap())
            .collect();
        let assembly = body["assembly"].as_str().unwrap().to_owned();
        let variants = body["variants"].as_array().unwrap();
        let wants_names = fields.iter().any(|f| is_under("names", f));
        let wants_clinvar = fields.iter().any(|f| is_under("clinvar", f));
        let wants_gnomad = fields.iter().any(|f| is_under("gnomad", f));
        if wants_gnomad && !both_builds && assembly != "GRCh38" {
            let err = json!({"error": {"code": "source_unavailable", "message": "The selected source is unavailable for this input."}});
            return (422, err.to_string(), Vec::new());
        }
        let mut releases = Map::new();
        if wants_names {
            releases.insert("names".into(), json!("test"));
        }
        if wants_clinvar {
            releases.insert("clinvar".into(), json!("test"));
        }
        if wants_gnomad {
            releases.insert("gnomad".into(), json!("4.1 exomes"));
        }
        let results: Vec<Value> = variants
            .iter()
            .map(|variant| {
                let raw = variant.as_str().unwrap();
                let key = row_of(raw);
                if key.ends_with("|N") {
                    return json!({"status": "error", "input": raw, "error": {"code": "reference_mismatch", "message": "Mismatch"}});
                }
                let mut row = json!({"status": "ok", "input": raw, "hgvs_g": "NC_000001.11:g.1A>C"});
                if wants_names {
                    row["names"] = json!([]);
                    row["names_available"] = json!(0);
                }
                if wants_clinvar {
                    row["clinvar"] = json!({"status": "no_match"});
                }
                if wants_gnomad {
                    let mut known = table
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| json!({"status": "not_covered", "reason": NOT_HELD}));
                    known.as_object_mut().unwrap().retain(|k, _| {
                        let path = format!("gnomad.{k}");
                        k == "status" || fields.iter().any(|f| is_under(f, &path))
                    });
                    row["gnomad"] = known;
                }
                row
            })
            .collect();
        let mut reply = json!({"assembly": assembly, "releases": releases, "results": results});
        if wants_names {
            reply["canonical_set"] = json!("mane");
        }
        (200, reply.to_string(), Vec::new())
    }
}

/// Assert `short_args` (`rare`) and `long_args` (`gnomad_max_af < 0.01 or gnomad_max_an < 2000`)
/// produce identical JSON rows, JSON summary, plain-text stderr notes, and web reader output.
fn assert_rare_matches_long(
    svc: in_a_page::Service<'_>,
    vcf: &str,
    short_args: &[&str],
    long_args: &[&str],
) {
    assert!(
        in_a_page::agrees(svc, vcf, short_args),
        "web reader agrees for {short_args:?}"
    );
    let ask = |form: &[&str], args: &[&str]| {
        let (out, _) = pipe(svc, vcf, &[form, args].concat());
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr,
            out,
        )
    };
    let (short_json, _, short_out) = ask(&["--json", "vcf", "-"], short_args);
    let (long_json, _, long_out) = ask(&["--json", "vcf", "-"], long_args);
    assert_eq!(
        rows(&short_out),
        rows(&long_out),
        "rows differ for {short_args:?} vs {long_args:?}"
    );
    assert_eq!(
        summary(&short_out),
        summary(&long_out),
        "summary differs for {short_args:?} vs {long_args:?}"
    );
    assert_eq!(
        short_json, long_json,
        "JSON stdout differs for {short_args:?} vs {long_args:?}"
    );
    let (_, short_notes, _) = ask(&["vcf", "-"], short_args);
    let (_, long_notes, _) = ask(&["vcf", "-"], long_args);
    assert_eq!(
        short_notes, long_notes,
        "stderr notes differ for {short_args:?} vs {long_args:?}"
    );
}

#[test]
fn rare_equals_the_long_line_for_every_gnomad_answer_and_expression() {
    let (vcf, map) = (&BOUNDARIES.0, &BOUNDARIES.1);
    let svc = custom_gnomad_service(map, true);
    let kept_with = |args: &[&str]| {
        let (out, _) = pipe(
            svc,
            vcf,
            &[&["--tsv", "vcf", "-", "--columns", "id"], args].concat(),
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Hand-calculated expectations for every gnomAD answer and boundary.
    assert_eq!(
        kept_with(&["--filter", "rare"]),
        "B_NOT_SEEN B_ZERO_LARGE B_JUST_UNDER_AF B_JUST_UNDER_AN B_TINY_AND_LARGE_RARE B_LEFT_OUT_LARGE B_MULTI B_LOW_GQ",
        "rare keeps not_seen, zero with large group, <0.01, <2000, left-out with large 0, and rare alt of multi"
    );
    assert_eq!(
        kept_with(&["--filter", "not rare"]),
        "B_EXACT_COMMON B_TINY_AND_LARGE_COMMON B_MULTI",
        "not rare keeps exact 0.01/2000, large common over tiny group, and common alt of multi"
    );
    assert_eq!(
        kept_with(&["--filter", "rare = missing"]),
        "B_ZERO_SMALL B_NOT_COVERED B_NO_REASON B_LEFT_OUT_SMALL",
        "rare = missing finds zero without large group, not_covered, and left-out without large group"
    );
    assert_eq!(
        kept_with(&["--filter", "rare or pass"]),
        "B_NOT_SEEN B_ZERO_LARGE B_NOT_COVERED B_EXACT_COMMON B_JUST_UNDER_AF B_JUST_UNDER_AN B_TINY_AND_LARGE_COMMON B_TINY_AND_LARGE_RARE B_LEFT_OUT_LARGE B_MULTI B_LOW_GQ",
        "rare or pass keeps rare rows and PASS rows including PASS+not_covered"
    );
    let not_long = format!("not ({RARE})");
    let or_pass = format!("({RARE}) or pass");
    let in_brackets = format!("({RARE})");
    let with_gq = format!("gq >= 20 and ({RARE})");
    let not_both = format!("not (({RARE}) and pass)");
    let nested = format!("pass and (({RARE}) or gnomad_af < 0.001)");
    let pairs: &[(&[&str], &[&str])] = &[
        (&["--filter", "rare"], &["--filter", RARE]),
        (&["--filter", "not rare"], &["--filter", &not_long]),
        (
            &["--filter", "rare = missing"],
            &["--filter", "gnomad_max_af = missing"],
        ),
        (
            &["--filter", "rare != missing"],
            &["--filter", "gnomad_max_af != missing"],
        ),
        (&["--filter", "rare or pass"], &["--filter", &or_pass]),
        (&["--filter", "(rare)"], &["--filter", &in_brackets]),
        (
            &["--filter", "gq >= 20 and (rare)"],
            &["--filter", &with_gq],
        ),
        (
            &["--filter", "not (rare and pass)"],
            &["--filter", &not_both],
        ),
        (
            &["--filter", "pass and (rare or gnomad_af < 0.001)"],
            &["--filter", &nested],
        ),
        (
            &["--filter", "rare", "--sort", "gnomad_max_af desc, position"],
            &["--filter", RARE, "--sort", "gnomad_max_af desc, position"],
        ),
        (
            &["--filter", "not rare", "--sort", "position desc"],
            &["--filter", &not_long, "--sort", "position desc"],
        ),
        (
            &["--filter", "rare", "--keep-unknown"],
            &["--filter", RARE, "--keep-unknown"],
        ),
        (
            &["--filter", "not rare", "--keep-unknown"],
            &["--filter", &not_long, "--keep-unknown"],
        ),
        (
            &["--filter", "rare or pass", "--keep-unknown"],
            &["--filter", &or_pass, "--keep-unknown"],
        ),
        (
            &["--filter", "gq >= 20 and rare", "--keep-unknown"],
            &["--filter", &with_gq, "--keep-unknown"],
        ),
    ];
    for &(short_args, long_args) in pairs {
        assert_rare_matches_long(&svc, vcf, short_args, long_args);
    }
}

#[test]
fn rare_equals_the_long_line_on_exome_fixtures_and_both_builds() {
    let not_long = format!("not ({RARE})");
    for fixture in [ONE_EXOME, HARDLY_READ, TINY_HIGHEST_GROUP, ONE_X_ONE_Y] {
        for &(short_args, long_args) in &[
            (&["--filter", "rare"][..], &["--filter", RARE][..]),
            (&["--filter", "not rare"], &["--filter", &not_long]),
            (
                &["--filter", "rare = missing"],
                &["--filter", "gnomad_max_af = missing"],
            ),
            (
                &["--filter", "rare", "--keep-unknown"],
                &["--filter", RARE, "--keep-unknown"],
            ),
        ] {
            assert_rare_matches_long(&service, fixture, short_args, long_args);
        }
    }

    // Both builds: GRCh37 WITH gnomAD matches the long line in CLI and web reader.
    let (vcf, map) = (&BOUNDARIES.0, &BOUNDARIES.1);
    let svc = custom_gnomad_service(map, true);
    let vcf37 = vcf.replace("##reference=GRCh38", "##reference=GRCh37");
    for &(short_args, long_args) in &[
        (
            &["--assembly", "GRCh37", "--filter", "rare"][..],
            &["--assembly", "GRCh37", "--filter", RARE][..],
        ),
        (
            &["--assembly", "GRCh37", "--filter", "rare", "--keep-unknown"],
            &["--assembly", "GRCh37", "--filter", RARE, "--keep-unknown"],
        ),
    ] {
        assert_rare_matches_long(&svc, &vcf37, short_args, long_args);
    }

    // Both builds: GRCh37 WITHOUT gnomAD refuses identically to the long line in CLI and web reader.
    let grch37 = "##fileformat=VCFv4.2\n##reference=GRCh37\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140453136\tbraf\tA\tT\t50\tPASS\t.\n";
    let (out_rare, _) = pipe(
        service,
        grch37,
        &[
            "--json",
            "vcf",
            "-",
            "--assembly",
            "GRCh37",
            "--filter",
            "rare",
        ],
    );
    let (out_long, _) = pipe(
        service,
        grch37,
        &[
            "--json",
            "vcf",
            "-",
            "--assembly",
            "GRCh37",
            "--filter",
            RARE,
        ],
    );
    assert_eq!(
        out_rare.status.code(),
        Some(1),
        "GRCh37 without gnomAD exits 1"
    );
    assert!(
        out_rare.stdout.is_empty(),
        "no output on missing gnomAD build"
    );
    assert_eq!(
        summary(&out_rare),
        summary(&out_long),
        "GRCh37 refusal matches long line"
    );
    let mut page =
        in_a_page::Page::start(&service, grch37, &json!({"filter": "rare"}), None).unwrap();
    page.read().unwrap();
    parts(&mut page);
    assert_eq!(page.progress()["done"], false, "GRCh37 web reader holds");
    assert_eq!(
        page.progress()["held"]["message"],
        "The service has no gnomAD frequencies for GRCh37."
    );
}

#[test]
fn rare_works_as_a_column_like_pass_and_gnomad_max_af() {
    // Without gnomad status column: empty cells say `not covered` or `too few read`.
    let (out, calls) = run(HARDLY_READ, &["--columns", "id,rare"]);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "id\trare\n\
         ROW_ELSEWHERE\tnot covered\n\
         ROW_ZERO\ttrue\n\
         ROW_LEFT_OUT\ttoo few read\n\
         ROW_SHALLOW\tnot covered\n\
         ROW_FEW\ttrue\n\
         ROW_HARDLY_READ\tnot covered\n\
         ROW_ON_X\tfalse\n",
        "rare column formats true/false and names missing gnomAD cells"
    );
    let body: Value = serde_json::from_str(&calls[0].body).unwrap();
    assert_eq!(
        body["fields"],
        json!(["gnomad.groups", "gnomad.warnings"]),
        "columns rare requests only gnomad.groups and gnomAD's own doubts"
    );

    // With gnomad status column: not_covered stays empty, too few read still says so.
    let (out, _) = run(HARDLY_READ, &["--columns", "id,gnomad,rare"]);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "id\tgnomad\trare\n\
         ROW_ELSEWHERE\tnot_covered\t\n\
         ROW_ZERO\tzero\ttrue\n\
         ROW_LEFT_OUT\tseen\ttoo few read\n\
         ROW_SHALLOW\tnot_covered\t\n\
         ROW_FEW\tseen\ttrue\n\
         ROW_HARDLY_READ\tnot_covered\t\n\
         ROW_ON_X\tseen\tfalse\n"
    );

    // Web reader live cells match pass/gnomad_max_af (empty when missing).
    let mut page =
        in_a_page::Page::open(&service, HARDLY_READ, &json!({"columns": ["id", "rare"]})).unwrap();
    assert_eq!(
        page.cells(),
        [
            json!(["ROW_ELSEWHERE", ""]),
            json!(["ROW_ZERO", "true"]),
            json!(["ROW_LEFT_OUT", ""]),
            json!(["ROW_SHALLOW", ""]),
            json!(["ROW_FEW", "true"]),
            json!(["ROW_HARDLY_READ", ""]),
            json!(["ROW_ON_X", "false"]),
        ]
    );

    // JSON rows include gnomad automatically when --filter rare is used without --fields.
    let (out, _) = run(ONE_EXOME, &["--filter", "rare"]);
    assert_eq!(
        rows(&out)[0]["alts"][0]["result"]["gnomad"]["status"],
        "zero"
    );
    assert_eq!(
        rows(&out)[0]["alts"][0]["result"]["releases"]["gnomad"],
        "4.1 exomes"
    );
}

#[test]
fn rare_needs_a_lookup_and_rejects_bad_uses() {
    for (args, expected) in [
        (
            &["--json", "vcf", "-", "--no-lookup", "--filter", "rare"][..],
            "The filter asks about rare, which has to be looked up. Leave out --no-lookup.",
        ),
        (
            &[
                "--json",
                "vcf",
                "-",
                "--no-lookup",
                "--filter",
                "rare = missing",
            ],
            "The filter asks about rare, which has to be looked up. Leave out --no-lookup.",
        ),
        (
            &["--tsv", "vcf", "-", "--no-lookup", "--columns", "id,rare"],
            "The table asks for rare, which has to be looked up. Leave out --no-lookup.",
        ),
    ] {
        let (out, calls) = pipe(service, ONE_EXOME, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(calls.is_empty(), "{args:?} must make no network calls");
        assert_eq!(summary(&out)["error"]["code"], "usage", "{args:?}");
        assert_eq!(summary(&out)["error"]["message"], expected, "{args:?}");
    }
    let (out, calls) = pipe(
        service,
        ONE_EXOME,
        &["--json", "vcf", "-", "--sort", "rare"],
    );
    assert_eq!(out.status.code(), Some(2), "--sort rare exits 2");
    assert!(calls.is_empty(), "--sort rare makes no calls");
    assert_eq!(summary(&out)["error"]["code"], "invalid_sort");
    assert!(
        summary(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("'rare' at character 1 has no order of its own.")
    );
    for bad in ["rare = true", "rare < 1"] {
        let (out, calls) = pipe(service, ONE_EXOME, &["--json", "vcf", "-", "--filter", bad]);
        assert_eq!(out.status.code(), Some(2), "{bad}");
        assert!(calls.is_empty(), "{bad} makes no calls");
        let msg = summary(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            msg.contains("'rare' stands alone") && msg.contains("Write rare or not rare."),
            "{bad}: {msg}"
        );
    }
    let older = before("gnomad.groups");
    for args in [
        &["--json", "vcf", "-", "--filter", "rare"][..],
        &["--json", "vcf", "-", "--filter", "rare = missing"],
        &["--tsv", "vcf", "-", "--columns", "id,rare"],
    ] {
        let (out, _) = pipe(older, ONE_X_ONE_Y, args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_ne!(out.status.code(), Some(0), "{args:?}: {err}");
        assert!(
            err.contains("Unknown field: gnomad.groups"),
            "{args:?}: {err}"
        );
    }
    let mut page =
        in_a_page::Page::start(&older, ONE_X_ONE_Y, &json!({"filter": "rare"}), None).unwrap();
    page.read().unwrap();
    parts(&mut page);
    assert_eq!(
        page.progress()["held"]["message"],
        "Unknown field: gnomad.groups"
    );
    let newer = |call: &Call| {
        let (status, body, headers) = service(call);
        (status, body.replace("\"zero\"", "\"guessed\""), headers)
    };
    let (out, _) = pipe(
        newer,
        ONE_EXOME,
        &["--json", "vcf", "-", "--filter", "rare"],
    );
    let counts = summary(&out);
    assert_eq!(counts["faults"], 1, "{counts}");
    assert_eq!(counts["rows_unknown"], 3, "unknown status is never rare");
}

#[test]
fn rare_appears_in_filter_fields_and_web_reader_metadata() {
    let out = command()
        .args(["filter-fields", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let fields: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let rare = fields
        .iter()
        .find(|f| f["name"] == "rare")
        .expect("filter-fields --json must list rare");
    assert_eq!(rare["type"], "flag");
    assert_eq!(rare["sorts"], false);
    assert_eq!(rare["column"], "rare");
    assert_eq!(rare["example"], "rare and pass");
    let meaning = rare["meaning"].as_str().unwrap();
    assert_eq!(
        meaning,
        "Looked up. Short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where \
         neither is true and either is missing or unknown. Those two don't look at Finnish, \
         Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs."
    );
    let gnomad_meaning = fields.iter().find(|f| f["name"] == "gnomad").unwrap()["meaning"]
        .as_str()
        .unwrap();
    assert!(
        gnomad_meaning.contains("except gnomad_max_af on zero"),
        "unexpected gnomad meaning: {gnomad_meaning}"
    );
    let mut page =
        in_a_page::Page::open(&service, HARDLY_READ, &json!({"filter": "rare"})).unwrap();
    let cols = page.ask(&json!({"do": "columns"})).unwrap();
    let web_rare = cols
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "rare")
        .expect("web reader columns() must list rare");
    assert_eq!(web_rare["type"], "flag");
    assert_eq!(web_rare["sorts"], false);
    assert_eq!(web_rare["column"], "rare");
    assert_eq!(web_rare["looksUp"], true);
    assert_eq!(web_rare["example"], "rare and pass");
    let found = page
        .wait(&json!({"do": "choices", "field": "rare"}))
        .unwrap();
    assert_eq!(found["missing"], 4, "choices missing count: {found}");
    assert_eq!(
        found["values"],
        json!([{"value": "yes", "count": 2}, {"value": "no", "count": 1}]),
        "choices yes/no counts: {found}"
    );
    let steps = page
        .ask(&json!({"do": "read_filter", "text": "rare and not rare and rare = missing and rare != missing"}))
        .unwrap();
    let steps = steps.as_array().unwrap();
    assert_eq!(steps.len(), 4);
    for (step, expected) in
        steps
            .iter()
            .zip(["rare", "not rare", "rare = missing", "not rare = missing"])
    {
        let written = page
            .ask(&json!({"do": "write_condition", "condition": step["simple"]}))
            .unwrap();
        assert_eq!(written, expected);
    }
}

#[test]
fn rare_handles_spellings_files_vcf_output_and_nothing_found() {
    let (vcf, map) = (&BOUNDARIES.0, &BOUNDARIES.1);
    let svc = custom_gnomad_service(map, true);

    // Case-insensitive spellings work in --filter and --columns.
    let expected_ids = kept(ONE_EXOME, "rare");
    assert_eq!(kept(ONE_EXOME, "RARE"), expected_ids, "uppercase RARE");
    assert_eq!(kept(ONE_EXOME, "Rare"), expected_ids, "titlecase Rare");
    assert_eq!(kept(ONE_EXOME, "NOT RARE"), kept(ONE_EXOME, "not rare"));
    assert_eq!(
        kept(ONE_EXOME, "RARE = MISSING"),
        kept(ONE_EXOME, "rare = missing")
    );
    let (out_upper, _) = run(HARDLY_READ, &["--columns", "id,RARE"]);
    let (out_lower, _) = run(HARDLY_READ, &["--columns", "id,rare"]);
    assert_eq!(
        String::from_utf8(out_upper.stdout)
            .unwrap()
            .replacen("RARE", "rare", 1),
        String::from_utf8(out_lower.stdout).unwrap()
    );

    // VCF output matches the long line byte-for-byte.
    let (vcf_rare, _) = pipe(
        svc,
        vcf,
        &["vcf", "-", "--out-format", "vcf", "--filter", "rare"],
    );
    let (vcf_long, _) = pipe(
        svc,
        vcf,
        &["vcf", "-", "--out-format", "vcf", "--filter", RARE],
    );
    assert_eq!(vcf_rare.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(vcf_rare.stdout).unwrap(),
        String::from_utf8(vcf_long.stdout).unwrap()
    );

    // Reading from a file path (not only stdin pipe) works identically.
    let path = std::env::temp_dir().join(format!("hgvs-rare-file-{}.vcf", std::process::id()));
    std::fs::write(&path, ONE_EXOME).unwrap();
    let (from_file, _) = hgvs_loopback::serve(service, |url| {
        command()
            .args(["--url", url, "--json", "vcf", path.to_str().unwrap()])
            .args(["--filter", "rare"])
            .output()
    })
    .unwrap();
    let _ = std::fs::remove_file(&path);
    let (from_pipe, _) = pipe(
        service,
        ONE_EXOME,
        &["--json", "vcf", "-", "--filter", "rare"],
    );
    assert_eq!(from_file.status.code(), Some(0));
    assert_eq!(from_file.stdout, from_pipe.stdout);
    assert_eq!(summary(&from_file), summary(&from_pipe));

    // Nothing found: only common rows (0 kept, 0 unknown) and only not_covered rows (0 kept, 1 unknown).
    let header =
        "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
    let only_common = format!("{header}chr1\t600\tB_EXACT_COMMON\tA\tC\t50\tPASS\t.\n");
    let (out, _) = pipe(
        svc,
        &only_common,
        &["--json", "vcf", "-", "--filter", "rare"],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert_eq!(
        (&summary(&out)["rows_kept"], &summary(&out)["rows_unknown"]),
        (&json!(0), &json!(0))
    );
    let only_uncovered = format!("{header}chr1\t400\tB_NOT_COVERED\tA\tC\t50\tPASS\t.\n");
    let (out, _) = pipe(
        svc,
        &only_uncovered,
        &["--json", "vcf", "-", "--filter", "rare"],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert_eq!(summary(&out)["rows_kept"], 0);
    assert_eq!(summary(&out)["rows_unknown"], 1);
    assert_eq!(summary(&out)["gnomad_cannot_say"]["alleles"], 1);
}

#[test]
fn rare_treats_partial_replies_as_unknown_not_missing() {
    let row = hgvs_sh::vcf::Row::parse("chr1\t100\t.\tA\tC\t50\tPASS\t.", 1).unwrap();
    let f_rare = hgvs_sh::vcf::RowFilter::new(hgvs_sh::vcf::read_filter("rare").unwrap(), vec![]);
    let f_missing =
        hgvs_sh::vcf::RowFilter::new(hgvs_sh::vcf::read_filter("rare = missing").unwrap(), vec![]);
    let f_long_missing = hgvs_sh::vcf::RowFilter::new(
        hgvs_sh::vcf::read_filter("gnomad_max_af = missing").unwrap(),
        vec![],
    );
    for partial in [
        json!({"input": "chr1|100|A|C", "assembly": "GRCh38", "releases": {}, "hgvs_g": "NC_000001.11:g.100A>C"}),
        json!({"input": "chr1|100|A|C", "assembly": "GRCh38", "releases": {"gnomad": "4.1"}, "hgvs_g": "NC_000001.11:g.100A>C", "gnomad": {"status": "seen"}}),
        json!({"input": "chr1|100|A|C", "assembly": "GRCh38", "releases": {"gnomad": "4.1"}, "hgvs_g": "NC_000001.11:g.100A>C", "gnomad": {"status": "zero"}}),
    ] {
        let reply: hgvs_sh::AnnotationResult = serde_json::from_value(partial.clone()).unwrap();
        assert_eq!(
            f_rare.decide(&row, 0, Some(&reply)),
            hgvs_sh::filter::Answer::Unknown,
            "rare is Unknown on partial reply {partial}"
        );
        assert_eq!(
            f_missing.decide(&row, 0, Some(&reply)),
            hgvs_sh::filter::Answer::Unknown,
            "rare = missing is Unknown on partial reply {partial}"
        );
        assert_eq!(
            f_missing.decide(&row, 0, Some(&reply)),
            f_long_missing.decide(&row, 0, Some(&reply)),
            "rare = missing matches gnomad_max_af = missing on partial reply {partial}"
        );
    }
}

fn meaning_vcf_and_gnomad() -> (String, Map<String, Value>) {
    let header = "##fileformat=VCFv4.2\n##reference=GRCh38\n\
        #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n";
    let rows = [
        "chr1\t100\tM_FINNISH_COMMON\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t200\tM_ASJ_COMMON\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t300\tM_REMAINING_COMMON\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t400\tM_SMALL_HIGH\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
        "chr1\t500\tM_SMALL_NONE\tA\tC\t50\tPASS\t.\tGT:GQ\t0/1:30",
    ];
    let g = |name: &str, ac: u64, an: u64, af: f64| json!({"group": name, "allele_count": ac, "allele_number": an, "frequency": af, "homozygotes": 0});
    let seen = |ac: u64, an: u64, af: f64, groups: Value| json!({"status": "seen", "allele_count": ac, "allele_number": an, "frequency": af, "homozygotes": 0, "highest": null, "groups": groups, "warnings": []});
    let entries = [
        // 5% in left-out Finnish (25,000 alleles) and 0.01% in compared nfe (20,000 alleles) -> rare.
        (
            "chr1|100|A|C",
            seen(
                1252,
                45000,
                0.0278222,
                json!([g("fin", 1250, 25000, 0.05), g("nfe", 2, 20000, 0.0001)]),
            ),
        ),
        // 4% in left-out Ashkenazi Jewish (25,000 alleles) and 0.01% in compared nfe -> rare.
        (
            "chr1|200|A|C",
            seen(
                1002,
                45000,
                0.0222667,
                json!([g("asj", 1000, 25000, 0.04), g("nfe", 2, 20000, 0.0001)]),
            ),
        ),
        // 3% in left-out remaining (25,000 alleles) and 0.01% in compared nfe -> rare.
        (
            "chr1|300|A|C",
            seen(
                752,
                45000,
                0.0167111,
                json!([g("remaining", 750, 25000, 0.03), g("nfe", 2, 20000, 0.0001)]),
            ),
        ),
        // 40% in a compared group of 1,900 alleles, with no larger compared group -> rare.
        (
            "chr1|400|A|C",
            seen(760, 1900, 0.4, json!([g("afr", 760, 1900, 0.4)])),
        ),
        // 5% in left-out Finnish, 0 copies in a small compared group (1,900 alleles) -> unknown.
        (
            "chr1|500|A|C",
            seen(
                100,
                3900,
                0.025641,
                json!([g("fin", 100, 2000, 0.05), g("nfe", 0, 1900, 0.0)]),
            ),
        ),
    ];
    let map = entries.into_iter().map(|(k, v)| (k.into(), v)).collect();
    (format!("{header}{}\n", rows.join("\n")), map)
}

#[test]
fn rare_meaning_covers_left_out_groups_and_small_compared_groups() {
    static MEANING: LazyLock<(String, Map<String, Value>)> = LazyLock::new(meaning_vcf_and_gnomad);
    let (vcf, map) = (&MEANING.0, &MEANING.1);
    let svc = custom_gnomad_service(map, true);

    assert_rare_matches_long(&svc, vcf, &["--filter", "rare"], &["--filter", RARE]);
    let cols = "id,rare,gnomad_max_af,gnomad_max_an,gnomad_left_out_af";
    let (out, _) = pipe(svc, vcf, &["--tsv", "vcf", "-", "--columns", cols]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "id\trare\tgnomad_max_af\tgnomad_max_an\tgnomad_left_out_af\n\
         M_FINNISH_COMMON\ttrue\t0.0001\t20000\t0.05\n\
         M_ASJ_COMMON\ttrue\t0.0001\t20000\t0.04\n\
         M_REMAINING_COMMON\ttrue\t0.0001\t20000\t0.03\n\
         M_SMALL_HIGH\ttrue\t0.4\t1900\t\n\
         M_SMALL_NONE\ttoo few read\ttoo few read\ttoo few read\t0.05\n"
    );
    let ids_of = |filter: &str| {
        let (out, _) = pipe(
            svc,
            vcf,
            &["--tsv", "vcf", "-", "--columns", "id", "--filter", filter],
        );
        assert_eq!(out.status.code(), Some(0));
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        ids_of("rare"),
        "id\nM_FINNISH_COMMON\nM_ASJ_COMMON\nM_REMAINING_COMMON\nM_SMALL_HIGH\n"
    );
    assert_eq!(ids_of("rare and gnomad_left_out_af < 0.01"), "id\n");
    assert_eq!(ids_of("rare = missing"), "id\nM_SMALL_NONE\n");
}

#[test]
fn a_narrow_output_keeps_the_reason_when_the_filter_needs_more_fields() {
    let (out, _) = pipe(
        service,
        HARDLY_READ,
        &[
            "--json",
            "vcf",
            "-",
            "--fields",
            "gnomad.status",
            "--filter",
            "gnomad = not_covered or gnomad_af < 0.01",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    let found = rows(&out);
    assert_eq!(
        found[0]["alts"][0]["result"]["gnomad"],
        json!({"status":"not_covered","reason":NOT_HELD})
    );
}

#[test]
fn the_frequency_note_counts_only_mitochondrial_alleles_among_those_left_out() {
    let vcf = HARDLY_READ.replace("chr1\t942934", "chrM\t3243");
    let args = ["vcf", "-", "--filter", "gnomad_af < 0.01"];
    let notes = String::from_utf8(pipe(service, &vcf, &args).0.stderr).unwrap();
    assert!(notes.contains("how common 3 of the alleles"), "{notes}");
    assert!(notes.contains("1 is mitochondrial (1 row)"), "{notes}");
    assert!(in_a_page::agrees(&service, &vcf, &args[2..]));
    let two = vcf.replacen("0/1:99", "1/2:99", 1).replace(
        "chrM\t3243\tROW_ELSEWHERE\tG\tT",
        "MT\t3243\tROW_ELSEWHERE\tG\tT,A",
    );
    let notes = String::from_utf8(pipe(service, &two, &args).0.stderr).unwrap();
    assert!(notes.contains("2 are mitochondrial (1 row)"), "{notes}");
}
