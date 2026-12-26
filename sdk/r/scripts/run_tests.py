"""Build the self-contained R source tarball, install into an empty library, check, and test."""

from __future__ import annotations

import io
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import time

REPO_ROOT = Path(__file__).resolve().parents[3]
R_SDK_DIR = REPO_ROOT / "sdk/r"
TESTS_DIR = R_SDK_DIR / "tests"
PAGES = [R_SDK_DIR / "README.md", REPO_ROOT / "docs/r.md"]

sys.path.insert(0, str(TESTS_DIR))


def run(
    cmd: list[str],
    *,
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
    capture: bool = False,
) -> subprocess.CompletedProcess[str]:
    print(f"+ {' '.join(cmd)}", flush=True)
    return subprocess.run(
        cmd,
        cwd=cwd,
        env=env,
        check=True,
        text=True,
        capture_output=capture,
    )


def verify_tarball_contents(tarball: Path) -> None:
    size = tarball.stat().st_size
    print(f"Tarball: {tarball.name} ({size} bytes / {size / (1024 * 1024):.2f} MiB)", flush=True)
    with tarfile.open(tarball, "r:gz") as tf:
        names = tf.getnames()
        for license_name in ("LICENSE-MIT", "LICENSE-APACHE"):
            member = f"hgvssh/{license_name}"
            if member not in names:
                sys.exit(f"Tarball missing {member}")
            extracted = tf.extractfile(member)
            if extracted is None:
                sys.exit(f"Cannot read {member} from tarball")
            expected = (REPO_ROOT / license_name).read_bytes()
            if extracted.read() != expected:
                sys.exit(f"Tarball {member} differs from repository {license_name}")
        if any(n.endswith("/hgvs") or "/bin/hgvs" in n or "hgvs-cli" in n for n in names):
            sys.exit(f"Tarball must not contain CLI files: {[n for n in names if 'hgvs-cli' in n]}")
        if not any(n.endswith("vendor.tar.xz") or "/vendor/" in n for n in names):
            sys.exit("Tarball must bundle vendored Rust crates for offline installation")


def members(tarball: Path) -> dict[str, bytes]:
    """What a source package holds. R writes who packed it and when into DESCRIPTION, and the
    vendored crates are packed with the time of each file."""
    held = {}
    with tarfile.open(tarball, "r:gz") as tf:
        for member in tf:
            if member.isfile():
                body = tf.extractfile(member).read()
                if member.name.endswith("vendor.tar.xz"):
                    with tarfile.open(fileobj=io.BytesIO(body)) as vendored:
                        body = repr(sorted((one.name, one.size) for one in vendored)).encode()
                held[member.name] = re.sub(rb"(?m)^Packaged:.*\n", b"", body)
    return held


def check_bootstrap(r_bin: str, rscript: str, tarball: Path, tmp: Path, env: dict[str, str]) -> None:
    """R-universe clones the repository, runs bootstrap.R in the package's folder, and then a plain
    `R CMD build`: https://docs.r-universe.dev/publish/troubleshoot-build.html. That has to give the same package."""
    clone = tmp / "clone"
    for part in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "crates/hgvs-sdk", "sdk/r"):
        (clone / part).parent.mkdir(parents=True, exist_ok=True)
        if (REPO_ROOT / part).is_dir():
            shutil.copytree(REPO_ROOT / part, clone / part, ignore=lambda folder, _: {"rust"} if folder.endswith("sdk/r/src") else set())
        else:
            shutil.copy2(REPO_ROOT / part, clone / part)
    package = clone / "sdk/r"

    # Without that step, the installation says what is missing.
    bare = tmp / "bare"
    bare.mkdir()
    run([r_bin, "CMD", "build", "--no-manual", str(package)], cwd=bare, env=env)
    refused = subprocess.run([r_bin, "CMD", "INSTALL", "-l", str(bare), str(next(bare.glob("*.tar.gz")))],
                             cwd=bare, env=env, text=True, capture_output=True, check=False)
    said = refused.stdout + refused.stderr
    if refused.returncode == 0 or "Rscript bootstrap.R" not in said:
        sys.exit(f"A package without its Rust code must say how to put it in:\n{said}")

    run([rscript, "bootstrap.R"], cwd=package, env=env)
    run([rscript, "bootstrap.R"], cwd=package, env=env)  # A second time changes nothing.
    built = tmp / "bootstrapped"
    built.mkdir()
    run([r_bin, "CMD", "build", "--no-manual", str(package)], cwd=built, env=env)
    ours, theirs = members(tarball), members(next(built.glob("*.tar.gz")))
    different = sorted(name for name in ours.keys() | theirs.keys() if ours.get(name) != theirs.get(name))
    if different:
        sys.exit(f"bootstrap.R and build_tarball.py make different packages: {different}")
    print(f"bootstrap.R and a plain R CMD build give the same {len(ours)} files", flush=True)


