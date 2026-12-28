#!/usr/bin/env python3
"""Outside-in tests for install.sh covering every requirement and refusal."""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import ssl
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import threading
import time

import build

REPO_ROOT = Path(__file__).resolve().parents[1]
INSTALL_SH = REPO_ROOT / "install.sh"
VERSION = "0.1.0"
LICENSE_MIT = (REPO_ROOT / "LICENSE-MIT").read_bytes()
LICENSE_APACHE = (REPO_ROOT / "LICENSE-APACHE").read_bytes()

HOST_PLATFORMS = {
    ("Linux", "x86_64"): "linux-x86_64",
    ("Linux", "amd64"): "linux-x86_64",
    ("Linux", "aarch64"): "linux-aarch64",
    ("Linux", "arm64"): "linux-aarch64",
    ("Darwin", "arm64"): "darwin-arm64",
    ("Darwin", "aarch64"): "darwin-arm64",
    ("Darwin", "x86_64"): "darwin-x86_64",
    ("Darwin", "amd64"): "darwin-x86_64",
}


def asset_name(version: str = VERSION) -> str:
    key = (platform.system(), platform.machine())
    if key not in HOST_PLATFORMS:
        raise RuntimeError(f"Unsupported test host: {key[0]}/{key[1]}")
    return f"hgvs-{version}-{HOST_PLATFORMS[key]}.tar.gz"


def fake_hgvs_bytes(version: str = VERSION, body: str | None = None) -> bytes:
    return (body if body is not None else f"#!/bin/sh\necho 'hgvs {version}'\n").encode("utf-8")


@contextmanager
def sandbox() -> Iterator[tuple[Path, Path, Path]]:
    with TemporaryDirectory() as root_s:
        root = Path(root_s)
        home, tmp_dir = root / "home", root / "tmp"
        home.mkdir()
        tmp_dir.mkdir()
        yield root, home, tmp_dir


def make_tarball(path: Path, entries: list[tuple[str, bytes | str, str]]) -> str:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz", format=tarfile.USTAR_FORMAT) as tf:
        for name, data, kind in entries:
            info = tarfile.TarInfo(name=name)
            info.uid = info.gid = info.mtime = 0
            info.uname = info.gname = ""
            if kind == "file":
                assert isinstance(data, bytes)
                info.size = len(data)
                info.mode = 0o755 if name == "hgvs" else 0o644
                tf.addfile(info, io.BytesIO(data))
            elif kind in ("symlink", "hardlink"):
                assert isinstance(data, str)
                info.type = tarfile.SYMTYPE if kind == "symlink" else tarfile.LNKTYPE
                info.linkname = data
                tf.addfile(info)
            else:
                raise ValueError(kind)
    raw = buf.getvalue()
    path.write_bytes(raw)
    return hashlib.sha256(raw).hexdigest()


def make_release(
    release_dir: Path,
    *,
    version: str = VERSION,
    hgvs_bytes: bytes | None = None,
    entries: list[tuple[str, bytes | str, str]] | None = None,
    checksums_text: str | None = None,
    write_checksums: bool = True,
) -> tuple[Path, Path]:
    release_dir.mkdir(parents=True, exist_ok=True)
    name = asset_name(version)
    archive = release_dir / name
    if entries is None:
        entries = [
            ("hgvs", hgvs_bytes if hgvs_bytes is not None else fake_hgvs_bytes(version), "file"),
            ("LICENSE-MIT", LICENSE_MIT, "file"),
            ("LICENSE-APACHE", LICENSE_APACHE, "file"),
        ]
    digest = make_tarball(archive, entries)
    (release_dir / "LICENSE-MIT").write_bytes(LICENSE_MIT)
    (release_dir / "LICENSE-APACHE").write_bytes(LICENSE_APACHE)
    sums = release_dir / "SHA256SUMS"
    if write_checksums:
        sums.write_text(
            (checksums_text or "DIGEST  " + name + "\n").replace("DIGEST", digest),
            encoding="utf-8",
        )
    return archive, sums


def _test_path(root: Path, *prefix: Path | str, base: str | None = None) -> str:
    """Build a test PATH with the Python sha256sum stand-in first for consistent checksum verification."""
    base_path = os.environ.get("PATH", "/usr/bin:/bin") if base is None else base
    parts = [*(str(p) for p in prefix), base_path]
    return build.path_with_sha256sum(":".join(p for p in parts if p), root / "sha-bin")


