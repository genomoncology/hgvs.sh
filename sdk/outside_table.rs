// Job i. Only the installed public package and the standard library.
use hgvs_sh::{Cancel, Client, Table};
use std::{error::Error, fs};

const FIRST: &str = "NM_004333.6:c.1799T>A";
const SECOND: &str = "KRAS c.34G>A";
const FIX: &str = "NM_004333.6:c.1798_1799delinsAA";

pub fn run(kind: &str) -> Result<(), Box<dyn Error>> {
    if !matches!(kind, "csv" | "tsv" | "xlsx" | "jsonl") {
        return faults(kind);
    }
    let input = format!("variants.{kind}");
    let output = format!("checked.{kind}");
    let original = match kind {
        "xlsx" => include_bytes!("variants.xlsx").to_vec(),
        "jsonl" => format!(
            "{{\"ID\":\"001\",\"Variant\":\"{FIRST}\",\"extra\":[1.00,null]}}\r\n{{\"Variant\":\"{SECOND}\",\"ID\":\"002\",\"later\":true}}"
        ).into_bytes(),
        _ => format!("ID\tVariant\r\n001\t{FIRST}\r\n002\t{SECOND}")
            .replace('\t', if kind == "csv" { "," } else { "\t" }).into_bytes(),
    };
    fs::write(&input, &original)?;
    let mut table = Table::open(&input)?;
    let plan = table.plan()?;
    assert_eq!(plan.to_send.names, [FIRST, SECOND]);
    assert!(plan.tables[0].not_sent.iter().any(|c| c.heading == "ID"));
    assert_eq!(table.summary()?.open, 2);
    fs::write("planned", "")?;
    let client = Client::from_env()?;
    table.annotate(&client)?.save(&output)?;
    if kind == "xlsx" {
        table.save("no-extension")?;
        assert!(fs::read("no-extension")?.starts_with(b"PK"));
        assert!(table.save("wrong.xlsm").is_err());
    }
    let rows = table.rows()?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].ours["hgvs_g"], "NC_000007.14:g.140753336A>T");
    assert_eq!(rows[1].ours["hgvs_g"], "NC_000012.12:g.25245351C>T");
    assert!(table.differences()?.is_empty());
    assert!(
        table
            .reasons()?
            .iter()
            .any(|r| r.examples[0].names == [SECOND])
    );
    assert_eq!(table.summary()?.open, 0);
    table.correct(2, FIX)?;
    assert_eq!(table.plan()?.to_send.names, [FIX]);
    table.annotate(&client)?.save(format!("fixed.{kind}"))?;
    let rows = table.rows()?;
    assert_eq!(rows[0].corrected, Some(FIX));
    assert_eq!(
        rows[0].ours["hgvs_g"],
        "NC_000007.14:g.140753336_140753337delinsTT"
    );
    assert_eq!(rows[1].ours["hgvs_g"], "NC_000012.12:g.25245351C>T");
    assert!(table.save(&input).is_err());
    assert_eq!(fs::read(input)?, original);
    Ok(())
}

