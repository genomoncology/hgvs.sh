//! Only layout supplied by the command may split a line or a cell.

use super::{command, gene, parse_row, refusal_row};
use hgvs_loopback::replay;
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], status: u16, body: &Value) -> Output {
    replay(command().args(args), status, &body.to_string())
        .unwrap()
        .0
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

fn json_line(bytes: &[u8], expected: &Value) {
    let line = text(bytes).strip_suffix('\n').unwrap();
    assert_eq!(serde_json::from_str::<Value>(line).unwrap(), *expected);
    assert!(!line.contains(char::is_control), "{line:?}");
    for hidden in HIDDEN.chars() {
        assert!(!line.contains(hidden), "{line:?}");
    }
}

const HIDDEN: &str = "\u{ad}\u{34f}\u{61c}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{2028}\u{2029}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2060}\u{2064}\u{2066}\u{2067}\u{2068}\u{2069}\u{fe0e}\u{fe0f}\u{feff}\u{e0041}";
const READABLE: &str = "éβ e\u{301} العربية עברית 👩🔬 ❤";

#[test]
fn names_show_a_gap_for_each_control_and_hidden_sign() {
    let signs: String = ('\0'..='\x1f')
        .chain('\x7f'..='\u{9f}')
        .chain(HIDDEN.chars())
        .collect();
    let name = format!(
        "{READABLE}{}end",
        signs.chars().map(|c| format!("x{c}")).collect::<String>()
    );
    let expected = format!("{READABLE}{}end\n", "x ".repeat(signs.chars().count()));
    let out = call(&["parse", "one"], 200, &parse_row("one", &name));
    assert_eq!(text(&out.stdout), expected);
    assert!(out.stderr.is_empty());
}

#[test]
fn json_keys_values_and_errors_survive_decoding() {
    let value = format!("{READABLE}\t\n\\u009b\x1b\x7f\u{80}\u{9b}\u{9f}{HIDDEN}");
    let mut row = parse_row("one", &value);
    row["extra"] = json!({(value.clone()):[value]});
    let out = call(&["--json", "parse", "one"], 200, &row);
    json_line(&out.stdout, &row);
    let error = json!({"error":{"code":"invalid_input","message":value}});
    let out = call(&["--json", "parse", "one"], 422, &error);
    json_line(&out.stderr, &error);
    let mut answer = gene::said("/gene/KRT87P?assembly=GRCh38")["reply"].clone();
    answer["extra"] = value.into();
    let out = call(&["--json", "gene", "KRT87P"], 200, &answer);
    answer["input"] = "KRT87P".into();
    json_line(&out.stdout, &answer);
}

#[test]
fn single_and_batch_diagnostics_are_one_line_per_refusal() {
    let mut wrong = Vec::new();
    for c in ['\x1b', '\x07', '\u{9b}', '\x7f', '\t', '\n', '\u{200b}'] {
        let name = format!("a{c}b");
        let error = refusal_row("two", "invalid_input", &name);
        let single = json!({"error":error["error"]});
        let batch = json!({"results":[parse_row("one",&name),error]});
        let one = call(&["parse", "two"], 422, &single);
        let two = call(&["parse", "one", "two"], 200, &batch);
        for (out, stdout, stderr) in [
            (one, "", "invalid_input: a b\n"),
            (two, "a b\n", "input 2 'two': invalid_input: a b\n"),
        ] {
            if text(&out.stdout) != stdout || text(&out.stderr) != stderr {
                wrong.push((
                    c,
                    text(&out.stdout).to_owned(),
                    text(&out.stderr).to_owned(),
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_batch_refusal_stays_between_its_neighbors_on_a_shared_pipe() {
    use std::io::{Read, pipe};
    let row = json!({"results":[
        parse_row("one", "A\u{200b}B"),
        refusal_row("two", "invalid_input", "C\u{9b}D"),
        parse_row("three", "E\x1bF")
    ]});
    let (mut reader, writer) = pipe().unwrap();
    replay(
        command()
            .args(["-q", "parse", "one", "two", "three"])
            .stdout(writer.try_clone().unwrap())
            .stderr(writer),
        200,
        &row.to_string(),
    )
    .unwrap();
    let mut lines = String::new();
    reader.read_to_string(&mut lines).unwrap();
    assert_eq!(lines, "A B\ninput 2 'two': invalid_input: C D\nE F\n");
}

#[test]
fn a_name_in_each_spelling_stays_in_its_column() {
    let mut wrong = Vec::new();
    for (verb, fixture, field) in [
        (
            "parse",
            include_str!("../../../../conformance/parse/genomic.json"),
            "hgvs",
        ),
        (
            "normalize",
            include_str!("../../../../conformance/normalize/shift-3prime.json"),
            "hgvs_g",
        ),
        (
            "g-to-c",
            include_str!("../../../../conformance/map/to-transcript.json"),
            "hgvs_c",
        ),
        (
            "c-to-g",
            include_str!("../../../../conformance/map/to-genome.json"),
            "hgvs_g",
        ),
    ] {
        let mut row: Value = serde_json::from_str(fixture).unwrap();
        let original = row[field].as_str().unwrap().to_owned();
        for c in ['\x1b', '\x07', '\u{9b}', '\x7f', '\t', '\n', '\u{2066}'] {
            row[field] = format!("{original}{c}end").into();
            let input = row["input"].as_str().unwrap();
            let out = call(&[verb, input], 200, &row);
            if text(&out.stdout) != format!("{original} end\n") || !out.stderr.is_empty() {
                wrong.push((
                    verb,
                    c,
                    text(&out.stdout).to_owned(),
                    text(&out.stderr).to_owned(),
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn annotation_and_transcript_names_keep_the_layout() {
    let input = "NC_000001.11:g.2000000C>T";
    let mut row: Value = serde_json::from_str(include_str!(
        "../../../../conformance/transcripts/overlap.json"
    ))
    .unwrap();
    row["names"][0]["hgvs_c"] = "NM_001304360.2:c.1\x1b[2J\nT\tA\u{9b}B".into();
    let names = format!(
        "{input}\tCFAP74\tNM_001304360.2:c.1 [2J T A B\tintron 1/38\t[canonical, mane_select]\tENST00000682832.2\n{input}\tCFAP74\tNM_001304360.1:c.-20+3701G>A\tintron 1/38\n"
    );
    let out = call(&["transcripts", input], 200, &row);
    assert_eq!(
        text(&out.stdout),
        format!("{input} (GRCh38, 2026-12-23, canonical set mane)\n{names}"),
        "{:?}",
        text(&out.stderr)
    );
    let out = call(
        &[
            "annotate",
            input,
            "--fields",
            "names.hgvs_c,names.mane_ensembl,names.location,names.label,names.catalog,names.strand",
            "--transcripts",
            "all",
        ],
        200,
        &row,
    );
    assert_eq!(text(&out.stdout), names, "{:?}", text(&out.stderr));
}

#[test]
fn newer_search_answers_are_safe_in_text_and_lossless_as_json() {
    let mut row = super::search::single("BRAF V600E", "GRCh38")["reply"].clone();
    row.as_object_mut().unwrap().remove("changes");
    row.as_object_mut().unwrap().remove("answer");
    row["new"] = "a\u{9b}b\u{200b}c".into();
    let out = call(&["search", "BRAF V600E"], 200, &row);
    assert_eq!(
        text(&out.stdout),
        "BRAF V600E\tnote: this kind of answer is newer than this version of hgvs\t{\"fits_canonical\":true,\"gene\":\"BRAF\",\"new\":\"a b c\"}\n"
    );
    json_line(
        &call(&["--json", "search", "BRAF V600E"], 200, &row).stdout,
        &row,
    );
}

#[test]
fn a_path_is_a_value_even_in_a_pipe() {
    for (flag, expected) in [
        ("--tsv", "path\n/a b c d e f\n"),
        ("--format=text", "/a b c d e f\n"),
    ] {
        let out = command()
            .args([
                flag,
                "--config",
                "/a\tb\nc\x1bd\u{2069}e\u{200b}f",
                "config",
                "path",
            ])
            .output()
            .unwrap();
        assert_eq!(text(&out.stdout), expected);
    }
}

#[test]
fn the_parser_does_not_let_a_bad_argument_format_its_error() {
    let out = command()
        .args(["parse", "--bad\x1b[2J\u{9b}x\u{202e}y\tz\nend"])
        .output()
        .unwrap();
    let arg = "--bad [2J x y z end";
    assert_eq!(
        text(&out.stderr),
        format!(
            "error: unexpected argument '{arg}' found\n\n  tip: to pass '{arg}' as a value, use '-- {arg}'\n\nUsage: hgvs parse [OPTIONS] [VARIANTS]...\n\nFor more information, try '--help'.\n"
        )
    );
}

#[test]
fn vcf_bytes_stay_while_the_id_and_sample_are_safe_to_read() {
    use std::fs;
    let folder = std::env::temp_dir().join(format!("vcf-display-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("in.vcf");
    let saved = folder.join("out.vcf");
    let vcf = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tA\u{200b}\u{200d}B−\u{fe0e}C\nchr1\t1\ta\u{2066}b\x1b[2J\u{9b}c′\u{fe0f}d\tA\tG\t50\tPASS\t.\tGT\t0/1\n";
    fs::write(&file, vcf).unwrap();
    let run = |args: &[&str]| {
        command()
            .args(["vcf", "--no-lookup"])
            .arg(&file)
            .args(args)
            .output()
            .unwrap()
    };
    let out = run(&["--out-format", "vcf"]);
    assert_eq!(text(&out.stdout), vcf, "{:?}", text(&out.stderr));
    let out = run(&["--out-format", "vcf", "-o", saved.to_str().unwrap()]);
    assert!(out.status.success(), "{:?}", text(&out.stderr));
    assert_eq!(fs::read(saved).unwrap(), vcf.as_bytes());
    let expected = json!({"row":1,"chrom":"chr1","pos":1,"id":"a\u{2066}b\x1b[2J\u{9b}c′\u{fe0f}d","ref":"A","alts":[{"alt":"G","status":"not_looked_up","reason":"lookup is off"}]});
    json_line(&run(&["--json"]).stdout, &expected);
    let out = run(&["--tsv", "--columns", "id,pos"]);
    assert_eq!(text(&out.stdout), "id\tpos\na b [2J c′ d\t1\n");
    let out = run(&["--filter", "depth > 1", "--sample", "other"]);
    assert!(
        text(&out.stderr).ends_with("This file has no sample 'other'. It has A  B− C.\n"),
        "{:?}",
        text(&out.stderr)
    );
}

#[test]
fn a_heading_is_displayed_without_changing_the_name_to_send() {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = command()
        .args([
            "table",
            "-",
            "--dry-run",
            "--gene-column",
            "1",
            "--dna-column",
            "2",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("Gene\tMy\u{200b}DNA\x1b[31m\nKRAS\tc.34G>A\n".as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        text(&out.stderr),
        "Headings: row 1. Gene: 'Gene' (1). DNA change: 'My DNA [31m' (2).\nNothing was sent.\n"
    );
    assert_eq!(text(&out.stdout), "row\tname\tnote\n2\tKRAS c.34G>A\t\n");
}

#[test]
fn other_replies_preserve_printable_text_and_expose_hidden_signs() {
    for (verb, fixture) in [
        (
            "validate",
            include_str!("../../../../conformance/validate/mismatch.json"),
        ),
        (
            "c-to-p",
            include_str!("../../../../conformance/map/protein-absent.json"),
        ),
    ] {
        let mut row: Value = serde_json::from_str(fixture).unwrap();
        row["input"] = "NM_004333.6:c.1A\u{200b}B".into();
        let expected = if verb == "validate" {
            "NM_004333.6:c.1A B\tinvalid (reference mismatch)\tthe bases fit GRCh37, perhaps by chance: NC_000001.10:g.942934A>T\n"
        } else {
            "NM_004333.6:c.1A B\tno protein prediction\n"
        };
        assert_eq!(
            text(&call(&[verb, "NM_004333.6:c.1A\u{200b}B"], 200, &row).stdout),
            expected
        );
    }
    let mut info: Value =
        serde_json::from_str(include_str!("../../../../conformance/info/one-build.json")).unwrap();
    info["version"] = "A\u{200b}B".into();
    assert_eq!(
        text(&call(&["info"], 200, &info).stdout).lines().next(),
        Some("Server version  A B")
    );
}

#[test]
fn shell_parser_repeats_only_safe_text() {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = command()
        .args(["shell", "--force-interactive"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("parse --bad\x1b[2J\u{9b}x\u{200b}y\n:quit\n".as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        text(&out.stderr).contains("error: unexpected argument '--bad [2J x y' found\n"),
        "{:?}",
        text(&out.stderr)
    );
    assert!(out.stdout.is_empty());
}

#[test]
fn rejected_line_breaks_do_not_consume_the_parsers_layout() {
    for value in ["\n", "\t", "\n\n"] {
        let out = command()
            .args(["--format", value, "info"])
            .output()
            .unwrap();
        let gap = " ".repeat(value.len());
        assert_eq!(
            text(&out.stderr),
            format!(
                "error: invalid value '{gap}' for '--format <FORMAT>'\n  [possible values: text, json, tsv]\n\nFor more information, try '--help'.\n"
            )
        );
    }
}

#[test]
fn hidden_signs_leave_one_gap_each_even_in_pictures() {
    let name = "🐈\u{200d}⬛ ©\u{fe0f} ⏱\u{fe0e} 🏳\u{fe0f}\u{200d}🌈 1\u{fe0f}\u{20e3}";
    let shown = "🐈 ⬛ ©  ⏱  🏳  🌈 1 \u{20e3}";
    let row = parse_row("one", name);
    assert_eq!(
        text(&call(&["parse", "one"], 200, &row).stdout),
        format!("{shown}\n")
    );
    json_line(&call(&["--json", "parse", "one"], 200, &row).stdout, &row);
}

#[test]
fn a_minus_or_a_hidden_sign_never_protects_the_next_sign() {
    let name = "c.529−\u{200d}8C>T 5′\u{fe0e}UTR A\u{301}\u{fe0f}B H3‑\u{200d}3A BRAF\u{202e}\u{200d}\u{fe0f}V600E";
    let shown = "c.529− 8C>T 5′ UTR A\u{301} B H3‑ 3A BRAF   V600E";
    let row = parse_row("one", name);
    let plain = call(&["parse", "one"], 200, &row);
    let tsv = call(&["--tsv", "parse", "one"], 200, &row);
    let error = json!({"error":{"code":"invalid_input","message":name}});
    let refused = call(&["parse", "one"], 422, &error);
    let header = "input\tstatus\tsyntax\thgvs\taccession\tmolecule\tlocation\tedit\tpredicted\terror_code\terror_message";
    let location = r#"{"point":{"anchor":{"number":942934}}}"#;
    let edit = r#"{"substitution":{"from":"A","to":"T"}}"#;
    assert_eq!(
        [
            text(&plain.stdout),
            text(&tsv.stdout),
            text(&refused.stderr)
        ],
        [
            format!("{shown}\n"),
            format!(
                "{header}\none\tok\thgvs.g\t{shown}\tNC_000001.11\tgenomic\t{location}\t{edit}\tfalse\t\t\n"
            ),
            format!("invalid_input: {shown}\n")
        ]
    );
    json_line(&call(&["--json", "parse", "one"], 200, &row).stdout, &row);
}
