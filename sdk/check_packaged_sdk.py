"""Package hgvs-sh and test it from an isolated Rust crate outside the workspace."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import threading
import gzip
from tempfile import TemporaryDirectory

if sys.version_info < (3, 11):
    os.execvp("python3.13", ["python3.13", *sys.argv])

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT / "sdk/python/tests"))
from checks import Checks
from server import LoopbackServer, ScriptedReply, conformance_handler  # noqa: E402

OUTSIDE_MAIN = r'''mod outside_vcf;
mod outside_table;
use hgvs_sh::{
    AnnotationRequest, BatchItem, BatchRequest, CToGRequest, CToPBatchRequest, CToPRequest,
    Client, ClientOptions, ClinVar, GToCRequest, NormalizeRequest, ParChromosome, Prediction,
    ReferenceCheck, Shift, TranscriptsRequest, ValidationRequest,
};
use std::{cell::Cell, num::NonZeroUsize, rc::Rc};

// Directory entries can still report length zero for an open file on Windows.
fn has_output(path: &std::path::Path) -> bool {
    use std::io::Read;
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut [0])).is_ok()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(job) = std::env::args().nth(1) {
        if let Some(kind) = job.strip_prefix("table-") { return outside_table::run(kind); }
        if job == "small-stack" {
            // Leave room for the caller on a default Windows main stack.
            std::thread::Builder::new().stack_size(512 * 1024)
                .spawn(|| outside_vcf::run("offline").unwrap())?.join().unwrap();
            return Ok(());
        }
        return outside_vcf::run(&job);
    }
    operations()
}

fn operations() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("HGVS_URL")?;
    let client = Client::new(&url)?;

    // 1-9: All nine operations in one-line form.
    let info = client.info()?;
    assert!(info.limits.max_batch_size.get() > 0);

    let parsed = client.parse("NP_004324.2:p.(V600E)")?;
    assert_eq!(parsed.result.hgvs, "NP_004324.2:p.(Val600Glu)");

    let validated = client.validate("NC_000001.11:g.942934A>T")?;
    assert_eq!(validated.result.reference_ok, ReferenceCheck::Checked(false));

    let normalized = client.normalize("NC_000001.11:g.12722688_12722689delTT")?;
    assert_eq!(normalized.result.allele_key.pos, 12722695);

    let transcripts = client.transcripts("NC_000001.11:g.2000000C>T")?;
    assert_eq!(transcripts.result.names.as_ref().unwrap().len(), 2);

    let mapped_c = client.g_to_c("NC_000007.14:g.140753336A>T")?;
    assert_eq!(mapped_c.result.hgvs_c, "NM_004333.6:c.1799T>A");

    let mapped_g = client.c_to_g("NM_004333.6:c.1799T>A")?;
    assert_eq!(mapped_g.result.hgvs_g, "NC_000007.14:g.140753336A>T");

    let protein = client.c_to_p("NM_004333.6:c.1799T>A")?;
    assert_eq!(protein.result.protein.prediction, Prediction::Known);
    assert_eq!(
        protein.result.protein.hgvs_p.as_deref(),
        Some("NP_004324.2:p.(Val600Glu)")
    );

    let annotated = client.annotate("NM_004333.6:c.1799T>A")?;
    assert_eq!(
        annotated
            .canonical()
            .and_then(|n| n.protein.as_ref())
            .and_then(|p| p.hgvs_p.as_deref()),
        Some("NP_004324.2:p.(Val600Glu)")
    );

    assert!(matches!(
        annotated.result.clinvar.as_ref(),
        Some(ClinVar::Records { records, .. })
            if records[0].classifications.as_ref().unwrap()[1].kind == "somatic_clinical_impact"
    ));

    // Owned String and &String inputs on the same methods.
    let owned = String::from("NM_004333.6:c.1799T>A");
    let _ = client.c_to_p(&owned)?;
    let _ = client.c_to_p(owned)?;

    // Option builders for changing defaults by name.
    let one_letter = client.c_to_p(
        CToPRequest::new("NM_004333.6:c.1799T>A")
            .three_letter(false)
            .predicted(false),
    )?;
    assert_eq!(one_letter.result.protein.hgvs_p.as_deref(), Some("NP_004324.2:p.V600E"));

    let syntax_only = client.validate(
        ValidationRequest::new("NC_000001.11:g.942934A>T").check_ref(false),
    )?;
    assert_eq!(syntax_only.result.reference_ok, ReferenceCheck::Unchecked);

    let left = client.normalize(
        NormalizeRequest::new("NC_000001.11:g.12722688_12722689delTT")
            .shift(Shift::FivePrime),
    )?;
    assert_eq!(left.result.moved_by, -5);

    let tx_grch37 = client.transcripts(
        TranscriptsRequest::new("NC_000001.11:g.2000000C>T")
            .assembly("GRCh37"),
    )?;
    assert_eq!(tx_grch37.result.assembly, "GRCh37");

    let explicit_tx = client.g_to_c(
        GToCRequest::new("NC_000007.14:g.140753336A>T")
            .transcript("NM_004333.6")
            .normalize(false),
    )?;
    assert_eq!(explicit_tx.result.transcript, "NM_004333.6");

    let par_y = client.c_to_g(
        CToGRequest::new("NM_004333.6:c.1799T>A")
            .in_par(ParChromosome::Y)
            .normalize(false),
    )?;
    assert_eq!(par_y.result.chrom(), "Y");

    let both = client.annotate(
        AnnotationRequest::new("NM_004333.6:c.1799T>A")
            .fields(["names", "clinvar"]),
    )?;
    assert!(matches!(
        both.result.clinvar.as_ref(),
        Some(ClinVar::Records { records, .. }) if records[0].variant_id.get() == 13961
    ));

    // Short-form batches and batch request builders.
    let v2 = "NM_004333.6:c.1799T>A";
    let c2p_rows: Vec<_> = client
        .c_to_p_batch(["NM_004333.6:c.1799T>A", v2])
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(c2p_rows.len(), 2);

    let c2p_short: Vec<_> = client
        .c_to_p_batch(
            CToPBatchRequest::new(["NM_004333.6:c.1799T>A"])
                .three_letter(false)
                .predicted(false),
        )
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(c2p_short.len(), 1);

    let parse_rows: Vec<_> = client
        .parse_batch(["NP_004324.2:p.(V600E)", "not-hgvs"])
        .collect::<Result<Vec<_>, _>>()?;
    assert!(matches!(parse_rows[0], BatchItem::Ok { .. }));
    assert!(matches!(parse_rows[1], BatchItem::Error { .. }));

    let _ = client
        .validate_batch(["NC_000001.11:g.942934A>T"])
        .collect::<Result<Vec<_>, _>>()?;
    let _ = client
        .normalize_batch(["NC_000001.11:g.12722688_12722689delTT"])
        .collect::<Result<Vec<_>, _>>()?;
    let _ = client
        .transcripts_batch(["NC_000001.11:g.2000000C>T"])
        .collect::<Result<Vec<_>, _>>()?;
    let _ = client
        .g_to_c_batch(["NC_000007.14:g.140753336A>T"])
        .collect::<Result<Vec<_>, _>>()?;
    let _ = client
        .c_to_g_batch(["NM_004333.6:c.1799T>A"])
        .collect::<Result<Vec<_>, _>>()?;
    let _ = client
        .annotate_batch(
            BatchRequest::new(["NM_004333.6:c.1799T>A"])
                .fields(["clinvar.records.variant_id"]),
        )
        .collect::<Result<Vec<_>, _>>()?;

    // Lazy iterator: with parallel = 1, does not consume past the first chunk.
    let pulled = Rc::new(Cell::new(0usize));
    let counter = Rc::clone(&pulled);
    let lazy_iter = (0..6).map(move |_| {
        counter.set(counter.get() + 1);
        "NM_004333.6:c.1799T>A"
    });
    let chunked = client
        .clone()
        .with_batch_size(NonZeroUsize::new(2).unwrap())
        .with_parallel(NonZeroUsize::new(1).unwrap())?;
    let first = chunked.c_to_p_batch(lazy_iter).next().unwrap()?;
    assert!(matches!(first, BatchItem::Ok { .. }));
    assert_eq!(pulled.get(), 2, "batch iterator must pull only one chunk");

    // Error accessors.
    let err = client.parse("not-hgvs").unwrap_err();
    assert_eq!(err.code(), "invalid_input");
    assert_eq!(err.status(), Some(422));
    assert!(!err.message().is_empty());
    assert_eq!(err.request_id(), Some("req-parse-bad"));
    assert!(err.details().is_some());

    // Client built from ClientOptions supplies its own defaults.
    let settings = ClientOptions {
        url: Some(url),
        assembly: Some("GRCh37".into()),
        fields: Some(vec!["clinvar.records.variant_id".into()]),
        ..Default::default()
    }
    .resolve()?;
    let configured = settings.build_client()?;
    let inherited_p = configured.c_to_p("NM_004333.6:c.1799T>A")?;
    assert_eq!(inherited_p.result.assembly, "GRCh37");
    let inherited_ann = configured.annotate("NM_004333.6:c.1799T>A")?;
    assert_eq!(inherited_ann.result.assembly, "GRCh37");
    assert!(matches!(
        inherited_ann.result.clinvar.as_ref(),
        Some(ClinVar::Records { records, .. }) if records[0].variant_id.get() == 13961
    ));
    let overridden = configured.c_to_p(
        CToPRequest::new("NM_004333.6:c.1799T>A").assembly("GRCh38"),
    )?;
    assert_eq!(overridden.result.assembly, "GRCh38");

    Ok(())
}
'''


def ensure_cargo_path() -> None:
    cargo_bin = str(Path.home() / ".cargo/bin")
    if cargo_bin not in os.environ.get("PATH", "").split(os.pathsep):
        os.environ["PATH"] = cargo_bin + os.pathsep + os.environ.get("PATH", "")


def main() -> None:
    ensure_cargo_path()
    subprocess.run(["cargo", "fetch", "--locked"], cwd=REPO_ROOT, check=True)

    with TemporaryDirectory(prefix="hgvs-packaged-sdk-") as raw_tmp:
        tmp = Path(raw_tmp)
        pkg_target = tmp / "pkg-target"
        subprocess.run(
            [
                "cargo",
                "package",
                "--locked",
                "--offline",
                "--no-verify",
                "--allow-dirty",
                "-p",
                "hgvs-sh",
                "--target-dir",
                str(pkg_target),
            ],
            cwd=REPO_ROOT,
            check=True,
        )
        crates = list((pkg_target / "package").glob("hgvs-sh-*.crate"))
        if len(crates) != 1:
            sys.exit(f"Expected one packaged hgvs-sh crate, found {crates}")
        crate_archive = crates[0]
        unpacked_root = tmp / "unpacked"
        unpacked_root.mkdir()
        with tarfile.open(crate_archive, "r:gz") as tar:
            tar.extractall(unpacked_root, filter="data")
        crate_dirs = [p for p in unpacked_root.iterdir() if p.is_dir()]
        if len(crate_dirs) != 1:
            sys.exit(f"Expected one unpacked directory, found {crate_dirs}")
        crate_dir = crate_dirs[0]

        app_dir = tmp / "outside-app"
        (app_dir / "src").mkdir(parents=True)
        (app_dir / "Cargo.toml").write_text(
            f"""[package]
