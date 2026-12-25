//! `-o` with a name that ends in `.gz` or `.bgz`.

use super::{GRCH38_HEADER, TempDir, command};
use flate2::read::MultiGzDecoder;
use std::{fs, io::Read, path::Path};

/// The last block of a finished file, from the SAM specification, section 4.1.2.
const END: &[u8] = b"\x1f\x8b\x08\x04\0\0\0\0\0\xff\x06\0BC\x02\0\x1b\0\x03\0\0\0\0\0\0\0\0\0";

/// How many bytes each block holds, once unpacked. Every block says how long it is.
fn blocks(bytes: &[u8]) -> Vec<usize> {
    let mut sizes = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        assert_eq!(
            rest[..4],
            [0x1f, 0x8b, 8, 4],
            "a gzip header with an extra field"
        );
        assert_eq!(rest[10..16], *b"\x06\0BC\x02\0");
        let length = usize::from(u16::from_le_bytes([rest[16], rest[17]])) + 1;
        let (block, after) = rest.split_at(length);
        let mut text = Vec::new();
        MultiGzDecoder::new(block).read_to_end(&mut text).unwrap();
        sizes.push(text.len());
        rest = after;
    }
    sizes
}

fn run(input: &Path, output: &Path, form: &[&str]) {
    let paths = [input.to_str().unwrap(), "-o", output.to_str().unwrap()];
    let out = command()
        .args(["vcf", "--no-lookup"])
        .args(paths)
        .args(form)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty());
}

#[test]
fn a_name_that_ends_in_gz_gets_block_gzip_with_the_same_text() {
    let dir = TempDir::new("zipped").unwrap();
    // The numbers look random, so the text hardly shrinks.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut vcf = GRCH38_HEADER.to_owned();
    for row in 1..=20_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        vcf.push_str(&format!(
            "chr1\t{row}\t.\tG\tA\t.\tPASS\tX={state:x}\tGT\t0/1\n"
        ));
    }
    let empty = dir.write("empty.vcf", GRCH38_HEADER.as_bytes()).unwrap();
    let full = dir.write("full.vcf", vcf.as_bytes()).unwrap();
    for (input, form) in [
        (&full, &["--out-format", "vcf"][..]),
        (&full, &["--tsv"]),
        (&full, &["--out-format", "ndjson"]),
        (&full, &["--tsv", "--sort", "position desc"]),
        (&empty, &["--out-format", "vcf"]),
        (&empty, &["--out-format", "ndjson"]),
    ] {
        let plain = dir.path().join("out.txt");
        run(input, &plain, form);
        let plain = fs::read(plain).unwrap();
        for name in ["out.gz", "out.vcf.bgz", "OUT.VCF.GZ"] {
            let zipped = dir.path().join(name);
            run(input, &zipped, form);
            let zipped = fs::read(zipped).unwrap();
            assert!(zipped.ends_with(END), "{form:?} {name}");
            let sizes = blocks(&zipped);
            assert!(sizes.iter().all(|size| *size <= 65_536));
            assert_eq!(sizes.iter().sum::<usize>(), plain.len());
            assert_eq!(sizes.iter().filter(|size| **size == 0).count(), 1);
            let mut text = Vec::new();
            MultiGzDecoder::new(&zipped[..])
                .read_to_end(&mut text)
                .unwrap();
            assert_eq!(text, plain, "{form:?} {name}");
        }
    }
    // Any other name stays plain text.
    let named = dir.path().join("gz");
    run(&full, &named, &["--out-format", "vcf"]);
    assert_eq!(fs::read(named).unwrap(), vcf.as_bytes());
}

#[test]
fn a_run_that_fails_says_that_there_is_no_file() {
    let dir = TempDir::new("no-file").unwrap();
    let text =
        format!("{GRCH38_HEADER}chr1\t1\t.\tG\tA\t.\tPASS\t.\nchr1\tx\t.\tG\tA\t.\tPASS\t.\n");
    let input = dir.write("bad.vcf", text.as_bytes()).unwrap();
    for name in ["out.vcf", "out.vcf.gz"] {
        let output = dir.path().join(name);
        for form in ["--json", "--tsv"] {
            let out = command()
                .args([form, "vcf", "--no-lookup", input.to_str().unwrap()])
                .args(["-o", output.to_str().unwrap()])
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2));
            let body: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
            let message = body["error"]["message"].as_str().unwrap();
            assert!(
                message.ends_with("invalid position 'x'. No file was written."),
                "{message}"
            );
        }
    }
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        1,
        "only the input"
    );
}