def run_install(
    args: list[str],
    *,
    home: Path,
    tmp_dir: Path,
    env_extra: dict[str, str] | None = None,
    path_env: str | None = None,
    closed_path: bool = False,
) -> subprocess.CompletedProcess[str]:
    base_path = path_env if path_env is not None else os.environ.get("PATH", "/usr/bin:/bin")
    with TemporaryDirectory() as shim_s:
        effective_path = base_path if closed_path else build.path_with_sha256sum(base_path, Path(shim_s))
        env = {
            "HOME": str(home),
            "TMPDIR": str(tmp_dir),
            "PATH": effective_path,
            **(env_extra or {}),
        }
        return subprocess.run(
            ["sh", str(INSTALL_SH), *args],
            env=env,
            text=True,
            capture_output=True,
            timeout=30,
            check=False,
        )


def assert_clean(tmp_dir: Path, install_dir: Path, expected_files: set[str]) -> None:
    leftover = [p.name for p in tmp_dir.iterdir() if p.name.startswith("hgvs-install.")]
    assert not leftover, f"Leftover temp dirs in {tmp_dir}: {leftover}"
    if install_dir.exists() and not install_dir.is_symlink():
        actual = {p.name for p in install_dir.iterdir()}
        assert actual == expected_files, f"Unexpected files in {install_dir}: {actual} != {expected_files}"


def make_self_signed_cert(cert_dir: Path) -> tuple[Path, Path]:
    cnf = cert_dir / "openssl.cnf"
    cnf.write_text(
        "[req]\ndistinguished_name = dn\nx509_extensions = v3_req\nprompt = no\n"
        "[dn]\nCN = 127.0.0.1\n"
        "[v3_req]\nsubjectAltName = IP:127.0.0.1\nbasicConstraints = CA:TRUE\n",
        encoding="utf-8",
    )
    cert, key = cert_dir / "cert.pem", cert_dir / "key.pem"
    subprocess.run(
        ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
         "-keyout", str(key), "-out", str(cert), "-days", "1",
         "-config", str(cnf), "-extensions", "v3_req"],
        check=True,
        capture_output=True,
    )
    return cert, key


class _FixtureServer:
    def __init__(self, files: dict[str, bytes], *, tls: tuple[Path, Path] | None = None,
                 redirects: dict[str, str] | None = None) -> None:
        self.files = files
        self.redirects = redirects or {}
        self.requests: list[str] = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self) -> None:
                outer.requests.append(self.path)
                if self.path in outer.redirects:
                    self.send_response(302)
                    self.send_header("Location", outer.redirects[self.path])
                    self.end_headers()
                    return
                body = outer.files.get(self.path)
                if body is None:
                    self.send_response(404)
                    self.end_headers()
                    return
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, format: str, *args: object) -> None:
                pass

        self._server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        scheme = "http"
        if tls is not None:
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.minimum_version = ssl.TLSVersion.TLSv1_2
            ctx.load_cert_chain(certfile=str(tls[0]), keyfile=str(tls[1]))
            self._server.socket = ctx.wrap_socket(self._server.socket, server_side=True)
            scheme = "https"
        host, port = self._server.server_address[:2]
        self.url = f"{scheme}://{host}:{port}"
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)
        self._thread.start()

    def close(self) -> None:
        self._server.shutdown()
        self._server.server_close()
        self._thread.join(timeout=5)


def install_old_binary(dest: Path) -> tuple[Path, bytes]:
    dest.mkdir(exist_ok=True)
    old = dest / "hgvs"
    data = fake_hgvs_bytes("0.0.9")
    old.write_bytes(data)
    old.chmod(0o755)
    return old, data