name = "hgvs-outside-check"
version = "0.1.0"
edition = "2024"

[dependencies]
hgvs-sh = {{ path = "{crate_dir.as_posix()}" }}
""",
            encoding="utf-8",
        )
        shutil.copy2(REPO_ROOT / "Cargo.lock", app_dir / "Cargo.lock")
        (app_dir / "src/main.rs").write_text(OUTSIDE_MAIN, encoding="utf-8")

        shutil.copy2(REPO_ROOT / "sdk/outside_vcf.rs", app_dir / "src")
        shutil.copy2(REPO_ROOT / "sdk/outside_table.rs", app_dir / "src")
        from packaged_table import workbook, check_tables
        workbook(app_dir / "src/variants.xlsx")
        app_target = tmp / "app-target"
        subprocess.run(
            [
                "cargo",
                "build",
                "--offline",
                "--manifest-path",
                str(app_dir / "Cargo.toml"),
                "--target-dir",
                str(app_target),
            ],
            cwd=app_dir,
            check=True,
        )

        binary = app_target / "debug" / ("hgvs-outside-check.exe" if os.name == "nt" else "hgvs-outside-check")
        checks = Checks()
        check_tables(binary, app_dir, checks)
        with checks.case("client"), LoopbackServer() as server:
            env = dict(os.environ, HGVS_URL=server.url)
            subprocess.run([str(binary)], cwd=app_dir, env=env, check=True)

            # Verify recorded wire payloads for all nine one-line operations.
            expected_wire = [
                ("GET", "/info", None),
                ("POST", "/parse", {"variant": "NP_004324.2:p.(V600E)"}),
                (
                    "POST",
                    "/validate",
                    {
                        "variant": "NC_000001.11:g.942934A>T",
                        "check_ref": True,
                    },
                ),
                (
                    "POST",
                    "/normalize",
                    {
                        "variant": "NC_000001.11:g.12722688_12722689delTT",
                        "shift": "3prime",
                    },
                ),
                (
                    "POST",
                    "/transcripts",
                    {
                        "variant": "NC_000001.11:g.2000000C>T",
                    },
                ),
                (
                    "POST",
                    "/map/g-to-c",
                    {
                        "variant": "NC_000007.14:g.140753336A>T",
                        "normalize": True,
                    },
                ),
                (
                    "POST",
                    "/map/c-to-g",
                    {
                        "variant": "NM_004333.6:c.1799T>A",
                        "normalize": True,
                    },
                ),
                (
                    "POST",
                    "/map/c-to-p",
                    {
                        "variant": "NM_004333.6:c.1799T>A",
                        "three_letter": True,
                        "predicted": True,
                    },
                ),
                (
                    "POST",
                    "/annotate",
                    {
                        "variant": "NM_004333.6:c.1799T>A",
                        "transcripts": "canonical",
                    },
                ),
            ]
            # The last call explicitly overrides the configured GRCh37.
            override = (
                "POST",
                "/map/c-to-p",
                {
                    "variant": "NM_004333.6:c.1799T>A",
                    "assembly": "GRCh38",
                    "three_letter": True,
                    "predicted": True,
                },
            )
            for idx, (method, path, body) in [*enumerate(expected_wire), (-1, override)]:
                call = server.calls[idx]
                if call.method != method or call.path != path:
                    sys.exit(
                        f"Call {idx}: expected {method} {path}, got {call.method} {call.path}"
                    )
                if body is not None and call.json_body != body:
                    sys.exit(
                        f"Call {idx} ({path}): expected body {body!r}, got {call.json_body!r}"
                    )

        def answer(call):
            reply = conformance_handler(call)
            if call.path == "/annotate":
                for row in reply.body["results"]:
                    for name in row.get("names", []):
                        name["gene"] = "TP53"
                    if any(f.startswith("gnomad") for f in call.json_body["fields"]):
                        row["gnomad"] = {"status": "not_seen"}
                        reply.body["releases"]["gnomad"] = "synthetic"
            return reply

        with LoopbackServer(handler=answer) as server:
            env = dict(os.environ, HGVS_URL=server.url)
            connections = []
            accept = server._server.get_request

            def connected():
                request = accept()
                connections.append(request[1])
                return request

            server._server.get_request = connected
            with checks.case("small-stack"):
                small = tmp / "small-stack"
                small.mkdir()
                subprocess.run([binary, "small-stack"], cwd=small, env=env, check=True)
                assert not connections and not server.calls
            with checks.case("offline"):
                subprocess.run([binary, "offline"], cwd=app_dir, env=env, check=True)
                assert not connections and not server.calls
            with checks.case("online"):
                subprocess.run([binary, "online"], cwd=app_dir, env=env, check=True)
                assert server.calls
                for call in server.calls:
                    assert call.path == "/annotate"
                    assert call.json_body["assembly"] == "GRCh38"
                    assert call.json_body["variants"] == ["chr1|100|G|A|GRCh38"]
                    assert "private-id" not in json.dumps(call.json_body)

        with checks.case("saved VCF"), gzip.open(app_dir / "out.vcf.gz", "rt") as saved:
            fields = saved.read().splitlines()[-1].split("\t")
            assert fields[:7] == ["chr1", "100", "private-id", "G", "A", "99", "PASS"]
            assert "TP53" in fields[7]
            assert fields[8:] == ["GT:DP:GQ:AD", "0/1:40:99:20,20", "0/0:40:99:40,0", "0/0:40:99:40,0"]

        for job in (
            "parallel", "outage", "outage-choice", "outage-bar", "outage-save",
            "broken-online", "strict", "interrupt", "interrupt-stream", "interrupt-save", "header", "columns",
        ):
            together = threading.Barrier(2, timeout=4)
            started = threading.Event()
            release = threading.Event()

            def respond(call, job=job, release=release):
                if job == "parallel" and len(server.calls) <= 2:
                    together.wait()
                if job.startswith("interrupt"):
                    started.set()
                    if not release.wait(10):
                        raise TimeoutError("lookup did not stop")
                    return ScriptedReply(raw_http=b"", close_connection=True)
                if (job.startswith("outage") or job == "strict") and len(server.calls) == 2:
                    return ScriptedReply(raw_http=b"", close_connection=True)
                reply = answer(call)
                if job == "header":
                    if call.path == "/info":
                        reply.body = {**reply.body, "clinvar_combinations": True}
                    else:
                        for row in reply.body["results"]:
                            row["clinvar"] = {"status": "no_match"}
                return reply

            with checks.case(job), LoopbackServer(handler=respond) as server:
                env = dict(os.environ, HGVS_URL=server.url, HGVS_MAX_RETRIES="0",
                           HGVS_BATCH_SIZE="10" if job == "broken-online" else "1",
                           HGVS_PARALLEL="2" if job == "parallel" else "1")
                if job.startswith("interrupt"):
                    with subprocess.Popen([binary, job], cwd=app_dir, env=env, stdin=subprocess.PIPE) as child:
                        try:
                            assert started.wait(10), job
                            child.communicate(input=b"x", timeout=2)
                            assert child.returncode == 0, job
                        finally:
                            release.set()
                else:
                    subprocess.run([binary, job], cwd=app_dir, env=env, check=True, timeout=20)
                if job == "parallel":
                    assert sorted(c.json_body["variants"] for c in server.calls) == [
                        ["chr1|100|G|A|GRCh38"], ["chr1|200|G|A|GRCh38"], ["chr1|200|G|T|GRCh38"]]
                if job == "header":
                    assert [c.path for c in server.calls] == ["/info", "/annotate"] * 2
                    for call in server.calls[1::2]:
                        assert call.json_body["assembly"] == "GRCh37"
                        assert call.json_body["variants"] == ["chr1|100|G|A|GRCh37"]

    listed = subprocess.check_output(
        ["cargo", "package", "--locked", "--allow-dirty", "-p", "hgvs-sh", "--list"],
        cwd=REPO_ROOT,
        text=True,
    ).splitlines()
    for required in ("README.md", "LICENSE-MIT", "LICENSE-APACHE"):
        if required not in listed:
            sys.exit(f"Packaged hgvs-sh crate is missing {required}")

    checks.finish()
    print("Packaged hgvs-sh outside-in check passed.")


if __name__ == "__main__":
    main()
