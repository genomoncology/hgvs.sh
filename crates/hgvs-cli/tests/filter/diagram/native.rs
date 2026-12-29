//! Reuse one public handle across changes to the question, source, file and service.
mod sizing;
use super::{Call, ScratchDir, files_dir, serve};
use hgvs_sh::{
    Cancel, Client, Vcf, VcfStream,
    vcf::{Cell, DiagramData},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read},
    num::NonZeroUsize,
    path::Path,
};

const HEADER: &str =
    "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
fn data(n: usize) -> String {
    let mut text = HEADER.to_string();
    for pos in 1..=n {
        text.push_str(&format!("chr1\t{pos}\t.\tA\tT\t99\tPASS\t.\n"));
    }
    text
}
fn client(url: &str) -> Client {
    Client::new(url)
        .unwrap()
        .with_parallel(NonZeroUsize::MIN)
        .unwrap()
        .with_batch_size(NonZeroUsize::new(200).unwrap())
}

fn reply(call: &Call, release: usize) -> (u16, String, Vec<(String, String)>) {
    let body: Value = serde_json::from_str(&call.body).unwrap();
    let mut row: Value = serde_json::from_str::<Value>(include_str!(
        "../../../../../conformance/files/single-sample/replies.json"
    ))
    .unwrap()["chr1|100|A|T"]
        .clone();
    row["names"].as_array_mut().unwrap().truncate(1);
    row["names_available"] = json!(1);
    if let Some(t) = body["transcripts"].as_array() {
        row["names"][0]["transcript"] = t[0].clone();
        row["names"][0]["hgvs_c"] = json!(format!("{}:c.10A>T", t[0].as_str().unwrap()));
    }
    row["names"][0]["gene"] = json!(if release == 0 { "BRAF" } else { "TP53" });
    row["names"][0]["consequence"] = json!(if release == 0 {
        "missense"
    } else {
        "synonymous"
    });
    row["clinvar"] = json!({"status":"no_match"});
    row.as_object_mut().unwrap().remove("gnomad");
    let results: Vec<_> = body["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            row["input"] = v.clone();
            row.clone()
        })
        .collect();
    (200,json!({"assembly":body["assembly"],"results":results,"releases":{"names":format!("edition-{release}"),"clinvar":"test"}}).to_string(),vec![])
}

#[test]
fn changing_build_replaces_answers() {
    let dir = ScratchDir::new("build");
    let path = dir.0.join("case.vcf");
    fs::write(
        &path,
        data(3)
            .replace("##reference=GRCh38\n", "")
            .replace("A\tT\t", "A\tT,C\t"),
    )
    .unwrap();
    let (_, calls) = serve(
        |c| reply(c, usize::from(c.body.contains("GRCh37"))),
        |url| {
            let mut v = Vcf::open(path)
                .unwrap()
                .with_client(&client(url))
                .assembly("GRCh38")
                .unwrap();
            v.set_note(2, "C", "keep").unwrap();
            assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 6);
            let v = v.assembly("GRCh37").unwrap();
            assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 0);
            assert_eq!(v.count(Some("gene = TP53")).unwrap(), 6);
            assert_eq!(
                (
                    v.notes()[0].row,
                    v.notes()[0].alt.as_str(),
                    v.notes()[0].note.as_str()
                ),
                (2, "C", "keep")
            );
            Ok(())
        },
    )
    .unwrap();
    assert!(calls.iter().any(|c| c.body.contains("GRCh37")));
}
#[test]
fn changing_client_replaces_answers() {
    let dir = ScratchDir::new("client");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(3)).unwrap();
    let (_, calls) = serve(
        |c| reply(c, 1),
        |second| {
            serve(
                |c| reply(c, 0),
                |first| {
                    let v = Vcf::open(path).unwrap().with_client(&client(first));
                    assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 3);
                    let v = v.with_client(&client(second));
                    assert_eq!(v.choices("gene").unwrap().values[0].value, "TP53");
                    assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 0);
                    Ok(())
                },
            )
        },
    )
    .unwrap();
    assert!(!calls.is_empty());
}

fn assert_effects(data: DiagramData, count: usize, effect: &str) {
    let DiagramData::Bars {
        total,
        bars,
        not_counted,
        unknown,
        ..
    } = data
    else {
        panic!()
    };
    assert_eq!(
        (total.count, not_counted.count, unknown.unwrap().count),
        (count, 0, 0)
    );
    let parts: Vec<_> = bars.iter().map(|s| (s.id.unwrap(), s.count)).collect();
    let expected = [
        "missense",
        "frameshift",
        "nonsense",
        "splice_site",
        "synonymous",
        "other",
    ]
    .map(|id| (id, if id == effect { count } else { 0 }));
    assert_eq!(parts, expected);
}