def test_local_release_path_profiles_and_clean_removal() -> None:
    with sandbox() as (root, home, tmp_dir):
        release = root / "release"
        make_release(release)
        profiles = {home / n: f"# {n}\n" for n in (".profile", ".bashrc", ".zshrc")}
        for path, content in profiles.items():
            path.write_text(content, encoding="utf-8")

        res = run_install([], home=home, tmp_dir=tmp_dir, env_extra={"HGVS_INSTALL_URL": str(release)})
        assert res.returncode == 0, f"install failed: {res.stderr}"
        installed = home / ".local/bin/hgvs"
        assert installed.is_file() and not installed.is_symlink()
        assert subprocess.check_output([str(installed), "--version"], text=True).strip() == f"hgvs {VERSION}"
        assert "export PATH=" in res.stdout, f"expected PATH hint: {res.stdout!r}"
        for path, content in profiles.items():
            assert path.read_text(encoding="utf-8") == content, f"profile modified: {path}"
        assert_clean(tmp_dir, home / ".local/bin", {"hgvs"})

        installed.unlink()
        (home / ".local/bin").rmdir()
        (home / ".local").rmdir()
        assert {p.name for p in home.iterdir()} == {".profile", ".bashrc", ".zshrc"}


def test_https_happy_path_and_refusals() -> None:
    with sandbox() as (root, home, tmp_dir):
        archive, sums = make_release(root / "release")
        cert, key = make_self_signed_cert(root)
        name = asset_name()
        files = {f"/real/{name}": archive.read_bytes(), "/real/SHA256SUMS": sums.read_bytes()}

        http_srv = _FixtureServer(files)
        https_srv = _FixtureServer(
            files,
            tls=(cert, key),
            redirects={
                f"/redir-http/{name}": f"{http_srv.url}/real/{name}",
                "/redir-http/SHA256SUMS": f"{http_srv.url}/real/SHA256SUMS",
            },
        )
        https_srv.redirects[f"/redir-ok/{name}"] = f"{https_srv.url}/real/{name}"
        https_srv.redirects["/redir-ok/SHA256SUMS"] = f"{https_srv.url}/real/SHA256SUMS"
        try:
            dest = root / "bin"
            dest.mkdir()
            res = run_install(
                ["--dir", str(dest)],
                home=home,
                tmp_dir=tmp_dir,
                path_env=f"{dest}:{os.environ.get('PATH', '/usr/bin:/bin')}",
                env_extra={"HGVS_INSTALL_URL": f"{https_srv.url}/redir-ok", "CURL_CA_BUNDLE": str(cert)},
            )
            assert res.returncode == 0, f"HTTPS install failed: {res.stderr}"
            assert (dest / "hgvs").is_file()
            assert "export PATH=" not in res.stdout

            for label, url in [
                ("plain_http", f"{http_srv.url}/real"),
                ("https_to_http_redirect", f"{https_srv.url}/redir-http"),
            ]:
                bad_dest = root / f"bin-{label}"
                res = run_install(
                    ["--dir", str(bad_dest)],
                    home=home,
                    tmp_dir=tmp_dir,
                    env_extra={"HGVS_INSTALL_URL": url, "CURL_CA_BUNDLE": str(cert)},
                )
                assert res.returncode != 0, f"{label} should be refused"
                assert not bad_dest.exists()
                assert not http_srv.requests, f"HTTP server contacted in {label}: {http_srv.requests}"
                assert_clean(tmp_dir, bad_dest, set())

            # Plain http only for somebody who types the option, and the checksum counts there too.
            allow = root / "bin-allowed"
            args = ["--dir", str(allow), "--allow-insecure-http"]
            res = run_install(args, home=home, tmp_dir=tmp_dir, env_extra={"HGVS_INSTALL_URL": f"{http_srv.url}/real"})
            assert res.returncode == 0, f"allowed plain http failed: {res.stderr}"
            before = (allow / "hgvs").read_bytes()
            http_srv.files[f"/real/{name}"] = archive.read_bytes()[:-1] + b"x"
            res = run_install(args, home=home, tmp_dir=tmp_dir, env_extra={"HGVS_INSTALL_URL": f"{http_srv.url}/real"})
            assert res.returncode != 0 and "SHA-256 mismatch" in res.stderr, res
            assert (allow / "hgvs").read_bytes() == before
            # The option is about an address that says http. An https address still can't lead to one.
            http_srv.requests.clear()
            res = run_install(args, home=home, tmp_dir=tmp_dir,
                              env_extra={"HGVS_INSTALL_URL": f"{https_srv.url}/redir-http", "CURL_CA_BUNDLE": str(cert)})
            assert res.returncode != 0 and not http_srv.requests, res
        finally:
            https_srv.close()
            http_srv.close()