def run_interrupt_test(rscript: str, install_lib: Path, env: dict[str, str]) -> None:
    """Prove real SIGINT interrupts a slow R call within 5 s and the same client still works."""
    from server import RTestLoopbackServer

    print("TEST real_sigint_interrupt_and_reuse ... ", end="", flush=True)
    r_code = f"""
.libPaths(c({install_lib.as_posix()!r}, .libPaths()))
suppressPackageStartupMessages(library(hgvssh, lib.loc = {install_lib.as_posix()!r}))
cli <- hgvs_client(url = Sys.getenv("HGVS_TEST_URL"), max_retries = 0L, timeout_ms = 15000L)
on.exit(close(cli), add = TRUE)
t0 <- proc.time()[["elapsed"]]
caught <- tryCatch({{
  hgvs_parse("__SLOW_INTERRUPT__", client = cli)
  "not_interrupted"
}}, interrupt = function(e) {{
  "interrupted"
}})
dt <- proc.time()[["elapsed"]] - t0
if (!identical(caught, "interrupted")) {{
  stop(paste("Expected interrupt, got:", caught))
}}
if (dt >= 5.0) {{
  stop(sprintf("Interrupt took %.3f s (>= 5.0 s)", dt))
}}
# Second call on the SAME client must still work immediately.
res <- hgvs_parse("NC_000001.11:g.942934A>T", client = cli)
if (!identical(res$hgvs, "NC_000001.11:g.942934A>T")) {{
  stop(paste("Second call failed:", paste(deparse(res), collapse = " ")))
}}
cat(sprintf("INTERRUPTED_OK dt=%.3f\\n", dt))
"""
    with RTestLoopbackServer() as srv:
        srv.reset_slow()
        child_env = dict(env, HGVS_TEST_URL=srv.url)
        # Restore SIGINT to SIG_DFL and start a new process group so inherited SIG_IGN
        # under job runners does not block R's SIGINT handler and the signal reaches R
        # even if Rscript wraps R in a child process.
        proc = subprocess.Popen(
            [rscript, "--vanilla", "-e", r_code],
            env=child_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            start_new_session=True,
            preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL),
        )
        try:
            if not srv.wait_slow_started(timeout=10.0):
                os.killpg(proc.pid, signal.SIGKILL)
                out, err = proc.communicate(timeout=5)
                sys.exit(f"Interrupt test never reached server.\nstdout:\n{out}\nstderr:\n{err}")
            t_sig = time.monotonic()
            os.killpg(proc.pid, signal.SIGINT)
            out, err = proc.communicate(timeout=10.0)
            elapsed = time.monotonic() - t_sig
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            out, err = proc.communicate(timeout=5)
            sys.exit(f"Interrupt test timed out waiting for Rscript.\nstdout:\n{out}\nstderr:\n{err}")
        finally:
            srv.release_slow()
        if proc.returncode != 0 or "INTERRUPTED_OK" not in out:
            sys.exit(
                f"Interrupt test failed (rc={proc.returncode}, wall={elapsed:.3f}s).\n"
                f"stdout:\n{out}\nstderr:\n{err}"
            )
        print(f"ok ({out.strip()})", flush=True)


