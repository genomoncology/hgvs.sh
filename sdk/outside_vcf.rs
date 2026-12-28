// This program has only the packaged crate and the standard library.
use hgvs_sh::{Cancel, Client, Roles, Vcf, VcfStream};
use std::{error::Error, fs, io::Cursor};

const HEADER: &str =
    "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";
const ROW: &str = "chr1\t100\tprivate-id\tG\tA\t99\tPASS\t.";
const HET: &str = "0/1:40:99:20,20";
const REF: &str = "0/0:40:99:40,0";

pub fn run(job: &str) -> Result<(), Box<dyn Error>> {
    let text = format!("{HEADER}\n{ROW}\nchr1\t200\tb\tG\tA,T\t9\tLowQual\t.\n");
    fs::write("case.vcf", &text)?;
    fs::write(
        "trio.vcf",
        format!("{HEADER}\tFORMAT\tK\tF\tM\n{ROW}\tGT:DP:GQ:AD\t{HET}\t{REF}\t{REF}\n"),
    )?;
    fs::write("trio.ped", "fam K F M 1 2\nfam F 0 0 1 1\nfam M 0 0 2 1\n")?;
    fs::write(
        "tumor.vcf",
        format!("{HEADER}\tFORMAT\tT1\tN1\n{ROW}\tGT:DP:GQ:AD\t{HET}\t{REF}\n"),
    )?;
    match job {
        "offline" | "online" => examples(job, text),
        _ => faults(job),
    }
}

