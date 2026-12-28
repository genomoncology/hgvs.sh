#!/usr/bin/env python3
"""Make a folder from made-up pieces, hand it out, and follow its own page: install, update and remove each part."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from contextlib import contextmanager
from functools import partial
import html
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import io
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import threading
import zipfile

import build
from build_packages import SYSTEMS, WHEEL_TAGS
from test_install import HOST_PLATFORMS, asset_name, make_release

VERSION = build.workspace_version()
HERE = HOST_PLATFORMS[os.uname().sysname, os.uname().machine]
OTHER = "linux-aarch64" if HERE != "linux-aarch64" else "linux-x86_64"
ONE, TWO = "1" * 40, "2" * 40


def pack(path: Path, files: dict[str, str]) -> None:
    with tarfile.open(path, "w:gz") as archive:
        for name, text in files.items():
            info = tarfile.TarInfo(name)
            # Cargo writes this day in 1973 into every package.
            info.size, info.mtime = len(text.encode()), 123456789
            archive.addfile(info, io.BytesIO(text.encode()))


def make_pieces(folder: Path, commit: str, word: str) -> None:
    """What the two build scripts leave behind for two platforms, but each part only says this word."""
    make_release(folder, hgvs_bytes=f"#!/bin/sh\n[ \"$1\" = --version ] && echo 'hgvs {VERSION}' || echo {word}\n".encode())
    (folder / "SHA256SUMS").unlink()
    shutil.copyfile(folder / asset_name(), folder / asset_name().replace(HERE, OTHER))
    about = f"hgvs_sh-{VERSION}.dist-info"
    for tag in ("py3-none-any", *(f"cp310-abi3-{WHEEL_TAGS[name]}" for name in (HERE, OTHER))):
        with zipfile.ZipFile(folder / f"hgvs_sh-{VERSION}-{tag}.whl", "w") as wheel:
            wheel.writestr("hgvs_sh/__init__.py", f"print({word if tag.endswith(WHEEL_TAGS[HERE]) else 'wrong wheel'!r})\n")
            wheel.writestr(f"{about}/METADATA", f"Metadata-Version: 2.1\nName: hgvs-sh\nVersion: {VERSION}\n")
            wheel.writestr(f"{about}/WHEEL", f"Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: true\nTag: {tag}\n")
            wheel.writestr(f"{about}/RECORD", "")
    pack(folder / f"hgvs-sh-{VERSION}.tgz", {
        "package/package.json": f'{{"name": "hgvs-sh", "version": "{VERSION}", "main": "index.js"}}',
        "package/index.js": f"console.log('{word}');\n",
        **{f"package/native/{SYSTEMS[name]}.node": "" for name in (HERE, OTHER)}})
    pack(folder / f"hgvs-sh-{VERSION}.crate", {
        f"hgvs-sh-{VERSION}/Cargo.toml": f'[package]\nname = "hgvs-sh"\nversion = "{VERSION}"\nedition = "2021"\n',
        f"hgvs-sh-{VERSION}/src/lib.rs": f'pub const WORD: &str = "{word}";\n'})
    pack(folder / f"hgvssh_{VERSION}.tar.gz", {
        "hgvssh/DESCRIPTION": f"Package: hgvssh\nVersion: {VERSION}\nTitle: T\nDescription: D.\nLicense: MIT\nAuthor: A\nMaintainer: A <a@example.org>\n",
        "hgvssh/NAMESPACE": "export(word)\n", "hgvssh/R/word.R": f"word <- function() cat('{word}\\n')\n"})
    shutil.copyfile(build.REPO_ROOT / "install.sh", folder / "install.sh")
    for name in (HERE, OTHER):
        build.record(folder, f"command-{name}", [folder / asset_name().replace(HERE, name)], commit)
        build.record(folder, f"packages-{name}", [folder / f"hgvs_sh-{VERSION}-cp310-abi3-{WHEEL_TAGS[name]}.whl"], commit)
    build.record(folder, "join", [folder / name for name in (
        "install.sh", f"hgvs-sh-{VERSION}.tgz", f"hgvs-sh-{VERSION}.crate", f"hgvssh_{VERSION}.tar.gz", f"hgvs_sh-{VERSION}-py3-none-any.whl")], commit)


def make_copy(pieces: Path, out: Path, *more: str, address: str = "https://example.org/hgvs/") -> subprocess.CompletedProcess[str]:
    return subprocess.run([sys.executable, str(build.REPO_ROOT / "release/own_copy.py"), str(pieces), "--out", str(out), "--address", address,
                           "--platform", HERE, "--platform", OTHER, *more], text=True, capture_output=True, check=False)


@contextmanager
def handed_out(folder: Path) -> Iterator[str]:
    class Quiet(SimpleHTTPRequestHandler):
        def log_message(self, format: str, *args: object) -> None:
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=str(folder)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        yield f"http://127.0.0.1:{server.server_port}"
    finally:
        server.shutdown()
        server.server_close()


def page_lines(folder: Path) -> dict[str, str]:
    page = (folder / "index.html").read_text(encoding="utf-8")
    return {name: html.unescape(line) for name, line in re.findall(r'<pre id="([\w-]+)">(.*?)</pre>', page, re.S)}


def test_each_line_of_the_page_installs_updates_and_removes() -> None:
    with TemporaryDirectory() as raw:
        root = Path(raw).resolve()
        home, tools, served, project = (root / name for name in ("home", "tools", "served", "rust"))
        for folder in (home, tools, home / "r"):
            folder.mkdir()
        (tools / "python3").write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} "$@"\n')
        (tools / "python3").chmod(0o755)
        cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
        env = {"HOME": str(home), "PATH": build.path_with_sha256sum(f"{tools}:{os.environ['PATH']}:{cargo / 'bin'}", root / "sha-bin"),
               "CARGO_HOME": str(cargo), "RUSTUP_HOME": os.environ.get("RUSTUP_HOME", str(Path.home() / ".rustup")),
               "CARGO_TARGET_DIR": str(root / "target"), "RUSTC_WRAPPER": "", "R_LIBS_USER": str(home / "r")}

        def run(line: str, folder: Path = home) -> subprocess.CompletedProcess[str]:
            return subprocess.run(["sh", "-c", line], cwd=folder, env=env, text=True, capture_output=True, check=False, timeout=120)

        assert run("cargo new --quiet --vcs none ../rust").returncode == 0
        (project / "src/main.rs").write_text('fn main() { println!("{}", hgvs_sh::WORD); }\n')

        # For each part: the folder to work in, and a line that says the word of the installed build.
        parts: dict[str, tuple[Path, str]] = {
            "command": (home, "~/.local/bin/hgvs say"),
            "python": (home, "hgvs-env/bin/python -c 'import hgvs_sh'"),
            "node": (home, "node -e 'require(\"hgvs-sh\")'"),
            "rust": (project, "cargo run --quiet"),
        }
        if shutil.which("R"):
            parts["r"] = (home, "Rscript -e 'hgvssh::word()'")
        else:
            print("Without R here, nobody follows the line for R")

        def in_shell(part: str, line: str) -> str:
            return f"Rscript -e {shlex.quote(line)}" if part == "r" else line

        with handed_out(served) as address:
            for word, commit in (("one", ONE), ("two", TWO)):
                pieces = root / word
                make_pieces(pieces, commit, word)
                made = make_copy(pieces, root / f"made-{word}", address=f"{address}/", *("--service", "http://192.0.2.7:8080"))
                assert made.returncode == 0, made.stderr
                if served.exists():
                    served.rename(root / "before")
                (root / f"made-{word}").rename(served)
                # Nothing may keep an older build because the new file has the same day.
                for path in served.iterdir():
                    os.utime(path, (1_700_000_000, 1_700_000_000))
                lines = page_lines(served)
                assert VERSION in (page := (served / "index.html").read_text()) and commit in page
                assert lines["service"] == "export HGVS_URL=http://192.0.2.7:8080 HGVS_ALLOW_INSECURE_HTTP=true", lines["service"]
                for part, (folder, say) in parts.items():
                    did = run(in_shell(part, lines[f"{part}-install"]), folder)
                    assert did.returncode == 0, f"{part}: {did.stdout}{did.stderr}"
                    said = run(say, folder)
                    assert said.stdout.strip() == word, f"{part} says {said.stdout}{said.stderr}, not {word}\n{did.stdout}{did.stderr}"
                    print(f"ok {part} {word}")
            for part, (folder, say) in parts.items():
                did = run(in_shell(part, lines[f"{part}-remove"].replace("pip ", "hgvs-env/bin/pip ")), folder)
                assert did.returncode == 0, f"{part}: {did.stdout}{did.stderr}"
                assert run(say, folder).returncode != 0, f"{part} is still there"
                print(f"ok {part} removed")
            left = [*project.glob("hgvs-sh*"), *home.glob("hgvs-sh*")]
            assert not left, f"still there: {left}"


def test_refuses_pieces_that_are_not_whole_or_not_alike() -> None:
    def changed_byte(name: str) -> Callable[[Path], None]:
        def change(folder: Path) -> None:
            body = bytearray((folder / name).read_bytes())
            body[len(body) // 2] ^= 1
            (folder / name).write_bytes(body)
        return change

    def missing(name: str) -> Callable[[Path], None]:
        return lambda folder: (folder / name).unlink()

    def built_from(commit: str, *records: str) -> Callable[[Path], None]:
        def change(folder: Path) -> None:
            for path in [folder / name for name in records] or list(folder.glob("built-*.txt")):
                path.write_text(path.read_text().replace(ONE, commit))
        return change

    def without_a_system(folder: Path) -> None:
        name = folder / f"hgvs-sh-{VERSION}.tgz"
        pack(name, {"package/package.json": "{}", f"package/native/{SYSTEMS[HERE]}.node": ""})
        rest = [folder / line.split("  ")[1] for line in (folder / "built-join.txt").read_text().splitlines()[1:]]
        build.record(folder, "join", rest, ONE)

    names = [asset_name(), asset_name().replace(HERE, OTHER), "install.sh", f"hgvs-sh-{VERSION}.tgz", f"hgvs-sh-{VERSION}.crate",
             f"hgvssh_{VERSION}.tar.gz", f"hgvs_sh-{VERSION}-cp310-abi3-{WHEEL_TAGS[OTHER]}.whl"]
    cases: list[tuple[str, Callable[[Path], None], str]] = [
        *((f"a changed byte in {name}", changed_byte(name), name) for name in names),
        *((f"no {name}", missing(name), name) for name in names),
        ("no record of the command for one platform", missing(f"built-command-{OTHER}.txt"), asset_name().replace(HERE, OTHER)),
        ("no record at all", lambda folder: [path.unlink() for path in folder.glob("built-*.txt")] and None, "built-"),
        ("one piece of another commit", built_from(TWO, f"built-packages-{OTHER}.txt"), TWO),
        ("files that nobody committed", built_from(ONE + " with changes"), "with changes"),
        ("no compiled file for one platform in the Node package", without_a_system, SYSTEMS[OTHER]),
    ]
    with TemporaryDirectory() as raw:
        root = Path(raw)
        make_pieces(root / "good", ONE, "one")
        for number, (what, change, told) in enumerate(cases):
            pieces, out = root / f"pieces-{number}", root / f"out-{number}"
            shutil.copytree(root / "good", pieces)
            change(pieces)
            made = make_copy(pieces, out)
            assert made.returncode == 1 and told in made.stderr, f"{what}: {made}"
            assert "Traceback" not in made.stderr and not out.exists(), f"{what}: {made}"
        made = make_copy(root / "good", root / "out")
        assert made.returncode == 0, made
        # Over https nothing on the page asks to trust an unprotected address.
        assert not re.search("insecure|trusted-host|http://", "\n".join(page_lines(root / "out").values()))
        assert make_copy(root / "good", root / "out").returncode == 1, "a folder that exists must stay as it is"
        for address in ("ftp://example.org", "https://example.org/a b", "https://example.org/$(id)", "example.org", "https://example.org/'"):
            made = make_copy(root / "good", root / "new", address=address)
            assert made.returncode == 2 and not (root / "new").exists(), f"{address}: {made}"


def main() -> None:
    for fn in (test_refuses_pieces_that_are_not_whole_or_not_alike, test_each_line_of_the_page_installs_updates_and_removes):
        fn()
        print(f"ok {fn.__name__}")


if __name__ == "__main__":
    main()