def test_checksum_refusals() -> None:
    with sandbox() as (root, home, tmp_dir):
        dest = root / "bin"
        old, old_bytes = install_old_binary(dest)
        cases = [
            ("missing_file", False, None),
            ("missing_entry", True, "0" * 64 + "  other-archive.tar.gz\n"),
            ("wrong_digest", True, "f" * 64 + f"  {asset_name()}\n"),
            ("duplicate_entry", True, f"{'a' * 64}  {asset_name()}\nDIGEST  {asset_name()}\n"),
        ]
        for label, write_sums, text in cases:
            rel = root / f"rel-{label}"
            make_release(rel, checksums_text=text, write_checksums=write_sums)
            res = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                              env_extra={"HGVS_INSTALL_URL": str(rel)})
            assert res.returncode != 0, f"checksum case {label} should fail"
            assert old.read_bytes() == old_bytes
            assert_clean(tmp_dir, dest, {"hgvs"})


def test_archive_allowlist_refusals() -> None:
    with sandbox() as (root, home, tmp_dir):
        dest = root / "bin"
        old, old_bytes = install_old_binary(dest)
        good_bin = fake_hgvs_bytes()
        base = [("hgvs", good_bin, "file"), ("LICENSE-MIT", LICENSE_MIT, "file"),
                ("LICENSE-APACHE", LICENSE_APACHE, "file")]
        bad_archives = {
            "extra_file": [*base, ("unexpected.txt", b"nope", "file")],
            "path_traversal": [("../escape", b"nope", "file"), *base],
            "symlink_member": [("hgvs", "/bin/sh", "symlink"), *base[1:]],
            "hardlink_member": [*base[1:], ("hgvs", "LICENSE-MIT", "hardlink")],
            "missing_license": base[:2],
        }
        for label, entries in bad_archives.items():
            rel = root / f"rel-{label}"
            make_release(rel, entries=entries)
            res = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                              env_extra={"HGVS_INSTALL_URL": str(rel)})
            assert res.returncode != 0, f"archive case {label} should fail"
            assert old.read_bytes() == old_bytes
            assert_clean(tmp_dir, dest, {"hgvs"})


def test_symlink_refusals() -> None:
    with sandbox() as (root, home, tmp_dir):
        rel = root / "release"
        make_release(rel)

        real_dir = root / "real-dir"
        real_dir.mkdir()
        link_dir = root / "link-dir"
        link_dir.symlink_to(real_dir)
        for arg in (str(link_dir), f"{link_dir}/"):
            res = run_install(["--dir", arg], home=home, tmp_dir=tmp_dir,
                              env_extra={"HGVS_INSTALL_URL": str(rel)})
            assert res.returncode != 0, f"symlink dir {arg} should be refused"
            assert_clean(tmp_dir, real_dir, set())

        target = root / "victim"
        target.write_text("untouched", encoding="utf-8")
        for label, link_target in [("live", target), ("dangling", root / "missing")]:
            dest = root / f"dest-{label}"
            dest.mkdir()
            (dest / "hgvs").symlink_to(link_target)
            res = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                              env_extra={"HGVS_INSTALL_URL": str(rel)})
            assert res.returncode != 0, f"{label} symlink binary should be refused"
            assert (dest / "hgvs").is_symlink()
            assert_clean(tmp_dir, dest, {"hgvs"})
        assert target.read_text(encoding="utf-8") == "untouched"
        assert not (root / "missing").exists()