fn read_release(v: &mut Vcf, kind: &str, output: &Path) -> Result<(), hgvs_sh::VcfError> {
    match kind {
        "rows" | "sorted" => {
            let query = v.rows().columns(["position", "gene"]);
            let rows = if kind == "sorted" {
                query.filter("pass").order("position desc")
            } else {
                query
            }
            .collect()?;
            assert_eq!(rows.len(), 210);
            for (i, r) in rows.iter().enumerate() {
                let n = if kind == "sorted" { 210 - i } else { i + 1 };
                assert_eq!((r.row, &*r.alt), (n, "T"));
                assert_eq!(
                    r.lines,
                    vec![vec![Cell::Text(n.to_string()), Cell::Text("TP53".into())]]
                );
            }
        }
        "choices" => {
            let values = v.choices("gene")?.values;
            assert_eq!(values.len(), 1);
            assert_eq!((&*values[0].value, values[0].count), ("TP53", Some(210)));
        }
        "bars" => {
            assert_effects(v.effect_bars(Some("gene = TP53"))?, 210, "synonymous");
        }
        "save" => {
            v.save(output)?;
            let text = fs::read_to_string(output)?;
            let records: Vec<_> = text.lines().filter(|s| !s.starts_with('#')).collect();
            assert_eq!(records.len(), 210);
            for (i, r) in records.iter().enumerate() {
                assert!(
                    r.starts_with(&format!("chr1\t{}\t.\tA\tT\t99\tPASS\t", i + 1))
                        && r.contains("TP53")
                        && !r.contains("BRAF"),
                    "{r}"
                );
            }
            let notes = Vcf::open(output)?.notes();
            assert_eq!(notes.len(), 1);
            let note = &notes[0];
            assert_eq!(
                (note.row, &*note.alt, &*note.note, note.saved),
                (201, "T", "preserved", true)
            );
            assert_eq!(v.note_counts().unsaved, 0);
        }
        _ => assert_eq!(v.count(Some("gene = TP53"))?, 210),
    }
    Ok(())
}

fn change_release(kind: &str, always: bool) {
    let dir = ScratchDir::new(kind);
    let path = dir.0.join("case.vcf");
    let out = dir.0.join("out.vcf");
    fs::write(&path, data(210)).unwrap();
    fs::write(&out, "old destination").unwrap();
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let (_, seen) = serve(
        |c| {
            let n = calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // Stop a broken implementation from asking forever.
            if n >= 16 {
                return (400, "{}".into(), vec![]);
            }
            reply(c, if always { n } else { n.min(1) })
        },
        |url| {
            let mut v = Vcf::open(path).unwrap().with_client(&client(url));
            v.set_note(201, "T", "preserved").unwrap();
            let got = read_release(&mut v, kind, &out);
            if always {
                let e = got.unwrap_err();
                check("error", &e);
                assert_eq!(e.code(), "data_changed", "{kind} {e}");
                assert!(e.to_string().contains("changed"));
                assert_eq!(fs::read_to_string(out)?, "old destination");
                assert_eq!(v.note_counts().unsaved, 1);
            } else {
                got.unwrap();
            }
            Ok(())
        },
    )
    .unwrap();
    assert!((3..=16).contains(&seen.len()), "{kind} {}", seen.len());
}
#[test]
fn rows_restart() {
    change_release("rows", false);
    change_release("sorted", false);
}
#[test]
fn save_restarts() {
    change_release("save", false);
}
#[test]
fn choices_and_charts_restart() {
    for kind in ["choices", "bars", "count"] {
        change_release(kind, false);
    }
}
#[test]
fn restarts_are_bounded() {
    for kind in ["rows", "choices", "bars", "save", "count"] {
        change_release(kind, true);
    }
}

#[test]
fn a_replaced_table_invalidates_the_previous_plan() {
    let dir = ScratchDir::new("replace-table");
    let path = dir.0.join("case.csv");
    let rows = "Gene,cDNA\nKRAS,c.34G>A\n";
    fs::write(&path, rows).unwrap();
    let mut table = hgvs_sh::Table::open(&path).unwrap();
    table.plan().unwrap();
    replace_with_same_times(&path, rows);
    assert_eq!(table.plan().unwrap_err().code(), "file_changed");
}

fn replace_with_same_times(path: &std::path::Path, contents: &str) {
    let before = path.metadata().unwrap();
    fs::rename(path, path.with_extension("previous")).unwrap();
    fs::write(path, contents).unwrap();
    let times = fs::FileTimes::new().set_modified(before.modified().unwrap());
    #[cfg(windows)]
    let times = {
        use std::os::windows::fs::FileTimesExt;
        times.set_created(before.created().unwrap())
    };
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(times)
        .unwrap();
}

