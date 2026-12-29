//! Read the saved table independently, including the cell types that a text reader can't see.
use super::super::{command, lookups, pipe};
use super::ScratchDir;
use hgvs_sh::{Vcf, VcfStream, excel::Workbook};
use std::{fs, process::Command};

const FILE: &str = "##fileformat=VCFv4.2\n##reference=GRCh38\n\
##INFO=<ID=HGVS_my_note,Number=A,Type=String,Description=\"Notes\">\n\
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS\n\
chr17\t7673776\t00012\tG\tA,C\t1234567890123456\tPASS\tHGVS_my_note=%3D1+1,1/2\tGT:DP:AF\t1/2:31:0.25,0.75\n\
chr7\t140753336\t0013\tA\tT\t60.50\tPASS\tHGVS_my_note=a%26b<z>_x000D_\tGT:DP:AF\t1/1:40:0.1234567890123456\n";

#[test]
fn xlsx_has_the_sorted_table_with_its_types_and_sources() {
    let dir = ScratchDir::new("sorted");
    let book = dir.0.join("sorted.XLSX");
    let table = dir.0.join("expected.tsv");
    let args = [
        "vcf",
        "-",
        "--sort",
        "position desc",
        "--columns",
        "gene,Pos,alt,id,depth,genotype,allele_fraction,quality,hgvs_my_note,clinvar,releases",
    ];
    let run = |format: &[&str]| {
        let (out, _) = pipe(
            |call| {
                let (code, body, headers) = lookups::service(call);
                (
                    code,
                    body.replace("TP53", "SEPTIN2")
                        .replace("BRAF", "MARCHF1")
                        .replace("\"test\"", "\"2026-01\""),
                    headers,
                )
            },
            FILE,
            &[&args[..], format].concat(),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    let tsv = String::from_utf8(run(&["--tsv"])).unwrap();
    for word in [
        "SEPTIN2",
        "MARCHF1",
        "clinvar=2026-01",
        "names=2026-01",
        "'=1+1",
        "1/2",
        "het",
        "00012",
    ] {
        assert!(tsv.contains(word), "{tsv}");
    }
    fs::write(&table, &tsv).unwrap();
    run(&["-o", book.to_str().unwrap()]);
    let read = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .arg("-c")
        .arg(
            r#"
import re, sys, zipfile, xml.etree.ElementTree as ET
with zipfile.ZipFile(sys.argv[1]) as z:
    parts = {p: ET.fromstring(z.read(p)) for p in z.namelist()}
assert parts['_rels/.rels'][0].get('Target') == 'xl/workbook.xml'
rel = parts['xl/_rels/workbook.xml.rels'][0]
sheets = parts['xl/workbook.xml'].find('{*}sheets')
assert len(sheets) == 1 and sheets[0].get('{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id') == rel.get('Id')
assert rel.get('Target') == 'worksheets/sheet1.xml'
sheet = parts['xl/worksheets/sheet1.xml']
ns = '{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
assert sheet.tag == ns+'worksheet' and not sheet.findall('.//'+ns+'f')
expected = [line.rstrip('\n').split('\t') for line in open(sys.argv[2])]
rows = sheet.find(ns+'sheetData')
assert len(rows) == len(expected) == 4
for i, (row, values) in enumerate(zip(rows, expected), 1):
    assert len(row) == len(values)
    for j, (cell, value) in enumerate(zip(row, values)):
        at = chr(65+j)+str(i)
        assert cell.get('r') == at
        numeric = i > 1 and (j in (1,4) or j == 6 and i != 2 or j == 7 and i == 2)
        assert cell.get('t','n') == ('n' if numeric else 'inlineStr'), (at, value, cell.attrib)
        raw = cell.findtext(ns+'v' if numeric else ns+'is/'+ns+'t')
        actual = re.sub(r'_x([0-9A-Fa-f]{4})_',lambda m: chr(int(m[1],16)),raw)
        assert actual == value, (at,actual,value)
"#,
        )
        .arg(book)
        .arg(table)
        .output()
        .unwrap();
    assert!(
        read.status.success(),
        "{}",
        String::from_utf8_lossy(&read.stderr)
    );
}

#[test]
fn both_rust_saves_write_the_same_local_table_as_the_command() {
    let dir = ScratchDir::new("local");
    let input = dir.0.join("in.vcf");
    let out = dir.0.join("out.xlsx");
    fs::write(&input, FILE).unwrap();
    let rows = || {
        Workbook::open(fs::read(&out).unwrap())
            .unwrap()
            .read(0)
            .unwrap()
            .rows
    };
    let mut vcf = Vcf::open(&input).unwrap();
    vcf.set_note(1, "A", "=2+2").unwrap();
    assert_eq!(vcf.note_counts().unsaved, 1);
    vcf.save(&out).unwrap();
    assert_eq!(rows()[1].last().unwrap(), "'=2+2");
    assert_eq!(vcf.note_counts().unsaved, 0);
    vcf.set_note(1, "A", "=1+1").unwrap();
    vcf.save(&out).unwrap();
    let expected = rows();
    assert_eq!(
        expected[1],
        ["1", "chr17", "7673776", "00012", "G", "A", "'=1+1"]
    );
    assert_eq!(expected[2].last().unwrap(), "1/2");
    assert_eq!(expected[3].last().unwrap(), "a&b<z>_x000D_");
    VcfStream::open(&input).unwrap().save(&out).unwrap();
    assert_eq!(rows(), expected);
    let cli = command()
        .arg("vcf")
        .arg(input)
        .args(["--no-lookup", "--out-format", "xlsx"])
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    assert_eq!(cli.stdout, fs::read(&out).unwrap());
    VcfStream::open(dir.0.join("in.vcf"))
        .unwrap()
        .filter("position < 1")
        .save(&out)
        .unwrap();
    assert_eq!(rows().len(), 1);
    assert_eq!(&rows()[0][..6], &expected[0][..6]);
}

#[test]
fn a_sheet_counts_the_heading_and_each_alternate_and_never_replaces_a_good_file_on_failure() {
    let dir = ScratchDir::new("full");
    let input = dir.0.join("many.vcf");
    let out = dir.0.join("prior.xlsx");
    let prior = b"keep";
    fs::write(&out, prior).unwrap();
    let header =
        "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
    let rows = "chr1\t1\t.\tA\tC,G\t.\tPASS\t.\n".repeat(524_288);
    fs::write(&input, format!("{header}{rows}")).unwrap();
    let check = |reason: &str| {
        assert_eq!(fs::read(&out).unwrap(), prior);
        assert!(
            reason.contains("1048576") && reason.contains("1048575") && reason.contains("TSV"),
            "{reason}"
        );
    };
    let stopped = command()
        .arg("vcf")
        .arg(&input)
        .args(["--no-lookup", "--columns", "pos", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(stopped.status.code(), Some(2));
    check(&String::from_utf8_lossy(&stopped.stderr));
    let mut indexed = Vcf::open(&input).unwrap();
    indexed.set_note(1, "C", "keep this").unwrap();
    let refusal = indexed.save(&out).unwrap_err();
    assert_eq!(refusal.code(), "xlsx");
    check(&refusal.to_string());
    assert_eq!(indexed.note_counts().unsaved, 1);
    let refusal = VcfStream::open(&input).unwrap().save(&out).unwrap_err();
    assert_eq!(refusal.code(), "xlsx");
    check(&refusal.to_string());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn a_late_failure_delivers_no_partial_workbook() {
    let dir = ScratchDir::new("broken");
    let out = dir.0.join("prior.xlsx");
    fs::write(&out, "old workbook").unwrap();
    for (tail, reason) in [
        ("not a row\n".to_string(), "row"),
        (
            format!(
                "chr1\t5\t{}\tA\tT\t50\tPASS\t.\tGT\t0/1\n",
                "X".repeat(32768)
            ),
            "TSV",
        ),
    ] {
        let vcf = format!("{FILE}{tail}");
        for format in [
            vec!["--out-format", "xlsx"],
            vec!["-o", out.to_str().unwrap()],
        ] {
            let (result, _) = pipe(
                lookups::service,
                &vcf,
                &[&["vcf", "-", "--no-lookup"][..], &format].concat(),
            );
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert!(
                result.stdout.is_empty(),
                "{} bytes before failure",
                result.stdout.len()
            );
            assert!(
                !result.status.success()
                    && String::from_utf8_lossy(&result.stderr).contains(reason),
                "{result:?}"
            );
            assert_eq!(fs::read(&out).unwrap(), b"old workbook");
        }
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn table_reads_the_workbook_back_in_order() {
    let dir = ScratchDir::new("again");
    let out = dir.0.join("again.xlsx");
    let (made, _) = pipe(
        lookups::service,
        FILE,
        &[
            "vcf",
            "-",
            "--columns",
            "gene,hgvs_c,id",
            "-o",
            out.to_str().unwrap(),
        ],
    );
    assert!(made.status.success(), "{made:?}");
    let plan = command()
        .args([
            "table",
            "--dry-run",
            "--header-row",
            "1",
            "--dna-column",
            "hgvs_c",
        ])
        .arg(out)
        .output()
        .unwrap();
    let text = String::from_utf8(plan.stdout).unwrap();
    assert!(
        plan.status.success(),
        "{text} {}",
        String::from_utf8_lossy(&plan.stderr)
    );
    assert_eq!(
        text,
        "row\tname\tnote\n2\tNM_000546.6:c.1A>T\t\n3\tNM_000546.6:c.1A>T\t\n4\tNM_004333.6:c.1A>T\t\n"
    );
}

#[test]
fn the_default_workbook_keeps_every_transcript_and_the_release_in_both_rust_readers() {
    use super::super::in_a_page::complete;
    use hgvs_loopback::serve;
    use hgvs_sh::Client;
    let dir = ScratchDir::new("annotated");
    let input = dir.0.join("annotations.vcf");
    let out = dir.0.join("results.xlsx");
    let file = FILE.replace("chr7\t140753336\t0013\tA", "chr2\t1\t0013\tG");
    fs::write(&input, &file).unwrap();
    let reply = |call: &hgvs_loopback::Call| {
        let (code, body, headers) = complete(&lookups::service, call);
        // Give each transcript the same warning. Each line should say it once.
        (
            code,
            body.replace(r#""canonical":"#, r#""from_splice_site":2,"canonical":"#),
            headers,
        )
    };
    let (response, _) = pipe(reply, &file, &["--tsv", "vcf", "-"]);
    assert!(response.status.success(), "{response:?}");
    let tsv = String::from_utf8(response.stdout).unwrap();
    let expected: Vec<_> = tsv
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .collect();
    assert_eq!(expected.len(), 5, "{tsv}");
    let check = || {
        let book = Workbook::open(fs::read(&out).unwrap()).unwrap();
        let mut grid = book.read(0).unwrap();
        assert_eq!(grid.rows[0].last().unwrap(), "warnings");
        let near = "2 bases from a splice site, so it may affect splicing.";
        assert_eq!(grid.rows[1].last().unwrap(), near);
        // Both transcripts of the allele have it.
        for row in [3, 4] {
            assert_eq!(*grid.rows[row].last().unwrap(), near);
        }
        // Excel omits empty cells after the last value.
        for row in &mut grid.rows {
            assert!(row.len() <= expected[0].len());
            row.resize(expected[0].len(), String::new());
        }
        assert_eq!(grid.rows, expected);
    };
    serve(reply, |url| {
        let client = Client::new(url).unwrap();
        VcfStream::open(&input)
            .unwrap()
            .with_client(&client)
            .save(&out)
            .unwrap();
        check();
        Vcf::open(&input)
            .unwrap()
            .with_client(&client)
            .save(&out)
            .unwrap();
        check();
        Ok(())
    })
    .unwrap();
}

#[test]
fn late_undeclared_notes_stop_only_the_streamed_table_that_would_lose_them() {
    let dir = ScratchDir::new("undeclared");
    let input = dir.0.join("in.vcf");
    let header = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
    let plain = "chr1\t30\t.\tA\tG,T,C\t.\tPASS\tHGVS_my_note=.,.,.\n";
    let noted = "chr1\t31\t.\tA\tG,T,C\t.\tPASS\tHGVS_my_note=.,call%20again,.\n";
    fs::write(
        &input,
        format!("{header}{}{noted}{noted}", plain.repeat(4000)),
    )
    .unwrap();
    for suffix in ["xlsx", "tsv"] {
        let out = dir.0.join(format!("prior.{suffix}"));
        fs::write(&out, "prior").unwrap();
        let err = VcfStream::open(&input).unwrap().save(&out).unwrap_err();
        assert_eq!(err.first_unfinished(), Some(4001));
        for help in [
            "row 4001",
            "Vcf::save",
            "##INFO=<ID=HGVS_my_note,",
            "--columns",
        ] {
            assert!(err.to_string().contains(help), "{err}");
        }
        assert_eq!(fs::read(&out).unwrap(), b"prior");
        VcfStream::open(&input)
            .unwrap()
            .filter("position = 30")
            .save(&out)
            .unwrap();
        Vcf::open(&input).unwrap().save(&out).unwrap();
        let data = fs::read(&out).unwrap();
        if suffix == "xlsx" {
            let rows = Workbook::open(data).unwrap().read(0).unwrap().rows;
            assert_eq!(&rows[12002][5..], ["T", "call again"]);
        } else {
            assert!(
                String::from_utf8(data)
                    .unwrap()
                    .contains("\tT\tcall again\n")
            );
        }
    }
    let out = dir.0.join("out.vcf");
    VcfStream::open(&input).unwrap().save(&out).unwrap();
    assert!(fs::read_to_string(out).unwrap().ends_with(noted));
}

#[test]
fn both_rust_saves_choose_the_format_by_name_and_reject_unknown_extensions() {
    let dir = ScratchDir::new("suffix");
    let input = dir.0.join("in.vcf");
    fs::write(&input, FILE).unwrap();
    let table = command()
        .args(["--tsv", "vcf", "--no-lookup"])
        .arg(&input)
        .output()
        .unwrap();
    assert!(table.status.success(), "{table:?}");
    for indexed in [true, false] {
        let save = |ext: &str| {
            let out = dir.0.join(format!("prior.{ext}"));
            fs::write(&out, "prior").unwrap();
            let result = if indexed {
                Vcf::open(&input).unwrap().save(&out)
            } else {
                VcfStream::open(&input).unwrap().save(&out).map(drop)
            };
            (result, out)
        };
        let (result, out) = save("TsV");
        result.unwrap();
        assert_eq!(fs::read(out).unwrap(), table.stdout);
        for ext in ["vcf", "VCF.Gz", "vcf.bgz"] {
            let (result, out) = save(ext);
            result.unwrap();
            assert_eq!(
                fs::read(&out).unwrap().starts_with(&[31, 139]),
                ext != "vcf"
            );
            assert_eq!(Vcf::open(out).unwrap().count(None).unwrap(), 3);
        }
        for ext in ["csv", "txt", "xls", "json", "tsv.gz", "bgz"] {
            let (result, out) = save(ext);
            let err = result.unwrap_err();
            for offered in [".tsv", ".xlsx", ".vcf", ".vcf.gz", ".vcf.bgz"] {
                assert!(err.to_string().contains(offered), "{err}");
            }
            assert_eq!(fs::read(out).unwrap(), b"prior");
        }
    }
}

#[cfg(unix)]
#[test]
fn staging_is_private_until_commit_and_stdout_has_no_name_to_leave_behind() {
    let dir = ScratchDir::new("permissions");
    let out = Command::new("python3")
        .args(["-c", r#"
import os, pathlib, stat, subprocess, sys
exe, scratch, text = sys.argv[1:]
folder = pathlib.Path(scratch)
os.environ["TMPDIR"] = scratch
os.umask(0o022)
def mode(path):
    return stat.S_IMODE(path.stat().st_mode)
def temps():
    return list(folder.glob(".hgvs-vcf-*.tmp"))
def interrupt(args):
    with subprocess.Popen([exe, "vcf", "-", "--no-lookup", *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            row = text.splitlines(keepends=True)[-1]
            proc.stdin.write((text + row * 8000).encode())
            proc.stdin.flush()
            during = [mode(file) for file in temps()]
        finally:
            proc.kill()
            proc.wait()
        assert not proc.stdout.read()
        return during
assert interrupt(["--out-format", "xlsx"]) == [] and not temps(), temps()
prior = folder / "prior.xlsx"
prior.write_bytes(b"prior")
prior.chmod(0o600)
assert interrupt(["-o", prior]) == [0o600]
assert prior.read_bytes() == b"prior" and mode(prior) == 0o600
for mask, suffix, rights in [(0o022, "xlsx", 0o600), (0o077, "vcf.gz", 0o640), (0o027, "tsv", 0o604)]:
    os.umask(mask)
    path = folder / ("output." + suffix)
    args = [exe, "vcf", "-", "--no-lookup", "--out-format", suffix.split(".")[0], "-o", path]
    subprocess.run(args, input=text.encode(), check=True)
    assert mode(path) == 0o666 & ~mask, oct(mode(path))
    path.chmod(rights)
    subprocess.run(args, input=text.encode(), check=True)
    assert mode(path) == rights, oct(mode(path))
"#])
        .arg(command().get_program()).arg(&dir.0).arg(FILE).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