def test_version_check_upgrade_and_interrupt_cleanup() -> None:
    with sandbox() as (root, home, tmp_dir):
        dest = root / "bin"
        old, old_bytes = install_old_binary(dest)

        for label, body in [
            ("wrong_version", "#!/bin/sh\necho 'hgvs 9.9.9'\n"),
            ("crash_version", "#!/bin/sh\nexit 42\n"),
        ]:
            rel = root / f"rel-{label}"
            make_release(rel, hgvs_bytes=fake_hgvs_bytes(body=body))
            res = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                              env_extra={"HGVS_INSTALL_URL": str(rel)})
            assert res.returncode != 0, f"{label} should fail"
            assert old.read_bytes() == old_bytes
            assert_clean(tmp_dir, dest, {"hgvs"})

        ready = root / "ready"
        rel_slow = root / "rel-slow"
        make_release(rel_slow, hgvs_bytes=fake_hgvs_bytes(body=f"#!/bin/sh\n: > '{ready}'\nexec sleep 30\n"))
        env = {"HOME": str(home), "TMPDIR": str(tmp_dir),
               "PATH": _test_path(root), "HGVS_INSTALL_URL": str(rel_slow)}
        proc = subprocess.Popen(
            ["sh", str(INSTALL_SH), "--dir", str(dest)],
            env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True,
        )
        deadline = time.monotonic() + 15.0
        while not ready.exists() and time.monotonic() < deadline:
            assert proc.poll() is None, f"install exited before ready: {proc.stderr.read()}"
            time.sleep(0.02)
        assert ready.exists(), "staged binary did not reach ready marker"
        os.killpg(proc.pid, signal.SIGTERM)
        proc.wait(timeout=15)
        assert proc.returncode != 0
        assert old.read_bytes() == old_bytes
        assert_clean(tmp_dir, dest, {"hgvs"})

        rel_good = root / "rel-good"
        make_release(rel_good)
        res = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                          env_extra={"HGVS_INSTALL_URL": str(rel_good)})
        assert res.returncode == 0, f"upgrade failed: {res.stderr}"
        assert subprocess.check_output([str(old), "--version"], text=True).strip() == f"hgvs {VERSION}"
        assert_clean(tmp_dir, dest, {"hgvs"})


def test_offline_archive_and_checksums_no_network() -> None:
    with sandbox() as (root, home, tmp_dir):
        archive, sums = make_release(root / "release")
        min_bin = root / "min-bin"
        _minimal_bin(min_bin)
        build.write_sha_tool(min_bin, "sha256sum")

        dest = root / "bin"
        res = run_install(
            ["--dir", str(dest), "--archive", str(archive), "--checksums", str(sums)],
            home=home, tmp_dir=tmp_dir, path_env=str(min_bin), closed_path=True,
        )
        assert res.returncode == 0, f"offline install failed: {res.stderr}"
        assert subprocess.check_output([str(dest / "hgvs"), "--version"], text=True).strip() == f"hgvs {VERSION}"
        assert_clean(tmp_dir, dest, {"hgvs"})

        res_bad = run_install(["--dir", str(dest), "--archive", str(archive)],
                              home=home, tmp_dir=tmp_dir, path_env=str(min_bin), closed_path=True)
        assert res_bad.returncode != 0


def _minimal_bin(path: Path) -> None:
    path.mkdir()
    for tool in ("sh", "uname", "tar", "gzip", "awk", "sed", "mktemp", "cp",
                 "chmod", "mv", "rm", "mkdir", "basename", "dirname"):
        found = shutil.which(tool)
        if found:
            (path / tool).symlink_to(found)


def _assert_installed_version(dest: Path, version: str = VERSION) -> None:
    exe = dest / "hgvs"
    assert exe.is_file() and not exe.is_symlink(), f"missing binary at {exe}"
    out = subprocess.check_output([str(exe), "--version"], text=True).strip()
    assert out == f"hgvs {version}", f"unexpected version {out!r} from {exe}"