def run_readme_examples(rscript: str, install_lib: Path, env: dict[str, str], srv_url: str) -> None:
    blocks = []
    for page in PAGES:
        found = re.findall(r"```r\n(.*?)```", page.read_text(encoding="utf-8"), flags=re.DOTALL)
        # The package under test is installed already, and check_guides.py follows the line that installs it.
        found = [block for block in found if not block.startswith("install.packages(")]
        if not found:
            sys.exit(f"No ```r examples found in {page}")
        blocks += found
    print(f"Running {len(blocks)} README example block(s)...", flush=True)
    for idx, block in enumerate(blocks):
        script = (
            f".libPaths(c({install_lib.as_posix()!r}, .libPaths()))\n"
            f"{block}\n"
        )
        run(
            [rscript, "--vanilla", "-e", script],
            env=dict(env, HGVS_URL=srv_url),
        )
    print(f"All {len(blocks)} README example block(s) passed.", flush=True)


def run_help_examples(rscript: str, install_lib: Path, env: dict[str, str], srv_url: str) -> None:
    """Run every \\examples{} block in sdk/r/man/*.Rd, including \\dontrun{} blocks, against loopback."""
    pages = sorted((R_SDK_DIR / "man").glob("*.Rd"))
    if len(pages) != 5:
        sys.exit(f"Expected 5 .Rd help pages in {R_SDK_DIR / 'man'}, found {len(pages)}")
    print(f"Running help examples from {len(pages)} .Rd file(s) (including \\dontrun)...", flush=True)
    with TemporaryDirectory(prefix="hgvs-r-rd-") as raw:
        work = Path(raw)
        for page in pages:
            out_r = work / f"{page.stem}.R"
            run(
                [rscript, "--vanilla", "-e", f"tools::Rd2ex({page.as_posix()!r}, {out_r.as_posix()!r}, commentDontrun = FALSE)"],
                cwd=work,
                env=env,
            )
            body = out_r.read_text(encoding="utf-8")
            script = (
                f".libPaths(c({install_lib.as_posix()!r}, .libPaths()))\n"
                f"suppressPackageStartupMessages(library(hgvssh, lib.loc = {install_lib.as_posix()!r}))\n"
                f"{body}\n"
            )
            run([rscript, "--vanilla", "-e", script], cwd=work, env=dict(env, HGVS_URL=srv_url))
        brca1 = work / "brca1.csv"
        if not brca1.is_file():
            sys.exit("hgvs_gene.Rd \\dontrun{} example did not write brca1.csv")
        csv_lines = brca1.read_text(encoding="utf-8").splitlines()
        cols = [c.strip('"') for c in csv_lines[0].split(",")] if csv_lines else []
        if (
            len(csv_lines) < 2
            or not {"row", "input", "gene", "hgvs_g", "hgvs_c", "hgvs_p", "clinvar_variant_id"}.issubset(cols)
            or '"BRCA1"' not in csv_lines[1]
            or '"NC_' not in csv_lines[1]
        ):
            sys.exit(f"hgvs_gene.Rd wrote unexpected brca1.csv: {csv_lines[:3]!r}")
    print(f"All {len(pages)} R help page example(s) passed.", flush=True)