fn faults(job: &str) -> Result<(), Box<dyn Error>> {
    use std::io::{Cursor, Read};
    let client = Client::from_env()?;
    let cancel = Cancel::new();
    let text = format!("ID\tVariant\n001\t{FIRST}\n002\t{SECOND}\n");
    let prior = "prior.tsv";
    fs::write(prior, "original")?;
    fs::write("input.tsv", &text)?;
    let mut table = Table::open_with_cancel("input.tsv", cancel.clone())?;
    match job {
        "offline" => {
            let mut refused = Table::read(Cursor::new("Gene\tcDNA\n\tc.34G>A\n"))?;
            assert!(refused.plan()?.fault.is_some());
            assert!(refused.plan()?.to_send.names.is_empty());
            assert!(refused.annotate(&client).is_err());
            assert!(refused.save(prior).is_err());
            assert!(table.correct(1, FIX).is_err());
            assert_eq!(table.plan()?.to_send.names, [FIRST, SECOND]);
            table.correct(2, FIX)?;
            assert_eq!(table.annotate(&client).unwrap_err().code(), "plan_changed");
            assert_eq!(table.restore(2)?.names, [FIRST]);
            assert!(
                table
                    .page(&hgvs_sh::table::Which {
                        row: Some(99),
                        ..Default::default()
                    })?
                    .rows
                    .is_empty()
            );
            for bad in ["{\"Variant\":1}\n{", "{\"ID\":1,\"ID\":2}", "[]"] {
                fs::write("broken.jsonl", bad)?;
                assert!(Table::open("broken.jsonl").is_err());
            }
            // A short read, then a pause, then another row.
            struct Pause(bool);
            impl Read for Pause {
                fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                    if std::mem::take(&mut self.0) {
                        Err(std::io::ErrorKind::WouldBlock.into())
                    } else {
                        Ok(0)
                    }
                }
            }
            let pipe = Cursor::new(format!("Variant\n{FIRST}\n"))
                .chain(Pause(true))
                .chain(Cursor::new(format!("{SECOND}\n")));
            assert_eq!(Table::read(pipe)?.plan()?.to_send.names, [FIRST, SECOND]);
            struct Block(Cancel, std::sync::mpsc::Receiver<()>);
            impl Read for Block {
                fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                    self.0.cancel();
                    let _ = self.1.recv_timeout(std::time::Duration::from_secs(4));
                    Ok(0)
                }
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let start = std::time::Instant::now();
            let pipe = Cursor::new("Variant\n").chain(Block(cancel.clone(), rx));
            assert_eq!(
                Table::read_with_cancel(pipe, cancel.clone())
                    .unwrap_err()
                    .code(),
                "cancelled"
            );
            drop(tx);
            assert!(start.elapsed().as_secs() < 2);
            assert_eq!(
                Table::open_with_cancel("missing", cancel)
                    .unwrap_err()
                    .code(),
                "cancelled"
            );
        }
        "correct-build" => {
            table.annotate(&client)?;
            let old = "NC_000017.10:g.7577538C>T";
            for name in [old, "GRCh37-17-7577538-C-T"] {
                table.correct(2, name)?;
                assert_eq!(table.plan()?.to_send.names, [name]);
                table.annotate(&client)?.save("corrected.tsv")?;
                let rows = table.rows()?;
                assert_eq!(rows[0].ours["hgvs_g"], old);
                assert!(rows[0].ours["hgvs_data"].starts_with("GRCh37,"));
                assert!(rows[1].ours["hgvs_data"].starts_with("GRCh38,"));
            }
        }
        "conflict" => {
            let conflict = "NC_000017.10:g.7577538C>T; NC_000007.14:g.140753336A>T";
            let data = format!("ID\tVariant\n1\t{conflict}\n2\t{SECOND}\n");
            let mut read = Table::read(Cursor::new(data))?;
            table.correct(2, conflict)?;
            for t in [&mut read, &mut table] {
                assert_eq!(t.plan()?.to_send.names, [SECOND]);
                t.annotate(&client)?;
                let rows = t.rows()?;
                assert_eq!(rows[0].status, "not_read");
                assert!(rows[0].note.contains("build"), "{rows:?}");
            }
        }
        "labels" => {
            // The file name is not evidence. Column headings and explicit choices are.
            fs::write("hg19.csv", format!("Variant,hgvs_g\n{FIRST},001\n"))?;
            let mut named = Table::open("hg19.csv")?;
            named.annotate(&client)?.save("duplicate.csv")?;
            assert_eq!(
                named.rows()?[0].ours["hgvs_g"],
                "NC_000007.14:g.140753336A>T"
            );
            assert!(named.rows()?[0].ours["hgvs_data"].starts_with("GRCh38,"));
            let data = format!("Variant hg19\n{FIRST}\n");
            let mut column = Table::read(Cursor::new(data))?;
            assert!(column.plan()?.fault.is_some());
            column = column.assembly("GRCh37")?;
            assert_eq!(column.plan()?.to_send.names, [FIRST]);
            column.annotate(&client)?;
            assert!(column.rows()?[0].ours["hgvs_data"].starts_with("GRCh37,"));
        }
        "wrong-search" | "wrong-annotation" => {
            assert_eq!(
                table.annotate(&client).unwrap_err().code(),
                "invalid_response"
            );
            assert!(table.save(prior).is_err());
            assert_eq!(table.summary()?.open, 2);
        }
        "more" | "more-client" | "more-token" => {
            let mut one = Table::read(Cursor::new(format!("Variant\n{FIRST}\n")))?;
            one.annotate(&client)?;
            one.correct(2, FIX)?;
            let plan = one.plan()?;
            assert_eq!(plan.to_send.names, [FIX]);
            assert_eq!(plan.to_send.later.at_most, Some(0));
            if job == "more-token" {
                one = one.with_cancel(Cancel::new());
            }
            let next = if job == "more-client" {
                Client::from_env()?
            } else {
                client
            };
            assert_eq!(one.annotate(&next).unwrap_err().code(), "plan_changed");
            assert!(one.save(prior).is_err());
            assert_eq!(one.plan()?.to_send.later.frequencies, 1);
        }
        "io" => {
            let error = Table::open("missing.csv\x1b[1m").unwrap_err().to_string();
            assert!(!error.contains('\x1b'));
            assert!(
                error.contains("read") && error.contains("missing.csv"),
                "{error}"
            );
            table.annotate(&client)?;
            let error = table.save("absent/out.tsv").unwrap_err().to_string();
            assert!(
                error.contains("write") && error.contains("out.tsv"),
                "{error}"
            );
        }
        "pipe" => {
            let mut input = Table::open("source.tsv")?;
            input.annotate(&client)?;
            for name in ["source.tsv", "./source.tsv", "link.tsv"] {
                assert_eq!(input.save(name).unwrap_err().code(), "usage");
            }
            input.save("different.tsv")?;
        }
        "tabs" => {
            let mut book = Table::open("tabs.xlsx")?;
            assert!(book.plan()?.sheets[0].is_taken);
            let plan = book.plan_for(&client)?;
            assert!(plan.sheets[1].is_taken && plan.fault.is_none(), "{plan:?}");
            let mut explicit = Table::open("tabs.xlsx")?.assembly("GRCh37")?;
            assert!(explicit.plan()?.sheets[1].is_taken);
            explicit = explicit.assembly("GRCh38")?;
            assert!(explicit.plan()?.sheets[0].is_taken);
            for sheet in ["1", "hg38"] {
                let mut pinned = hgvs_sh::TableOptions {
                    sheet: Some(sheet.into()),
                    ..Default::default()
                }
                .open("tabs.xlsx")?;
                assert!(pinned.plan_for(&client)?.sheets[0].is_taken);
            }
        }
        "mixed" => {
            let old = "GRCh37-17-7577538-C-T";
            let new = "GRCh38-17-7577538-C-T";
            let data = format!("ID,Variant\n001,{old}\n002,{new}\n003,{old}\n");
            let mut mixed = hgvs_sh::TableOptions {
                address: true,
                ..Default::default()
            }
            .read(Cursor::new(data), "csv")?;
            assert_eq!(mixed.plan()?.to_send.names, [new, old]);
            mixed.annotate(&client)?.save("mixed.csv")?;
            let rows = mixed.rows()?;
            for (i, build, place) in [
                (0, "GRCh37", "NC_000017.10:g.7577538C>T"),
                (1, "GRCh38", "NC_000017.11:g.7577538C>T"),
                (2, "GRCh37", "NC_000017.10:g.7577538C>T"),
            ] {
                assert_eq!(rows[i].ours["hgvs_g"], place);
                assert_eq!(
                    rows[i].ours["hgvs_address"],
                    format!("/variant/{build}-17-7577538-C-T")
                );
                assert!(rows[i].ours["hgvs_data"].starts_with(build));
            }
        }
        "configured" => {
            table.annotate(&client)?;
            let rows = table.rows()?;
            assert_eq!(rows[0].ours["hgvs_g"], "NC_000007.13:g.140453136A>T");
            assert!(rows[0].ours["hgvs_data"].starts_with("GRCh37,"));
            assert_eq!(table.plan()?.tables[0].assembly, "GRCh37");
        }
        "switch" => {
            table.annotate(&client)?;
            assert_eq!(
                table.rows()?[0].ours["hgvs_g"],
                "NC_000007.14:g.140753336A>T"
            );
            assert!(table.plan()?.to_send.names.is_empty());
            table = table.assembly("GRCh37")?;
            assert_eq!(table.annotate(&client).unwrap_err().code(), "plan_changed");
            assert_eq!(table.plan()?.to_send.names, [FIRST, SECOND]);
            assert_eq!(table.summary()?.open, 2);
            table.annotate(&client)?;
            assert_eq!(
                table.rows()?[0].ours["hgvs_g"],
                "NC_000007.13:g.140453136A>T"
            );
            assert!(table.plan()?.to_send.names.is_empty());
            table = table.with_cancel(Cancel::new());
            assert_eq!(table.annotate(&client).unwrap_err().code(), "plan_changed");
            assert_eq!(table.plan()?.to_send.names, [FIRST, SECOND]);
            table.annotate(&client)?;
            let next = Client::from_env()?;
            assert!(table.plan()?.to_send.names.is_empty());
            assert_eq!(table.annotate(&next).unwrap_err().code(), "plan_changed");
            assert_eq!(table.annotate(&next).unwrap_err().code(), "plan_changed");
            assert_eq!(table.plan_for(&next)?.to_send.names, [FIRST, SECOND]);
            table.annotate(&next)?;
            assert!(table.rows()?[0].ours["hgvs_data"].contains("fresh"));
        }
        "stamp" => {
            table.annotate(&client)?;
            let original = fs::metadata("input.tsv")?.modified()?;
            fs::hard_link("input.tsv", "backup.tsv")?;
            assert_eq!(table.summary()?.open, 0);
            assert!(table.save("backup.tsv").is_err());
            assert_eq!(fs::read_to_string("backup.tsv")?, text);
            fs::write("replacement.tsv", text.replace("001", "010"))?;
            fs::File::options()
                .write(true)
                .open("replacement.tsv")?
                .set_modified(original)?;
            fs::rename("replacement.tsv", "input.tsv")?;
            assert_eq!(table.save(prior).unwrap_err().code(), "file_changed");
            assert_eq!(table.rows().unwrap_err().code(), "file_changed");
            fs::rename("backup.tsv", "input.tsv")?;
            assert_eq!(table.annotate(&client).unwrap_err().code(), "file_changed");
            let mut next = Table::open("input.tsv")?;
            fs::write("input.tsv", "Variant\n")?;
            assert_eq!(next.plan().unwrap_err().code(), "file_changed");
            fs::write("input.tsv", &text)?;
        }
        "correct-release" => {
            table.annotate(&client)?;
            table.correct(2, FIX)?;
            assert_eq!(table.plan()?.to_send.names, [FIX]);
            assert_eq!(table.annotate(&client).unwrap_err().code(), "plan_changed");
            assert!(table.save(prior).is_err());
            assert_eq!(table.plan()?.to_send.names, [FIX, SECOND]);
            table.annotate(&client)?;
            for row in table.rows()? {
                assert!(row.ours["hgvs_data"].contains("names fresh"));
            }
        }
        "follow" => {
            let plan = table.plan()?;
            assert_eq!(plan.to_send.names, [FIRST, SECOND]);
            assert_eq!(plan.to_send.later.frequencies, 2);
            table.annotate(&client)?;
            assert_eq!(table.rows()?[1].ours["gnomad_frequency"], "0.00000342331");
        }
        "release" | "unstable" => {
            if job == "unstable" {
                assert_eq!(table.annotate(&client).unwrap_err().code(), "data_changed");
                assert!(table.save(prior).is_err());
                assert_eq!(table.summary()?.open, 2);
            }
            table.annotate(&client)?;
            for row in table.rows()? {
                assert!(row.ours["hgvs_data"].contains("names fresh"), "{row:?}");
            }
        }
        "outage" | "row-error" => {
            if job == "outage" {
                assert_eq!(table.plan()?.to_send.names, [FIRST, SECOND]);
                assert!(table.annotate(&client).is_err());
                assert!(table.save(prior).is_err());
                assert_eq!(table.summary()?.open, 1);
            } else {
                table.annotate(&client)?;
                assert_eq!(table.summary()?.failed, 1);
            }
            assert_eq!(
                table.rows()?[0].ours["hgvs_g"],
                "NC_000007.14:g.140753336A>T"
            );
            if job == "row-error" {
                assert_eq!(table.plan()?.to_send.names, [SECOND]);
                assert_eq!(table.summary()?.failed, 1);
            }
            table.annotate(&client)?;
            assert_eq!(
                table.rows()?[1].ours["hgvs_g"],
                "NC_000012.12:g.25245351C>T"
            );
            assert_eq!(table.summary()?.failed, 0);
            table.annotate(&client)?;
        }
        "batch" => {
            let names: Vec<_> = (1..=121).map(|n| format!("NM_004333.6:c.{n}T>A")).collect();
            let mut many = Table::read(Cursor::new(format!("Variant\n{}\n", names.join("\n"))))?;
            assert_eq!(many.plan()?.to_send.names, names);
            many.annotate(&client)?;
            let rows = many.rows()?;
            assert_eq!(rows.len(), names.len());
            for (row, name) in rows.iter().zip(names) {
                assert_eq!(row.names, [name]);
                assert!(!row.is_open);
            }
        }
        "interrupt" => {
            std::thread::spawn(move || {
                std::io::stdin().read_exact(&mut [0]).unwrap();
                cancel.cancel();
            });
            assert_eq!(table.annotate(&client).unwrap_err().code(), "cancelled");
            assert_eq!(table.save(prior).unwrap_err().code(), "cancelled");
        }
        "write" => {
            // Large, opaque JSON values make the partial output observable without
            // generating thousands of distinct service answers.
            let row = format!(
                r#"{{"Variant":"{FIRST}","extra":["{}"]}}"#,
                "0".repeat(32768)
            );
            let data = format!("{row}\n").repeat(1024);
            let mut many = hgvs_sh::TableOptions {
                cancel: cancel.clone(),
                ..Default::default()
            }
            .read(Cursor::new(data), "jsonl")?;
            many.annotate(&client)?;
            let stop = std::thread::spawn(move || {
                let start = std::time::Instant::now();
                while start.elapsed().as_secs() < 15 {
                    if fs::read_dir(".").unwrap().flatten().any(|f| {
                        f.file_name().to_string_lossy().ends_with(".tmp")
                            && crate::has_output(&f.path())
                    }) {
                        cancel.cancel();
                        return;
                    }
                    std::thread::yield_now();
                }
                panic!("never saw partial output");
            });
            assert_eq!(many.save(prior).unwrap_err().code(), "cancelled");
            stop.join().unwrap();
        }
        _ => panic!("unrecognized table job"),
    }
    assert_eq!(fs::read_to_string(prior)?, "original");
    assert_eq!(fs::read_to_string("input.tsv")?, text);
    assert!(
        !fs::read_dir(".")?
            .flatten()
            .any(|f| f.file_name().to_string_lossy().ends_with(".tmp"))
    );
    Ok(())
}
