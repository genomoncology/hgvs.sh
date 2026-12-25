"""Build a package for web pages, and print the hash of each file.

    python3 release/build_web.py OUT_DIR [vcf|table]

`vcf` reads and filters a VCF, and `table` checks a table. Without a word it is `vcf`.

The same commit gives the same bytes in any folder of one kind of machine, but not on macOS and
Linux. The toolchain and every dependency are pinned, and no path of this machine ends up in the
module. Run with Python 3.11+.
"""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
PACKAGES = ("vcf", "table")
TARGET = "wasm32-unknown-unknown"


def sections(module):
    """The number and the content of each section of a WebAssembly module."""
    at = 8
    while at < len(module):
        kind, at = module[at], at + 1
        size = shift = 0
        while True:
            byte, at = module[at], at + 1
            size |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                break
        yield kind, module[at:at + size]
        at += size


def files(name):
    """The module and the scripts of a package."""
    return f"hgvs-{name}.wasm", (f"hgvs-{name}.js", f"hgvs-{name}-worker.js", f"hgvs-{name}.d.ts")


def check(module, called):
    """The module can reach nothing outside itself, and names no path of this machine."""
    if module[:8] != b"\0asm\1\0\0\0":
        sys.exit(f"{called} isn't WebAssembly")
    if any(kind == 2 and content != b"\0" for kind, content in sections(module)):
        sys.exit(f"{called} imports something, so it could reach outside itself")
    for place in (str(ROOT), str(Path.home())):
        if place.encode() in module:
            sys.exit(f"{called} holds the path {place}")


def build(out, name):
    crate = f"hgvs-{name}-web"
    called, scripts = files(name)
    env = dict(os.environ)
    env["PATH"] = str(Path.home() / ".cargo/bin") + os.pathsep + env.get("PATH", "")
    target = Path(env.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "web-package"
    homes = [(env.get("CARGO_HOME", Path.home() / ".cargo"), "/cargo"),
             (env.get("RUSTUP_HOME", Path.home() / ".rustup"), "/rustup")]
    # The last one that fits a path counts, so the longest ones come last.
    names = {str(Path.home()): "/home", str(ROOT): "/hgvs", str(target): "/target"}
    names |= {str(Path(home).resolve()): name for home, name in homes}
    env["CARGO_TARGET_DIR"] = str(target)
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(
        f"--remap-path-prefix={path}={name}" for path, name in sorted(names.items(), key=lambda pair: len(pair[0])))
    subprocess.run(["cargo", "build", "--locked", "--profile", "web", "--target", TARGET, "-p", crate],
                   cwd=ROOT, env=env, check=True)
    module = (target / TARGET / f"web/{crate.replace('-', '_')}.wasm").read_bytes()
    check(module, called)
    out.mkdir(parents=True, exist_ok=True)
    (out / called).write_bytes(module)
    for script in (*scripts, "LICENSE-MIT", "LICENSE-APACHE"):
        shutil.copyfile(ROOT / "crates" / crate / script, out / script)


def main():
    out, name = [*sys.argv[1:], "vcf"][:2] if len(sys.argv) in (2, 3) else (None, None)
    if name not in PACKAGES:
        sys.exit(__doc__)
    out = Path(out)
    build(out, name)
    called, scripts = files(name)
    for file in (called, *scripts):
        data = (out / file).read_bytes()
        print(f"{hashlib.sha256(data).hexdigest()}  {file}  {len(data)} bytes")


if __name__ == "__main__":
    main()