def run_r_cmd_check(
    r_bin: str,
    tarball: Path,
    install_lib: Path,
    install_log: Path,
    tmp: Path,
    env: dict[str, str],
) -> None:
    check_dir = tmp / "r-cmd-check"
    check_dir.mkdir()
    # Nothing listens on port 1, so a help example that calls the service fails.
    check_env = dict(env, CARGO_NET_OFFLINE="true", HGVS_URL="http://127.0.0.1:1")
    proc = subprocess.run(
        [
            r_bin,
            "CMD",
            "check",
            "--no-manual",
            "--no-vignettes",
            f"--install=check:{install_log}",
            "-l",
            str(install_lib),
            "-o",
            str(check_dir),
            str(tarball),
        ],
        cwd=check_dir,
        env=check_env,
        text=True,
        capture_output=True,
        check=False,
    )
    print(proc.stdout, flush=True)
    if proc.stderr:
        print(proc.stderr, file=sys.stderr, flush=True)
    log_path = check_dir / "hgvssh.Rcheck/00check.log"
    log_text = log_path.read_text(encoding="utf-8", errors="replace") if log_path.is_file() else ""
    if proc.returncode != 0:
        sys.exit(f"R CMD check failed with exit {proc.returncode}")
    # Fail on any ERROR or WARNING line in R CMD check summary.
    if re.search(r"\b[1-9]\d*\s+ERROR", log_text) or re.search(r"\b[1-9]\d*\s+WARNING", log_text):
        sys.exit(f"R CMD check reported errors or warnings:\n{log_text}")
    if not re.search(r"checking examples \.\.\..*\bOK\b", log_text):
        sys.exit("R CMD check did not run the help examples")
    bare = [page.name for page in sorted((R_SDK_DIR / "man").glob("*.Rd")) if "\\examples{" not in page.read_text()]
    if bare:
        sys.exit(f"Help pages without an example: {', '.join(bare)}")


HELPERS = {"server.py", "existing_results.R"}


def test_files(folder: Path = TESTS_DIR) -> list[Path]:
    found = sorted(folder.rglob("test_*.R"))
    extra = sorted(
        p for p in folder.rglob("*")
        if p.is_file() and p.suffix in {".R", ".r", ".py"} and p not in found and p.name not in HELPERS
        and "__pycache__" not in p.parts
    )
    if extra:
        sys.exit(f"Unrun R test file(s): {', '.join(str(p.relative_to(folder)) for p in extra)}")
    if not found:
        sys.exit(f"No R test files found in {folder}")
    return found