#[test]
fn a_changed_file_invalidates_even_cached_answers() {
    for change in ["size", "alt", "position", "replace", "gone"] {
        let dir = ScratchDir::new(change);
        let path = dir.0.join("case.vcf");
        let output = dir.0.join("out.vcf");
        let old = data(12500).replacen("A\tT\t", "A\tT,C,G\t", 1);
        fs::write(&path, &old).unwrap();
        fs::write(&output, "keep").unwrap();
        let mut v = Vcf::open(&path).unwrap();
        assert_eq!(v.count(None).unwrap(), 12502);
        v.set_note(1, "T", "original").unwrap();
        match change {
            "size" => fs::write(&path, data(3)).unwrap(),
            "alt" => fs::write(&path, old.replace("T,C,G", "G,C,T")).unwrap(),
            "position" => fs::write(&path, old.replace("chr1\t103\t", "chr1\t999\t")).unwrap(),
            "replace" => replace_with_same_times(&path, &old),
            _ => fs::rename(&path, dir.0.join("moved.vcf")).unwrap(),
        }
        assert!(v.count(None).is_err(), "cached count after {change}");
        for e in [
            v.count(None).unwrap_err(),
            v.rows().collect().unwrap_err(),
            v.choices("position").unwrap_err(),
            v.share_bars(None).unwrap_err(),
            v.effect_bars(None).unwrap_err(),
            v.family_counts(None).unwrap_err(),
            v.tumor_normal_counts(None).unwrap_err(),
            v.choices("gene").unwrap_err(),
            v.count(Some("rare")).unwrap_err(),
            v.set_note(1, "C", "bad").unwrap_err(),
            v.save(&output).unwrap_err(),
        ] {
            check("error", &e);
            assert_eq!(e.code(), "file_changed", "{change}: {e}");
            assert!(e.to_string().contains("changed"));
        }
        assert!(!v.progress().done);
        assert_eq!(fs::read_to_string(output).unwrap(), "keep");
        assert_eq!(v.note_counts().unsaved, 1);
        assert_eq!(v.notes()[0].note, "original");
    }
}

struct Paused(std::collections::VecDeque<io::Result<Vec<u8>>>);
impl Read for Paused {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(bytes) = self.0.pop_front() else {
            return Ok(0);
        };
        let bytes = bytes?;
        buf[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}
fn paused(at: usize) -> Paused {
    let bytes = data(2).into_bytes();
    Paused(
        [
            Ok(bytes[..at].to_vec()),
            Err(io::ErrorKind::WouldBlock.into()),
            Ok(bytes[at..].to_vec()),
        ]
        .into(),
    )
}
#[test]
fn pauses_preserve_each_streamed_row() {
    for at in [1, HEADER.len() - 2, data(1).len(), data(1).len() + 9] {
        let rows = VcfStream::read(paused(at))
            .unwrap()
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| (r.row, r.pos, r.alts[0].alt.as_str()))
                .collect::<Vec<_>>(),
            [(1, 1, "T"), (2, 2, "T")]
        );
    }
}
#[test]
fn pauses_preserve_saved_rows() {
    let dir = ScratchDir::new("paused");
    let path = dir.0.join("saved.vcf");
    for at in [data(1).len(), data(1).len() + 10] {
        VcfStream::read(paused(at)).unwrap().save(&path).unwrap();
        let body = fs::read_to_string(&path).unwrap();
        assert_eq!(
            body.lines()
                .filter(|l| !l.starts_with('#'))
                .collect::<Vec<_>>(),
            data(2).lines().skip(3).collect::<Vec<_>>()
        );
    }
}
#[test]
fn counts_and_filters_settle_build_identically() {
    for source in [
        data(1).replace("GRCh38", "GRCh37"),
        data(1).replace("##reference=GRCh38\n", ""),
    ] {
        let run = |extra: &[&str]| {
            super::super::pipe(
                |c| reply(c, 1),
                &source,
                &[&["--json", "vcf", "-"][..], extra].concat(),
            )
            .0
        };
        let counts = run(&["--counts"]);
        let filter = run(&["--filter", "pass"]);
        assert_eq!(counts.status.code(), Some(2));
        assert_eq!(counts.stderr, filter.stderr);
        assert_eq!(
            super::super::summary(&counts)["error"]["code"],
            "unsupported_assembly"
        );
        assert!(counts.stdout.is_empty());
        if source.contains("GRCh37") {
            let conflict = run(&["--counts", "--assembly", "GRCh38"]);
            assert_eq!(conflict.status.code(), Some(2));
            assert_eq!(
                conflict.stderr,
                run(&["--filter", "pass", "--assembly", "GRCh38"]).stderr
            );
        }
        for flag in ["--assembly", "--force-assembly"] {
            let counts = run(&["--counts", flag, "GRCh37"]);
            assert!(
                counts.status.success(),
                "{}",
                String::from_utf8_lossy(&counts.stderr)
            );
            let lines = serde_json::from_slice::<Vec<Value>>(&counts.stdout).unwrap();
            assert_eq!(lines.len(), 16);
            for line in lines {
                let filtered = run(&["--filter", line["filter"].as_str().unwrap(), flag, "GRCh37"]);
                assert!(
                    filtered.status.success(),
                    "{}",
                    String::from_utf8_lossy(&filtered.stderr)
                );
                let matched: Vec<_> = super::super::rows(&filtered)
                    .into_iter()
                    .map(|r| json!([r["row"], r["pos"], r["matched"]]))
                    .collect();
                let expected = match line["count"].as_u64().unwrap() {
                    0 => vec![],
                    1 => vec![json!([1, 1, ["T"]])],
                    other => panic!("unexpected count {other}"),
                };
                assert_eq!(matched, expected, "{line}");
            }
        }
    }
}