fn examples(job: &str, text: String) -> Result<(), Box<dyn Error>> {
    if job == "offline" {
        if let Some(folder) = std::env::var_os("HGVS_TEST_SHARE") {
            let dir = std::path::PathBuf::from(folder);
            let input = dir.join("input.vcf");
            let copy = dir.join("copy.tsv");
            fs::write(&input, &text)?;
            VcfStream::open(&input)?.filter("pass").save(&copy)?;
            assert!(fs::read_to_string(copy)?.contains("private-id\tG\tA"));
            assert_eq!(fs::read_to_string(input)?, text);
        }
        // a and c. One row may hold two variants.
        let summary = VcfStream::open("case.vcf")?.save("case.vcf.gz")?;
        assert_eq!(summary.rows_read(), 2);
        let passed = VcfStream::open("case.vcf")?
            .filter("pass")
            .save("passed.tsv")?;
        assert_eq!(passed.row_counts().kept, 1);
        assert!(fs::read_to_string("passed.tsv")?.contains("private-id\tG\tA"));
        Vcf::open("case.vcf")?.save("all.tsv")?;
        assert!(fs::read_to_string("all.tsv")?.contains("b\tG\tT"));
        let vcf = Vcf::open("case.vcf.gz")?;
        assert_eq!(vcf.count(None)?, 3);
        assert_eq!(vcf.count(Some("PASS"))?, 1);
        assert_eq!(vcf.count(Some("position > 200"))?, 0);
        let rows = vcf
            .rows()
            .order("position desc")
            .columns(["position", "alt"])
            .collect()?;
        assert_eq!(
            rows.iter()
                .map(|r| (r.row, r.alt.as_str()))
                .collect::<Vec<_>>(),
            [(2, "A"), (2, "T"), (1, "A")]
        );
        use hgvs_sh::vcf::Cell::Text;
        for (row, (pos, alt)) in rows.iter().zip([("200", "A"), ("200", "T"), ("100", "A")]) {
            assert_eq!(row.lines, vec![vec![Text(pos.into()), Text(alt.into())]]);
        }
        assert_eq!(vcf.choices("chromosome")?.values[0].count, Some(3));
        let streamed = VcfStream::open("case.vcf.gz")?
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(streamed.len(), 2);
        for (row, (number, pos, id, alts)) in streamed.iter().zip([
            (1, 100, "private-id", vec!["A"]),
            (2, 200, "b", vec!["A", "T"]),
        ]) {
            assert_eq!(
                (
                    row.row,
                    row.chrom.as_str(),
                    row.pos,
                    row.id.as_str(),
                    row.ref_allele.as_str()
                ),
                (number, "chr1", pos, id, "G")
            );
            assert_eq!(
                row.alts.iter().map(|a| a.alt.as_str()).collect::<Vec<_>>(),
                alts
            );
            assert!(row.alts.iter().all(|a| matches!(
                a.outcome,
                hgvs_sh::vcf::Outcome::NotLookedUp {
                    reason: "lookup is off"
                }
            )));
            assert_eq!(row.matched, None);
        }
        let mut pipe = VcfStream::read(Cursor::new(text))?
            .filter("pass")
            .into_iter();
        assert_eq!(pipe.next().unwrap()?.pos, 100);
        assert!(pipe.next().is_none());
        for err in [
            vcf.count(Some("rare")).unwrap_err(),
            vcf.rows().columns(["gene"]).collect().unwrap_err(),
            vcf.rows().order("gene").collect().unwrap_err(),
            vcf.effect_bars(None).unwrap_err(),
            vcf.choices("gene").unwrap_err(),
            VcfStream::open("case.vcf")?
                .filter("gene = TP53")
                .save("bad.vcf")
                .unwrap_err(),
        ] {
            assert_eq!(err.code(), "usage");
            assert!(err.to_string().contains("This needs a lookup"));
        }
        let local = Vcf::open("trio.vcf")?
            .ped("trio.ped")?
            .with_client(&Client::from_env()?);
        local.share_bars(None)?;
        local.family_counts(None)?;
        // A preceding question does not narrow the menu or choose a sample for it.
        assert_eq!(local.count(Some("both_copies"))?, 0);
        let offered = local.choices("new_in_child")?;
        assert_eq!(offered.values[0].value, "yes");
        assert_eq!(offered.values[0].count, Some(1));
        let pair = Vcf::open("tumor.vcf")?;
        assert_eq!(pair.choices("genotype").unwrap_err().code(), "sample_needed");
        let tumor = pair.roles(Roles::tumor_normal("T1", "N1"));
        assert_eq!(tumor.choices("genotype")?.values[0].value, "het");
        assert_eq!(tumor.sample("N1").choices("genotype")?.values[0].value, "ref");
        fs::write("gap.vcf", format!("{HEADER}\n{ROW}\n\n{ROW}\n"))?;
        let mut gap = Vcf::open("gap.vcf")?;
        assert_eq!(gap.unreadable().first[0].line, 5);
        assert!(gap.set_note(2, "A", "wrong").is_err());
        gap.set_note(3, "A", "check")?;
        let rows = gap.rows().collect()?;
        assert_eq!((rows[0].row, rows[0].note.as_str()), (1, ""));
        assert_eq!((rows[1].row, rows[1].note.as_str()), (3, "check"));
        assert_eq!(gap.save("gap-copy.vcf").unwrap_err().code(), "invalid_vcf");
        assert_eq!(gap.note_counts().unsaved, 1);
        // h. A directory lets the temporary file finish but refuses the rename.
        let mut vcf = Vcf::open("case.vcf.gz")?;
        vcf.set_note(2, "T", "Confirm by Sanger")?;
        fs::create_dir("directory")?;
        assert!(vcf.save("directory").is_err());
        assert_eq!(vcf.note_counts().unsaved, 1);
        assert!(!vcf.notes()[0].saved);
        vcf.save("noted.vcf.gz")?;
        assert_eq!(vcf.note_counts().unsaved, 0);
        let again = Vcf::open("noted.vcf.gz")?;
        let notes = again.notes();
        assert_eq!(
            (notes[0].row, notes[0].alt.as_str(), notes[0].note.as_str()),
            (2, "T", "Confirm by Sanger")
        );
        assert_eq!(again.count(None)?, 3);
        // Lose the last gzip footer after every data line was available.
        let mut bytes = fs::read("case.vcf.gz")?;
        bytes.truncate(bytes.len() - 4);
        fs::write("cut.vcf.gz", bytes)?;
        let error = VcfStream::open("cut.vcf.gz")?
            .save("cut-copy.vcf")
            .unwrap_err();
        assert_eq!(error.first_unfinished(), Some(3));
        assert!(!std::path::Path::new("cut-copy.vcf").exists());
        assert_eq!(
            Vcf::open("cut.vcf.gz").unwrap_err().first_unfinished(),
            Some(3)
        );
        // j. The strict iterator must deliver every preceding row, then stop.
        let broken = format!(
            "{HEADER}\n{}broken\n{ROW}\n",
            format!("{ROW}\n").repeat(89_999)
        );
        fs::write("broken.vcf", broken)?;
        let mut stream = VcfStream::open("broken.vcf")?.into_iter();
        for n in 1..90_000 {
            assert_eq!(stream.next().unwrap()?.row, n);
        }
        let error = stream.next().unwrap().unwrap_err();
        assert_eq!(
            (error.code(), error.first_unfinished()),
            ("invalid_vcf", Some(90_000))
        );
        assert!(stream.next().is_none());
        let indexed = Vcf::open("broken.vcf")?;
        assert_eq!(indexed.unreadable().first[0].line, 90_003);
        assert_eq!(indexed.count(None)?, 90_000);
        let cancel = Cancel::new();
        let mut iter = VcfStream::open("broken.vcf")?
            .with_cancel(cancel.clone())
            .into_iter();
        assert_eq!(iter.next().unwrap()?.row, 1);
        cancel.cancel();
        assert_eq!(iter.next().unwrap().unwrap_err().code(), "cancelled");
        assert!(iter.next().is_none());
        interrupt_pipe()?;
        stop_opening()?;
        interrupt_write()?;
        assert!(
            !fs::read_dir(".")?.any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp"))
        );
        return Ok(());
    }
    // b, d, e, f, g. Only the coordinate in the passed row can be requested.
    let client = Client::from_env()?;
    let vcf = Vcf::open("trio.vcf")?.ped("trio.ped")?.with_client(&client);
    let rows = vcf
        .rows()
        .filter("rare and pass and gene in (BRCA1, BRCA2, TP53)")
        .collect()?;
    assert_eq!(rows.iter().map(|r| r.row).collect::<Vec<_>>(), [1]);
    VcfStream::open("trio.vcf")?
        .with_client(&Client::from_env()?)
        .filter("pass")
        .save("out.vcf.gz")?;
    assert_eq!(Vcf::open("out.vcf.gz")?.count(None)?, 1);
    let de_novo = vcf.rows().filter("new_in_child and well_read").collect()?;
    assert_eq!(de_novo[0].alt, "A");
    let (all, rare) = (vcf.family_counts(None)?, vcf.family_counts(Some("rare"))?);
    for counts in [all, rare] {
        let hgvs_sh::vcf::DiagramData::Circles { parts, .. } = counts else {
            panic!()
        };
        assert_eq!(parts.iter().map(|s| s.count).sum::<usize>(), 1);
    }
    let vcf = Vcf::open("tumor.vcf")?
        .roles(Roles::tumor_normal("T1", "N1"))
        .with_client(&client);
    vcf.tumor_normal_counts(None)?;
    let hits = vcf.rows().filter("pass and tumor.allele_fraction >= 0.05 and normal.alt_reads = 0 and clinvar_tumor != missing").collect()?;
    assert!(hits.is_empty());
    Ok(())
}