def main() -> None:
    allow_missing = "--allow-missing-tarball" in sys.argv[1:]
    skip_r_cmd_check = "--skip-r-cmd-check" in sys.argv[1:]

    base_env = dict(os.environ)
    cargo_bin = str(Path.home() / ".cargo/bin")
    local_bin = str(Path.home() / ".local/bin")
    path_parts = base_env.get("PATH", "").split(os.pathsep)
    for extra in (cargo_bin, local_bin, "/opt/homebrew/bin", "/usr/local/bin"):
        if extra not in path_parts and Path(extra).is_dir():
            path_parts.insert(0, extra)
    base_env["PATH"] = os.pathsep.join(path_parts)
    base_env.setdefault("CARGO_TARGET_DIR", str((REPO_ROOT / "target").resolve()))

    r_bin = shutil.which("R", path=base_env["PATH"])
    rscript = shutil.which("Rscript", path=base_env["PATH"])
    if not r_bin or not rscript:
        sys.exit(f"R and Rscript are required on PATH (PATH={base_env['PATH']})")
    run([r_bin, "--version"], env=base_env)

    if not allow_missing:
        run([sys.executable, str(R_SDK_DIR / "scripts/check_schema_columns.py")], env=base_env)

    with TemporaryDirectory(prefix="hgvs-r-test-") as raw_tmp:
        tmp = Path(raw_tmp)
        install_lib = tmp / "empty-lib"
        install_lib.mkdir()
        tarball_path: Path | None = None

        build_script = R_SDK_DIR / "scripts/build_tarball.py"
        if build_script.is_file():
            out_dir = tmp / "dist"
            out_dir.mkdir()
            run([sys.executable, str(build_script), "--out", str(out_dir)], cwd=REPO_ROOT, env=base_env)
            tarballs = sorted(out_dir.glob("hgvssh_*.tar.gz"))
            if len(tarballs) != 1:
                sys.exit(f"Expected 1 source tarball, found {tarballs}")
            tarball_path = tarballs[0]
            verify_tarball_contents(tarball_path)
            check_bootstrap(r_bin, rscript, tarball_path, tmp, base_env)

            # Copy ONLY the tarball into a standalone directory outside the repo and install offline.
            isolated_dir = tmp / "isolated"
            isolated_dir.mkdir()
            isolated_tarball = isolated_dir / tarball_path.name
            shutil.copy2(tarball_path, isolated_tarball)
            install_env = dict(base_env, CARGO_NET_OFFLINE="true")
            install_env.pop("CARGO_TARGET_DIR", None)
            install_cmd = [
                r_bin,
                "CMD",
                "INSTALL",
                "--no-multiarch",
                "-l",
                str(install_lib),
                str(isolated_tarball),
            ]
            print(f"+ {' '.join(install_cmd)}", flush=True)
            install_proc = subprocess.run(
                install_cmd,
                cwd=isolated_dir,
                env=install_env,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                check=False,
            )
            print(install_proc.stdout, flush=True)
            if install_proc.returncode != 0:
                sys.exit(f"R CMD INSTALL failed with exit {install_proc.returncode}")
            install_log = tmp / "00install.out"
            install_log.write_text(install_proc.stdout, encoding="utf-8")
            if not skip_r_cmd_check:
                run_r_cmd_check(r_bin, isolated_tarball, install_lib, install_log, tmp, install_env)
        elif not allow_missing:
            sys.exit(f"Missing {build_script}")

        clean_dir = tmp / "workdir"
        clean_dir.mkdir()
        test_env = dict(base_env)
        test_env["HGVS_REPO_ROOT"] = str(REPO_ROOT)
        test_env["HGVS_TARBALL_PATH"] = str(tarball_path) if tarball_path else ""
        test_env["HGVS_INSTALL_LIB"] = str(install_lib)
        test_env["HGVS_PYTHON"] = sys.executable
        test_env["XDG_CONFIG_HOME"] = str(tmp / "xdg-config")
        test_env["XDG_STATE_HOME"] = str(tmp / "xdg-state")
        for key in (
            "HGVS_URL",
            "HGVS_API_KEY",
            "HGVS_CONFIG",
            "HGVS_PROFILE",
            "HGVS_ASSEMBLY",
            "HGVS_FIELDS",
            "HGVS_BATCH_SIZE",
            "HGVS_PARALLEL",
            "HGVS_ALLOW_INSECURE_HTTP",
            "HGVS_MAX_RETRIES",
            "HGVS_TIMEOUT_MS",
        ):
            test_env.pop(key, None)

        from server import RTestLoopbackServer

        with RTestLoopbackServer() as srv_a, RTestLoopbackServer() as srv_b:
            test_env["HGVS_TEST_URL"] = srv_a.url
            test_env["HGVS_TEST_URL_B"] = srv_b.url
            for test_file in test_files():
                if test_file.name == "test_gc_torture.R":
                    gc_env = dict(test_env, R_ENABLE_JIT="0")
                    run(
                        [rscript, "--vanilla", "--default-packages=base", str(test_file)],
                        cwd=clean_dir,
                        env=gc_env,
                    )
                else:
                    run([rscript, "--vanilla", str(test_file)], cwd=clean_dir, env=test_env)
            run_readme_examples(rscript, install_lib, test_env, srv_a.url)
            run_help_examples(rscript, install_lib, test_env, srv_a.url)

        sys.path.insert(0, str(REPO_ROOT / "sdk"))
        from check_connect import check_connect
        check_connect([rscript, "--vanilla", "-e", f"""
library(hgvssh, lib.loc = {install_lib.as_posix()!r})
cli <- hgvs_client()
cat("ready\\n")
tryCatch(hgvs_parse("x", client = cli), interrupt = function(e) cat("interrupted\\n"))
"""], cwd=clean_dir, env=test_env)

        run_interrupt_test(rscript, install_lib, test_env)


if __name__ == "__main__":
    main()