#[test]
fn outage_leaves_local_questions_usable() {
    let dir = ScratchDir::new("outage");
    let p = dir.0.join("data.vcf");
    fs::write(&p, data(3).replace("chr1", "2")).unwrap();
    let down = std::sync::atomic::AtomicBool::new(true);
    let (_, calls) = serve(
        |c| {
            if down.load(std::sync::atomic::Ordering::Relaxed) {
                (400, "{}".into(), vec![])
            } else {
                reply(c, 1)
            }
        },
        |url| {
            let v = Vcf::open(p).unwrap().with_client(&client(url));
            let e = v.count(Some("gene = TP53")).unwrap_err();
            check("error", &e);
            assert_eq!(
                (e.code(), e.first_unfinished()),
                ("connection_error", Some(1))
            );
            assert!(v.progress().held.is_some());
            check("progress", v.progress());
            assert_eq!(v.count(None).unwrap(), 3);
            assert_eq!(v.count(Some("position > 1")).unwrap(), 2);
            assert_eq!(
                v.rows()
                    .collect()
                    .unwrap()
                    .iter()
                    .map(|r| (r.row, &*r.alt))
                    .collect::<Vec<_>>(),
                [(1, "T"), (2, "T"), (3, "T")]
            );
            assert!(v.progress().done && v.progress().held.is_none());
            let values = v.choices("chromosome").unwrap().values;
            assert_eq!(values.len(), 1);
            assert_eq!((&*values[0].value, values[0].count), ("2", Some(3)));
            down.store(false, std::sync::atomic::Ordering::Relaxed);
            let service = client(url);
            let fresh = v.with_client(&service);
            assert!(fresh.progress().held.is_none());
            assert_eq!(fresh.count(Some("gene = TP53")).unwrap(), 3);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
}

#[test]
fn new_token_resumes_a_stopped_question() {
    let dir = ScratchDir::new("resume");
    let p = dir.0.join("data.vcf");
    fs::write(&p, data(3)).unwrap();
    let token = Cancel::new();
    let first = std::sync::atomic::AtomicBool::new(true);
    let (_, calls) = serve(
        |c| {
            if first.swap(false, std::sync::atomic::Ordering::Relaxed) {
                token.cancel();
            }
            reply(c, 1)
        },
        |url| {
            let mut v = Vcf::open(p)
                .unwrap()
                .with_client(&client(url))
                .with_cancel(token.clone());
            v.set_note(1, "T", "after").unwrap();
            assert_eq!(
                v.count(Some("gene = TP53")).unwrap_err().code(),
                "cancelled"
            );
            let v = v.with_cancel(Cancel::new());
            assert_eq!(v.count(Some("gene = TP53")).unwrap(), 3);
            assert_eq!(v.notes()[0].note, "after");
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
}

#[cfg(unix)]
#[test]
fn command_waits_for_nonblocking_stdin() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::{fd::OwnedFd, unix::net::UnixStream},
        process::Stdio,
    };
    let (reader, mut writer) = UnixStream::pair().unwrap();
    reader.set_nonblocking(true).unwrap();
    writer.write_all(data(1).as_bytes()).unwrap();
    let mut child = super::command()
        .args(["vcf", "-", "--no-lookup", "--json"])
        .stdin(OwnedFd::from(reader))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let first = lines.next().unwrap().unwrap();
    let _ = writer.write_all(&data(2).as_bytes()[data(1).len()..]);
    drop(writer);
    let second = lines.next().transpose().unwrap();
    assert!(lines.next().is_none());
    assert!(child.wait().unwrap().success());
    for (n, row) in [(1, first), (2, second.expect("row after pause"))] {
        let row: Value = serde_json::from_str(&row).unwrap();
        assert_eq!(
            (
                row["row"].clone(),
                row["pos"].clone(),
                row["alts"][0]["alt"].clone()
            ),
            (json!(n), json!(n), json!("T"))
        );
    }
}

// Check the actual JSON emitted, including every nested object and enum alternative.
fn conforms(root: &Value, s: &Value, v: &Value) -> bool {
    if let Some(r) = s["$ref"].as_str() {
        return conforms(root, root.pointer(&r[1..]).unwrap(), v);
    }
    if let Some(k) = s.get("const")
        && k != v
    {
        return false;
    }
    if let Some(e) = s["enum"].as_array()
        && !e.contains(v)
    {
        return false;
    }
    if let Some(t) = s.get("type") {
        let is = |ty: &Value| match ty.as_str().unwrap() {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "integer" => v.is_i64() || v.is_u64(),
            "number" => v.is_number(),
            "string" => v.is_string(),
            "boolean" => v.is_boolean(),
            "null" => v.is_null(),
            other => panic!("{other}"),
        };
        if !t.as_array().map_or_else(|| is(t), |ts| ts.iter().any(is)) {
            return false;
        }
    }
    if let Some(b) = s["oneOf"].as_array()
        && b.iter().filter(|x| conforms(root, x, v)).count() != 1
    {
        return false;
    }
    if let Some(b) = s["anyOf"].as_array()
        && !b.iter().any(|x| conforms(root, x, v))
    {
        return false;
    }
    if let Some(a) = v.as_array()
        && let Some(i) = s.get("items")
    {
        return a.iter().all(|x| conforms(root, i, x));
    }
    if let Some(required) = s["required"].as_array()
        && required
            .iter()
            .any(|k| v.get(k.as_str().unwrap()).is_none())
    {
        return false;
    }
    if let Some(fields) = s["properties"].as_object() {
        return fields
            .iter()
            .all(|(k, t)| v.get(k).is_none_or(|value| conforms(root, t, value)));
    }
    true
}

fn check(name: &str, value: impl serde::Serialize) {
    let v = serde_json::to_value(value).unwrap();
    let schema: Value = serde_json::from_slice(
        &fs::read(
            files_dir()
                .join("../../schemas/vcf")
                .join(format!("{name}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(conforms(&schema, &schema, &v), "{name}: {v}");
}
#[test]
fn schemas_cover_results_without_optional_fields() {
    let dir = ScratchDir::new("schemas");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(3) + "bad\n").unwrap();
    let mut v = Vcf::open(&path).unwrap();
    check("progress", v.progress());
    check("unreadable", v.unreadable());
    check("choices", v.choices("position").unwrap());
    check("choices", v.choices("chromosome").unwrap());
    check("diagram", v.share_bars(None).unwrap());
    check(
        "diagram",
        Vcf::open(files_dir().join("family-boy/variants.vcf"))
            .unwrap()
            .ped(files_dir().join("family-boy/family.ped"))
            .unwrap()
            .family_counts(None)
            .unwrap(),
    );
    check(
        "diagram",
        Vcf::open(files_dir().join("tumor-normal/variants.vcf"))
            .unwrap()
            .tumor_normal_counts(None)
            .unwrap(),
    );
    check(
        "row",
        VcfStream::open(&path)
            .unwrap()
            .into_iter()
            .next()
            .unwrap()
            .unwrap(),
    );
    check("error", v.count(Some("rare")).unwrap_err());
    check(
        "error",
        VcfStream::open(&path)
            .unwrap()
            .into_iter()
            .last()
            .unwrap()
            .unwrap_err(),
    );
    check("error", Vcf::open(dir.0.join("absent")).unwrap_err());
    check("error", v.count(Some("position =")).unwrap_err());
    check("allele", &v.rows().collect().unwrap()[0]);
    v.set_note(1, "T", "present").unwrap();
    check("note", &v.notes()[0]);
    check("note-counts", v.note_counts());
    check("allele", &v.rows().collect().unwrap()[0]);
}

#[test]
fn schemas_cover_refusals_and_successes() {
    let dir = ScratchDir::new("errors");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(1).replace("A\tT\t", "A\tT,C,G\t")).unwrap();
    serve(
        |call| {
            let mut body: Value = serde_json::from_str(&reply(call, 0).1).unwrap();
            for row in body["results"].as_array_mut().unwrap() {
                let input = row["input"].clone();
                let name = super::super::row_of(input.as_str().unwrap());
                if name.ends_with("|T") {
                    continue;
                }
                let problem = json!({"code":"reference_mismatch","message":"wrong base"});
                *row = json!({"status":"error","input":input,"error":problem});
                if name.ends_with("|G") {
                    row["extra"] = json!(42);
                }
            }
            (200, body.to_string(), vec![])
        },
        |url| {
            let service = client(url);
            let row = VcfStream::open(&path)
                .unwrap()
                .with_client(&service)
                .filter("pass")
                .into_iter()
                .next()
                .unwrap()
                .unwrap();
            let v = serde_json::to_value(&row).unwrap();
            assert_eq!(row.alts.len(), 3);
            assert!(row.alts[0].outcome.reply().is_some());
            for i in [1, 2] {
                assert_eq!(
                    row.alts[i].outcome.problem().unwrap().code,
                    "reference_mismatch"
                );
            }
            assert!(v["alts"][1].get("more").is_none());
            assert_eq!(v["alts"][2]["more"]["extra"], 42);
            check("row", row);
            let v = Vcf::open(&path).unwrap().with_client(&service);
            check("diagram", v.effect_bars(None).unwrap());
            for allele in v.rows().columns(["gene"]).collect().unwrap() {
                check("allele", allele);
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn a_new_transcript_list_replaces_the_old_answers() {
    let dir = ScratchDir::new("scope");
    let path = dir.0.join("case.vcf");
    fs::write(&path, data(2)).unwrap();
    let (_, calls) = serve(
        |c| reply(c, usize::from(c.body.contains("NM_000202.1"))),
        |url| {
            let v = Vcf::open(path).unwrap().with_client(&client(url));
            let v = v.transcripts(hgvs_sh::Transcripts::list(["NM_000201.1"]));
            let rows = v.rows().columns(["gene"]).collect().unwrap();
            assert_eq!(rows[0].lines[0][0], Cell::Text("BRAF".into()));
            let v = v.transcripts(hgvs_sh::Transcripts::list(["NM_000202.1"]));
            let rows = v.rows().columns(["gene"]).collect().unwrap();
            assert_eq!(rows[0].lines[0][0], Cell::Text("TP53".into()));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 2);
}

#[test]
fn settings_clear_progress_and_answers_but_keep_edits() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for setting in ["ped", "roles", "sample", "cancel"] {
        let dir = ScratchDir::new(setting);
        let path = dir.0.join("six.vcf");
        let source = fs::read_to_string(files_dir().join("family-boy/variants.vcf")).unwrap();
        fs::write(
            &path,
            source.lines().take(13).collect::<Vec<_>>().join("\n") + "\n",
        )
        .unwrap();
        let n = AtomicUsize::new(0);
        let (_, seen) = serve(
            |c| reply(c, n.fetch_add(1, Ordering::Relaxed)),
            |url| {
                let mut v = Vcf::open(path)
                    .unwrap()
                    .with_client(&client(url))
                    .sample("KID");
                v.set_note(1, "A", "keep").unwrap();
                assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 6);
                assert_eq!(v.choices("gene").unwrap().values[0].value, "BRAF");
                assert_effects(v.effect_bars(None).unwrap(), 6, "missense");
                let v = match setting {
                    "ped" => v.ped(files_dir().join("family-boy/family.ped")).unwrap(),
                    "roles" => v.roles(hgvs_sh::Roles {
                        child: Some("KID".into()),
                        father: Some("DAD".into()),
                        mother: Some("MUM".into()),
                        ..Default::default()
                    }),
                    "sample" => v.sample("DAD"),
                    _ => v.with_cancel(Cancel::new()),
                };
                assert_eq!(v.progress().looked_up, 0);
                assert!(v.progress().held.is_none());
                assert_eq!(v.choices("gene").unwrap().values[0].value, "TP53");
                let carried = if setting == "sample" { 2 } else { 6 };
                assert_effects(v.effect_bars(None).unwrap(), carried, "synonymous");
                assert_eq!(v.count(Some("gene = BRAF")).unwrap(), 0);
                let note = &v.notes()[0];
                assert_eq!(
                    (note.row, &*note.alt, &*note.note, note.saved),
                    (1, "A", "keep", false)
                );
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(seen.len(), 2, "{setting}");
    }
}

#[test]
fn a_pause_can_be_stopped() {
    struct Waiting(Cancel, usize);
    impl Read for Waiting {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.1 += 1;
            if self.1 == 3 {
                self.0.cancel();
            }
            Err(io::ErrorKind::WouldBlock.into())
        }
    }
    for indexed in [true, false] {
        let stop = Cancel::new();
        let pipe = Waiting(stop.clone(), 0);
        let e = if indexed {
            Vcf::read_with_cancel(pipe, stop).unwrap_err()
        } else {
            VcfStream::read_with_cancel(pipe, stop).unwrap_err()
        };
        check("error", &e);
        assert_eq!(e.code(), "cancelled");
    }
}

#[test]
fn a_change_during_lookup_invalidates_the_answer_and_save() {
    for action in ["count", "rows", "choices", "effects", "save"] {
        let dir = ScratchDir::new(action);
        let path = dir.0.join("before.vcf");
        let out = dir.0.join("out.vcf");
        let input = data(3).replace("A\tT\t", "A\tT,C,G\t");
        fs::write(&path, &input).unwrap();
        fs::write(&out, "unchanged").unwrap();
        serve(
            |c| {
                fs::write(&path, input.replace("T,C,G", "G,C,T")).unwrap();
                reply(c, 1)
            },
            |url| {
                let mut v = Vcf::open(&path).unwrap().with_client(&client(url));
                v.set_note(2, "T", "belongs on T").unwrap();
                let e = match action {
                    "count" => v.count(Some("gene = TP53")).unwrap_err(),
                    "rows" => v.rows().columns(["gene"]).collect().unwrap_err(),
                    "choices" => v.choices("gene").unwrap_err(),
                    "effects" => v.effect_bars(None).unwrap_err(),
                    _ => v.save(&out).unwrap_err(),
                };
                assert_eq!(e.code(), "file_changed", "{action}");
                assert!(!v.progress().done);
                let note = &v.notes()[0];
                assert_eq!(
                    (note.row, &*note.alt, &*note.note, note.saved),
                    (2, "T", "belongs on T", false)
                );
                assert_eq!(fs::read_to_string(&out)?, "unchanged");
                Ok(())
            },
        )
        .unwrap();
    }
}

#[cfg(unix)]
#[test]
fn stop_at_a_named_pipe_before_the_header_is_complete() {
    use std::{io::Write, process::Command, sync::mpsc, time::Duration};
    for indexed in [true, false] {
        let dir = ScratchDir::new("opening");
        let path = dir.0.join("input.vcf");
        assert!(
            Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let token = Cancel::new();
        let stop = token.clone();
        let (tx, rx) = mpsc::channel();
        let source = path.clone();
        let writer = std::thread::spawn(move || {
            let mut file = fs::File::options().write(true).open(source).unwrap();
            file.write_all(b"##fileformat=VCFv4.2\n#CHROM").unwrap();
            stop.cancel();
            rx.recv_timeout(Duration::from_secs(3))
        });
        let error = if indexed {
            Vcf::open_with_cancel(path, token).unwrap_err()
        } else {
            VcfStream::open_with_cancel(path, token).unwrap_err()
        };
        assert_eq!(error.code(), "cancelled");
        tx.send(()).unwrap();
        writer.join().unwrap().unwrap();
    }
}

fn metadata_change(change: impl FnOnce(&Path)) {
    let dir = ScratchDir::new("properties");
    let path = dir.0.join("input.vcf");
    let out = dir.0.join("saved.vcf");
    let input = data(210);
    fs::write(&path, &input).unwrap();
    let mut v = Vcf::open(&path).unwrap();
    v.set_note(205, "T", "keep").unwrap();
    assert_eq!(v.count(None).unwrap(), 210);
    change(&path);
    assert_eq!(v.count(None).unwrap(), 210);
    let rows = v.rows().columns(["position", "alt"]).collect().unwrap();
    assert_eq!(rows.len(), 210);
    for (n, row) in (1..=210).zip(rows) {
        assert_eq!(row.row, n);
        assert_eq!(
            row.lines,
            vec![vec![Cell::Text(n.to_string()), Cell::Text("T".into())]]
        );
    }
    v.save(&out).unwrap();
    let saved = fs::read_to_string(&out).unwrap();
    let expected = input.replace(
        "205\t.\tA\tT\t99\tPASS\t.",
        "205\t.\tA\tT\t99\tPASS\tHGVS_my_note=keep",
    );
    assert!(
        saved
            .lines()
            .filter(|l| !l.starts_with('#'))
            .eq(expected.lines().skip(3))
    );
    let notes = Vcf::open(out).unwrap().notes();
    assert_eq!(notes.len(), 1);
    let note = &notes[0];
    assert_eq!(
        (note.row, &*note.alt, &*note.note, note.saved),
        (205, "T", "keep", true)
    );
    assert_eq!(v.note_counts().unsaved, 0);
}

#[cfg(unix)]
#[test]
fn changing_permissions_keeps_the_index() {
    use std::os::unix::fs::PermissionsExt;
    metadata_change(|path| {
        let mode = fs::metadata(path).unwrap().permissions().mode();
        fs::set_permissions(path, fs::Permissions::from_mode(mode ^ 0o200)).unwrap();
    });
}

#[test]
fn linking_a_backup_keeps_the_index() {
    metadata_change(|path| fs::hard_link(path, path.with_extension("backup")).unwrap());
}

#[cfg(target_os = "macos")]
#[test]
fn tagging_a_file_keeps_the_index() {
    metadata_change(|path| {
        let tag = r#"<plist version="1.0"><array><string>Reviewed</string></array></plist>"#;
        assert!(
            std::process::Command::new("xattr")
                .args(["-w", "com.apple.metadata:_kMDItemUserTags", tag])
                .arg(path)
                .status()
                .unwrap()
                .success()
        );
    });
}

#[test]
fn repeating_a_question_retries_failed_lookups() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for kind in ["count", "rows", "choices", "bars", "save"] {
        let dir = ScratchDir::new(kind);
        let path = dir.0.join("case.vcf");
        let out = dir.0.join("out.vcf");
        fs::write(&path, data(210)).unwrap();
        fs::write(&out, "old destination").unwrap();
        let requests = AtomicUsize::new(0);
        let (_, calls) = serve(
            |c| match requests.fetch_add(1, Ordering::SeqCst) {
                0 | 1 => (400, "{}".into(), vec![]),
                _ => reply(c, 1),
            },
            |url| {
                let mut v = Vcf::open(path).unwrap().with_client(&client(url));
                v.set_note(201, "T", "preserved").unwrap();
                for attempt in 1..=2 {
                    let e = read_release(&mut v, kind, &out).unwrap_err();
                    assert_eq!(
                        (e.code(), e.first_unfinished()),
                        ("connection_error", Some(1)),
                        "{kind}"
                    );
                    assert_eq!(requests.load(Ordering::SeqCst), attempt, "{kind}");
                    assert_eq!(fs::read_to_string(&out)?, "old destination");
                    assert_eq!(v.note_counts().unsaved, 1);
                }
                read_release(&mut v, kind, &out).unwrap();
                assert!(v.progress().held.is_none());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[1].body, calls[2].body);
    }
}

#[test]
fn returning_to_a_discarded_release_is_a_data_change() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for (kind, parallel) in [
        ("count", 1),
        ("rows", 1),
        ("choices", 1),
        ("bars", 1),
        ("save", 1),
        ("count", 3),
        ("save", 3),
    ] {
        let dir = ScratchDir::new(kind);
        let path = dir.0.join("case.vcf");
        let out = dir.0.join("out.vcf");
        fs::write(&path, data(210)).unwrap();
        fs::write(&out, "old destination").unwrap();
        let requests = AtomicUsize::new(0);
        serve(
            |c| {
                let n = requests.fetch_add(1, Ordering::SeqCst);
                // The queue delivers answers in file order even when requests overlap.
                // Put the old reply in the middle of the first three batches.
                let old = if parallel == 1 {
                    n == 1
                } else {
                    n < 3 && c.body.contains("chr1|71|")
                };
                reply(c, usize::from(!old))
            },
            |url| {
                let service = client(url)
                    .with_parallel(NonZeroUsize::new(parallel).unwrap())
                    .unwrap()
                    .with_batch_size(NonZeroUsize::new(70).unwrap());
                let mut v = Vcf::open(path).unwrap().with_client(&service);
                v.set_note(201, "T", "preserved").unwrap();
                let e = read_release(&mut v, kind, &out).unwrap_err();
                assert_eq!(e.code(), "data_changed", "{kind} {e}");
                assert!(e.to_string().contains("changed"));
                assert!(
                    (4..=3 * parallel.max(2)).contains(&requests.load(Ordering::SeqCst)),
                    "{kind} {parallel}"
                );
                assert!(!v.progress().done && v.progress().held.is_none());
                assert_eq!(fs::read_to_string(&out)?, "old destination");
                assert_eq!(v.note_counts().unsaved, 1);
                read_release(&mut v, kind, &out).unwrap();
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn damaged_package_counts() {
    let dir = ScratchDir::new("damaged");
    let path = dir.0.join("file.vcf");
    fs::write(&path, data(2)).unwrap();
    serve(super::super::counts::damaged, |url| {
        let file = Vcf::open(&path).unwrap().with_client(&client(url));
        assert_eq!(file.count(Some("gene = TP53")).unwrap(), 0);
        assert_eq!(file.progress().failed, 2);
        let choices = json!(file.choices("gene").unwrap());
        assert_eq!(choices["failed"], 2);
        assert!(
            json!(file.choices("position").unwrap())
                .get("failed")
                .is_none()
        );
        let (charts, summary) = file.diagrams(Some("gene = TP53")).unwrap();
        assert_eq!(summary.faults(), 2);
        for (_, _, chart) in charts {
            assert_eq!(json!(chart.unwrap())["failed"], 2);
        }
        assert_eq!(file.count(Some("pass")).unwrap(), 2);
        Ok(())
    })
    .unwrap();
}