fn faults(job: &str) -> Result<(), Box<dyn Error>> {
    let client = Client::from_env()?;
    let cancel = Cancel::new();
    let one = Vcf::open("case.vcf")?
        .with_client(&client)
        .with_cancel(cancel.clone());
    match job {
        "parallel" => {
            let rows = one.rows().filter("gene = TP53").collect()?;
            assert_eq!(
                rows.iter()
                    .map(|r| (r.row, r.alt.as_str()))
                    .collect::<Vec<_>>(),
                [(1, "A"), (2, "A"), (2, "T")]
            );
        }
        "outage" => {
            let error = one.count(Some("gene = TP53")).unwrap_err();
            assert_eq!(error.first_unfinished(), Some(2));
            assert!(!one.progress().done);
            assert!(one.progress().held.is_some());
            assert_eq!(one.count(Some("gene = TP53"))?, 3);
            let progress = one.progress();
            assert!(progress.done && progress.held.is_none());
            assert_eq!(progress.results, 3);
            assert_eq!(one.count(Some("gene = TP53"))?, 3);
        }
        "broken-online" => {
            fs::write(
                "middle.vcf",
                format!("{HEADER}\n{ROW}\n{ROW}\nbroken\n{ROW}\n"),
            )?;
            let mut rows = VcfStream::open("middle.vcf")?
                .with_client(&client)
                .into_iter();
            for row in [1, 2] {
                let ready = rows.next().unwrap()?;
                assert_eq!(
                    (ready.row, ready.pos, ready.alts[0].alt.as_str()),
                    (row, 100, "A")
                );
                assert!(ready.alts[0].outcome.reply().is_some());
            }
            let err = rows.next().unwrap().unwrap_err();
            assert_eq!(
                (err.code(), err.first_unfinished()),
                ("invalid_vcf", Some(3))
            );
            assert!(rows.next().is_none());
        }
        "outage-choice" | "outage-bar" => {
            let err = if job == "outage-choice" {
                one.choices("gene").unwrap_err()
            } else {
                one.effect_bars(None).unwrap_err()
            };
            assert_eq!(err.first_unfinished(), Some(2));
            assert!(one.progress().held.is_some());
            if job == "outage-choice" {
                let values = one.choices("gene")?.values;
                assert_eq!(values.len(), 1);
                assert_eq!(
                    (values[0].value.as_str(), values[0].count),
                    ("TP53", Some(3))
                );
            } else {
                let fresh = Vcf::open("case.vcf")?.with_client(&client);
                assert_eq!(one.effect_bars(None)?, fresh.effect_bars(None)?);
            }
            assert!(one.progress().done && one.progress().held.is_none());
        }
        "outage-save" => {
            let mut one = one;
            one.set_note(2, "T", "pending")?;
            fs::write("prior.vcf", "original")?;
            let err = one.save("prior.vcf").unwrap_err();
            assert_eq!(err.first_unfinished(), Some(2));
            assert_eq!(fs::read_to_string("prior.vcf")?, "original");
            assert_eq!(one.note_counts().unsaved, 1);
            one.save("prior.vcf")?;
            assert_eq!(one.note_counts().unsaved, 0);
            let saved = Vcf::open("prior.vcf")?;
            assert_eq!(saved.count(None)?, 3);
            assert_eq!(
                (
                    saved.notes()[0].alt.as_str(),
                    saved.notes()[0].note.as_str()
                ),
                ("T", "pending")
            );
            let text = fs::read_to_string("prior.vcf")?;
            let mut records = text.lines().filter(|l| !l.starts_with('#'));
            for prefix in [
                "chr1\t100\tprivate-id\tG\tA\t99\tPASS\t",
                "chr1\t200\tb\tG\tA,T\t9\tLowQual\t",
            ] {
                let line = records.next().unwrap();
                assert!(line.starts_with(prefix) && line.contains("TP53"), "{line}");
            }
            assert!(records.next().is_none());
        }
        "strict" => {
            let mut rows = VcfStream::open("case.vcf")?
                .with_client(&client)
                .into_iter();
            assert_eq!(rows.next().unwrap()?.pos, 100);
            let err = rows.next().unwrap().unwrap_err();
            assert_eq!(err.first_unfinished(), Some(2));
            assert!(rows.next().is_none());
        }
        "interrupt" | "interrupt-stream" | "interrupt-save" => {
            use std::{io::Read, time::Instant};
            let stop = cancel.clone();
            let clock = std::thread::spawn(move || {
                std::io::stdin().read_exact(&mut [0]).unwrap();
                let at = Instant::now();
                stop.cancel();
                at
            });
            fs::write("prior.vcf", "original")?;
            let mut one = one;
            one.set_note(1, "A", "keep this")?;
            let error = match job {
                "interrupt" => one.count(Some("gene = TP53")).unwrap_err(),
                "interrupt-stream" => VcfStream::open("case.vcf")?
                    .with_client(&client)
                    .with_cancel(cancel)
                    .save("prior.vcf")
                    .unwrap_err(),
                _ => one.save("prior.vcf").unwrap_err(),
            };
            let elapsed = clock.join().unwrap().elapsed();
            eprintln!("{job} returned after {elapsed:?}");
            assert_eq!(error.code(), "cancelled");
            assert_eq!(one.note_counts().unsaved, 1);
            assert!(!one.notes()[0].saved);
            assert_eq!(fs::read_to_string("prior.vcf")?, "original");
            assert!(
                !fs::read_dir(".")?.any(|e| e
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".tmp"))
            );
        }
        "header" => {
            let line = "clinvar = \"No record\"";
            let unnamed = format!("{}\n{ROW}\n", HEADER.replace("##reference=GRCh38\n", ""));
            fs::write("unnamed.vcf", unnamed)?;
            let named = Vcf::open("unnamed.vcf")?
                .assembly("GRCh37")?
                .with_client(&client);
            assert_eq!(named.count(Some(line))?, 1);
            let rows = VcfStream::open("unnamed.vcf")?
                .assembly("GRCh37")
                .with_client(&client)
                .filter(line)
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?;
            assert_eq!(rows[0].matched.as_deref(), Some(&["A".to_owned()][..]));
        }
        "columns" => {
            let choices = one.choices("gene")?;
            assert_eq!(
                (choices.values[0].value.as_str(), choices.values[0].count),
                ("TP53", Some(3))
            );
            let rows = one.rows().columns(["position", "gene"]).collect()?;
            assert_eq!(rows.len(), 3);
            for r in rows {
                assert_eq!(r.lines[0][1], hgvs_sh::vcf::Cell::Text("TP53".into()));
            }
        }
        _ => panic!("unexpected test job"),
    }
    Ok(())
}