def test_install_dir_env_and_precedence() -> None:
    with sandbox() as (root, home, tmp_dir):
        release = root / "release"
        make_release(release)
        env_dir = root / "from-env"
        res = run_install(
            [], home=home, tmp_dir=tmp_dir,
            env_extra={"HGVS_INSTALL_URL": str(release), "HGVS_INSTALL_DIR": str(env_dir)},
        )
        assert res.returncode == 0, f"HGVS_INSTALL_DIR install failed: {res.stderr}"
        _assert_installed_version(env_dir)
        real_env = env_dir.resolve()
        want_export = f"export PATH='{real_env}':\"$PATH\""
        assert res.stdout.splitlines() == [
            f"Installed hgvs {VERSION} to {real_env}/hgvs",
            f"Add {real_env} to your PATH:",
            f"  {want_export}",
        ], f"unexpected stdout: {res.stdout!r}"
        # Run the printed PATH line in a clean shell and verify `hgvs --version` resolves to env_dir.
        found_line = [line.strip() for line in res.stdout.splitlines() if "export PATH=" in line][0]
        shell_out = subprocess.check_output(
            ["sh", "-c", f"{found_line} && command -v hgvs && hgvs --version"],
            env={"HOME": str(home), "PATH": "/usr/bin:/bin"},
            text=True,
        ).splitlines()
        assert shell_out == [f"{real_env}/hgvs", f"hgvs {VERSION}"], f"PATH line failed: {shell_out!r}"
        assert not (home / ".local/bin/hgvs").exists()
        assert_clean(tmp_dir, env_dir, {"hgvs"})

        flag_dir = root / "from-flag"
        env_unused = root / "unused-env"
        res_flag = run_install(
            ["--dir", str(flag_dir)], home=home, tmp_dir=tmp_dir,
            path_env=f"{flag_dir}:{os.environ.get('PATH', '/usr/bin:/bin')}",
            env_extra={"HGVS_INSTALL_URL": str(release), "HGVS_INSTALL_DIR": str(env_unused)},
        )
        assert res_flag.returncode == 0, f"--dir override failed: {res_flag.stderr}"
        _assert_installed_version(flag_dir)
        assert "export PATH=" not in res_flag.stdout
        assert not env_unused.exists()
        assert_clean(tmp_dir, flag_dir, {"hgvs"})

        real_dir = root / "real-env-dir"
        real_dir.mkdir()
        link_dir = root / "link-env-dir"
        link_dir.symlink_to(real_dir)
        res_link = run_install(
            [], home=home, tmp_dir=tmp_dir,
            env_extra={"HGVS_INSTALL_URL": str(release), "HGVS_INSTALL_DIR": str(link_dir)},
        )
        assert res_link.returncode != 0, "symlink HGVS_INSTALL_DIR should be refused"
        assert_clean(tmp_dir, real_dir, set())


def test_version_flag_and_refusals() -> None:
    with sandbox() as (root, home, tmp_dir):
        other = "0.2.3"
        release = root / "release"
        make_release(release, version=other)
        for label, args in [("long", ["--version", other]), ("short_v", ["-V", f"v{other}"])]:
            dest = root / f"bin-{label}"
            res = run_install(
                [*args, "--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                env_extra={"HGVS_INSTALL_URL": str(release)},
            )
            assert res.returncode == 0, f"{label} install failed: {res.stderr}"
            _assert_installed_version(dest, other)
            assert_clean(tmp_dir, dest, {"hgvs"})

        for bad in ("1.2", "1.2.3.4", "v1.2", "1.2.a", ".1.2", "1..2", "0.2.3.", ""):
            dest = root / "bad-ver-dest"
            res = run_install(
                ["--version", bad, "--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                env_extra={"HGVS_INSTALL_URL": str(release)},
            )
            assert res.returncode != 0, f"invalid version {bad!r} should fail"
            assert "invalid version" in res.stderr, f"unexpected stderr for {bad!r}: {res.stderr!r}"
            assert not dest.exists()
            assert_clean(tmp_dir, dest, set())

        res_missing = run_install(["--version"], home=home, tmp_dir=tmp_dir)
        assert res_missing.returncode != 0
        assert "--version" in res_missing.stderr


def test_checksum_tool_selection() -> None:
    with sandbox() as (root, home, tmp_dir):
        rel = root / "release"
        make_release(rel)
        rel_bad = root / "release-bad"
        make_release(rel_bad, checksums_text="0" * 64 + f"  {asset_name()}\n")

        for tool in ("sha256sum", "shasum"):
            bin_dir = root / f"bin-{tool}"
            _minimal_bin(bin_dir)
            used = root / f"used-{tool}"
            build.write_sha_tool(bin_dir, tool, marker=used)
            dest = root / f"dest-{tool}"
            res = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                              path_env=str(bin_dir), closed_path=True, env_extra={"HGVS_INSTALL_URL": str(rel)})
            assert res.returncode == 0, f"{tool}-only failed: {res.stderr}"
            assert used.exists(), f"{tool} branch was not exercised"
            _assert_installed_version(dest)
            assert_clean(tmp_dir, dest, {"hgvs"})
            res_bad = run_install(["--dir", str(dest)], home=home, tmp_dir=tmp_dir,
                                  path_env=str(bin_dir), closed_path=True, env_extra={"HGVS_INSTALL_URL": str(rel_bad)})
            assert res_bad.returncode != 0, f"{tool}-only should reject bad checksum"
            _assert_installed_version(dest)

        bin_none = root / "bin-none"
        _minimal_bin(bin_none)
        dest_none = root / "dest-none"
        old, old_bytes = install_old_binary(dest_none)
        res_none = run_install(["--dir", str(dest_none)], home=home, tmp_dir=tmp_dir,
                               path_env=str(bin_none), closed_path=True, env_extra={"HGVS_INSTALL_URL": str(rel)})
        assert res_none.returncode != 0, "missing SHA-256 tool should fail"
        assert "no SHA-256 tool found" in res_none.stderr, f"unexpected stderr: {res_none.stderr!r}"
        assert old.read_bytes() == old_bytes
        assert_clean(tmp_dir, dest_none, {"hgvs"})


def test_unsupported_platform_refusal() -> None:
    with sandbox() as (root, home, tmp_dir):
        fake_bin = root / "fake-bin"
        fake_bin.mkdir()
        uname = fake_bin / "uname"
        uname.write_text('#!/bin/sh\nif [ "$1" = -s ]; then echo FreeBSD; else echo riscv64; fi\n',
                         encoding="utf-8")
        uname.chmod(0o755)
        res = run_install([], home=home, tmp_dir=tmp_dir,
                          path_env=f"{fake_bin}:{os.environ.get('PATH', '/usr/bin:/bin')}")
        assert res.returncode != 0
        lines = [line for line in res.stderr.strip().splitlines() if line.strip()]
        assert len(lines) == 1, f"expected one clear sentence, got: {res.stderr!r}"
        for expected in ("FreeBSD/riscv64", "linux-x86_64", "linux-aarch64", "darwin-arm64", "darwin-x86_64"):
            assert expected in lines[0], f"missing {expected!r} in {lines[0]!r}"


def test_release_check_installs_looks_up_and_removes() -> None:
    answer = (REPO_ROOT / "conformance/parse/protein.json").read_text(encoding="utf-8")
    stand_in = f"#!/bin/sh\n[ \"$1\" = --version ] && exec echo 'hgvs {VERSION}'\ncat <<'EOF'\n{answer}EOF\n"
    with sandbox() as (root, home, tmp_dir):
        release_dir = root / "release"
        make_release(release_dir, hgvs_bytes=stand_in.encode("utf-8"))
        # Both platforms run this script, Linux in a clean container and macOS in a clean home.
        env = {
            "HOME": str(home),
            "TMPDIR": str(tmp_dir),
            "PATH": _test_path(root),
            "HGVS_RELEASE_DIR": str(release_dir),
            "HGVS_SERVER_DIR": str(REPO_ROOT / "sdk/python/tests"),
            "HGVS_REPO_ROOT": str(REPO_ROOT),
            "HGVS_VERSION": VERSION,
            "HGVS_INSTALL_CMD": json.dumps(["sh", str(INSTALL_SH)]),
        }
        ran = subprocess.run(
            [sys.executable, "-c", build.CLEAN_VERIFY_SCRIPT], env=env, text=True, capture_output=True, check=False
        )
        assert ran.returncode == 0, ran.stdout + ran.stderr
        found = json.loads(ran.stdout.splitlines()[-1])
        assert found["hgvs"] == "NP_004324.2:p.(Val600Glu)", found


def main() -> None:
    for fn in (
        test_local_release_path_profiles_and_clean_removal,
        test_https_happy_path_and_refusals,
        test_checksum_refusals,
        test_archive_allowlist_refusals,
        test_symlink_refusals,
        test_version_check_upgrade_and_interrupt_cleanup,
        test_offline_archive_and_checksums_no_network,
        test_install_dir_env_and_precedence,
        test_version_flag_and_refusals,
        test_checksum_tool_selection,
        test_unsupported_platform_refusal,
        test_release_check_installs_looks_up_and_removes,
    ):
        fn()
        print(f"ok {fn.__name__}")


if __name__ == "__main__":
    main()