// A producer has supplied one row, then stalls with its pipe still open.
fn interrupt_pipe() -> Result<(), Box<dyn Error>> {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    struct Waiting(mpsc::Receiver<()>);
    impl std::io::Read for Waiting {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.0.recv_timeout(Duration::from_secs(2));
            Ok(0)
        }
    }
    let (tx, rx) = mpsc::channel();
    let pipe = std::io::Read::chain(Cursor::new(format!("{HEADER}\n{ROW}\n")), Waiting(rx));
    let cancel = Cancel::new();
    let mut rows = VcfStream::read(pipe)?.with_cancel(cancel.clone()).into_iter();
    assert_eq!(rows.next().unwrap()?.pos, 100);
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        let at = Instant::now();
        cancel.cancel();
        at
    });
    let error = rows.next().unwrap().unwrap_err();
    let elapsed = stop.join().unwrap().elapsed();
    drop(tx);
    eprintln!("blocked read returned after {elapsed:?}");
    assert!(elapsed < Duration::from_millis(250));
    assert_eq!(
        (error.code(), error.first_unfinished()),
        ("cancelled", Some(2))
    );
    assert!(rows.next().is_none());
    Ok(())
}

fn interrupt_write() -> Result<(), Box<dyn Error>> {
    use std::time::{Duration, Instant};
    let data = format!("{HEADER}\n{}", format!("{ROW}\n").repeat(100_000));
    fs::write("many.vcf", &data)?;
    let cancel = Cancel::new();
    let mut vcf = Vcf::open("many.vcf")?.with_cancel(cancel.clone());
    let rows = vcf
        .rows()
        .filter("pass")
        .columns(["position", "alt"])
        .collect()?;
    assert_eq!(rows.len(), 100_000);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!((row.row, row.alt.as_str()), (i + 1, "A"));
    }
    vcf.set_note(1, "A", "pending")?;
    fs::write("prior.vcf", "original")?;
    let stop = std::thread::spawn(move || {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if fs::read_dir(".").unwrap().flatten().any(|f| {
                f.file_name().to_string_lossy().ends_with(".tmp")
                    && crate::has_output(&f.path())
            }) {
                let at = Instant::now();
                cancel.cancel();
                return at;
            }
            std::thread::yield_now();
        }
        panic!("no partial file appeared")
    });
    let error = vcf.save("prior.vcf").unwrap_err();
    eprintln!(
        "partial write returned after {:?}",
        stop.join().unwrap().elapsed()
    );
    assert_eq!(error.code(), "cancelled");
    assert_eq!(fs::read_to_string("prior.vcf")?, "original");
    assert_eq!(vcf.note_counts().unsaved, 1);
    assert!(!vcf.notes()[0].saved);
    let mut vcf = vcf.with_cancel(Cancel::new());
    vcf.save("prior.vcf")?;
    let again = Vcf::open("prior.vcf")?;
    assert_eq!(again.notes()[0].note, "pending");
    assert_eq!(again.count(None)?, 100_000);
    Ok(())
}

fn stop_opening() -> Result<(), Box<dyn Error>> {
    use std::{io::Read, sync::mpsc, time::Duration};
    struct Blocked(Cancel, mpsc::Receiver<()>);
    impl Read for Blocked {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            self.0.cancel();
            let _ = self.1.recv_timeout(Duration::from_secs(2));
            Ok(0)
        }
    }
    for prefix in ["", "#", "##fileformat=VCFv4.2\n#CHROM"] {
        for indexed in [false, true] {
            let stop = Cancel::new();
            let (tx, rx) = mpsc::channel();
            let pipe = Cursor::new(prefix).chain(Blocked(stop.clone(), rx));
            let start = std::time::Instant::now();
            let err = if indexed {
                Vcf::read_with_cancel(pipe, stop).unwrap_err()
            } else {
                VcfStream::read_with_cancel(pipe, stop).unwrap_err()
            };
            drop(tx);
            assert_eq!(err.code(), "cancelled");
            assert!(start.elapsed() < Duration::from_secs(1));
        }
    }
    let stop = Cancel::new();
    stop.cancel();
    assert_eq!(
        Vcf::open_with_cancel("no-such-file", stop.clone())
            .unwrap_err()
            .code(),
        "cancelled"
    );
    assert_eq!(
        VcfStream::open_with_cancel("no-such-file", stop)
            .unwrap_err()
            .code(),
        "cancelled"
    );
    Ok(())
}
