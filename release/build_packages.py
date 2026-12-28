#!/usr/bin/env python3
"""Build the packages for the command's platforms.

    python3 release/build_packages.py build --platform PLATFORM --out FOLDER
    python3 release/build_packages.py join [--platform PLATFORM]... FOLDER
    python3 release/build_packages.py verify --platform PLATFORM FOLDER

Run `build` once for each platform, as release/build.py says where, and copy all of it into one folder. `join`
then makes the npm package, with the compiled file of each platform in it, and a wheel for every other system,
whose import says in a sentence what to use instead. It also makes the packages of R and Rust, which are the same
for every system, and puts install.sh beside them. It needs Node, R and Rust, and takes all platforms unless you name some. `verify` installs both in a clean environment without a
network, and looks up a variant. Nothing here uploads anything. Run with Python 3.11+.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import urllib.request
import zipfile

if sys.version_info < (3, 11):
    os.execvp("python3.13", ["python3.13", *sys.argv])

from build import (
    DOCKER_SETUP_SCRIPT, PLATFORMS, REPO_ROOT, check_glibc_versions, check_macos_binary, check_no_build_paths,
    docker_base_cmd, native_build_env, read_records, record, run_in_build_container, source_commit, workspace_version,
)

MATURIN = "maturin==1.17.0"
# What Node calls each platform.
SYSTEMS = {"windows-x86_64": "win32-x64", "linux-x86_64": "linux-x64", "linux-aarch64": "linux-arm64", "darwin-arm64": "darwin-arm64", "darwin-x86_64": "darwin-x64"}
WHEEL_TAGS = {"windows-x86_64": "win_amd64", "linux-x86_64": "manylinux_2_28_x86_64", "linux-aarch64": "manylinux_2_28_aarch64",
              "darwin-arm64": "macosx_11_0_arm64", "darwin-x86_64": "macosx_11_0_x86_64"}
REFUSED = "hgvs-sh doesn't support this system"

LINUX_SCRIPT = DOCKER_SETUP_SCRIPT + f"""
/opt/python/cp313-cp313/bin/python -m pip install --quiet --root-user-action ignore --target /tmp/maturin {MATURIN}
export PATH="/tmp/maturin/bin:/opt/python/cp310-cp310/bin:$PATH"
maturin build --release --locked --target "$RUST_TARGET" --compatibility manylinux_2_28 --interpreter python3.10 \
  --manifest-path /src/sdk/python/Cargo.toml --out /out
""" + r"""
cargo build --locked --manifest-path /src/Cargo.toml --release --target "$RUST_TARGET" -p hgvs-sh-node
cp "/tmp/target/$RUST_TARGET/release/libhgvs_sh_node.so" /out/hgvs_sh.node
readelf -V /out/hgvs_sh.node > /out/readelf.txt
if [ -n "${HOST_UID:-}" ]; then chown "$HOST_UID:$HOST_GID" /out/*; fi
"""

PYTHON_CHECK = r"""
import os, shutil, sys
sys.path.insert(0, os.environ["HGVS_SERVER_DIR"])
from server import LoopbackServer
assert not [tool for tool in os.environ["HGVS_ABSENT"].split() if shutil.which(tool)], "not a clean environment"
import hgvs_sh
with LoopbackServer() as server, hgvs_sh.Client(url=server.url) as client:
    found = client.annotate("NM_004333.6:c.1799T>A")
print("Python", sys.version.split()[0], found.names[0].gene, found.names[0].protein.hgvs_p)
assert found.names[0].protein.hgvs_p == "NP_004324.2:p.(Val600Glu)"
"""

NODE_CHECK = r"""
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
const { withServer } = await import(pathToFileURL(process.env.HGVS_NODE_SERVER).href);
const hgvs = await import("hgvs-sh");
await withServer({}, async (server) => {
  const client = hgvs.createClient({ url: server.url });
  const found = await client.annotate("NM_004333.6:c.1799T>A");
  console.log("Node", process.version, process.arch, found.names[0].gene, found.names[0].protein.hgvsP);
  assert.equal(found.names[0].protein.hgvsP, "NP_004324.2:p.(Val600Glu)");
  await client.close();
});
"""


def only(folder: Path, pattern: str) -> Path:
    found = sorted(folder.glob(pattern))
    if len(found) != 1:
        sys.exit(f"Expected one {pattern} in {folder}, found {[path.name for path in found]}")
    return found[0]


def check_wheel(wheel: Path, platform_name: str, staging: Path, folders: list[str]) -> None:
    if not wheel.name.endswith(f"-cp310-abi3-{WHEEL_TAGS[platform_name]}.whl"):
        sys.exit(f"The wheel is for another system than {platform_name}: {wheel.name}")
    unpacked = staging / "wheel"
    with zipfile.ZipFile(wheel) as archive:
        archive.extractall(unpacked)
    for path in unpacked.rglob("*"):
        if path.is_file():
            check_no_build_paths(path, folders)
    if spec_arch := PLATFORMS[platform_name].get("macho_arch"):
        check_macos_binary(only(unpacked / "hgvs_sh", "_native*.so"), spec_arch, PLATFORMS[platform_name]["deployment_target"])


def build(platform_name: str, out: Path) -> None:
    spec = PLATFORMS[platform_name]
    commit = source_commit()
    with TemporaryDirectory() as raw:
        staging = Path(raw).resolve()
        if spec["os"] == "linux":
            run_in_build_container(spec, staging, LINUX_SCRIPT)
            folders = ["/tmp/cargo", "/tmp/rustup", "/tmp/target", "/root"]
            check_glibc_versions((staging / "readelf.txt").read_text(encoding="utf-8"))
        else:
            env, folders = native_build_env(platform_name, spec)
            target = spec["rust_target"]
            maturin = ["uv", "tool", "run", MATURIN, "build", "--release", "--locked", "--target", target,
                       "--manifest-path", str(REPO_ROOT / "sdk/python/Cargo.toml"), "--out", str(staging)]
            subprocess.run(maturin, cwd=REPO_ROOT, env=env, check=True)
            subprocess.run(["cargo", "build", "--locked", "--release", "--target", target, "-p", "hgvs-sh-node"],
                           cwd=REPO_ROOT, env=env, check=True)
            library = "hgvs_sh_node.dll" if spec["os"] == "win32" else "libhgvs_sh_node.dylib"
            shutil.copy2(Path(env["CARGO_TARGET_DIR"]) / target / "release" / library, staging / "hgvs_sh.node")
            if spec["os"] == "darwin":
                check_macos_binary(staging / "hgvs_sh.node", spec["macho_arch"], spec["deployment_target"])
        check_no_build_paths(staging / "hgvs_sh.node", folders)
        wheel = only(staging, "*.whl")
        check_wheel(wheel, platform_name, staging, folders)
        (out / "native").mkdir(parents=True, exist_ok=True)
        shutil.copy2(wheel, out / wheel.name)
        native = out / f"native/{SYSTEMS[platform_name]}.node"
        shutil.copyfile(staging / "hgvs_sh.node", native)
        record(out, f"packages-{platform_name}", [out / wheel.name, native], commit)
    print(f"Built {wheel.name} and native/{SYSTEMS[platform_name]}.node in {out}")
    if spec["os"] == "win32":
        subprocess.run([sys.executable, str(REPO_ROOT / "sdk/r/scripts/build_tarball.py"), "--out", str(out)], check=True)
        with TemporaryDirectory() as raw:
            source = only(out, "hgvssh_*.tar.gz").resolve()
            subprocess.run(["R.exe", "CMD", "INSTALL", "--build", "--no-multiarch", "-l", raw, str(source)],
                           cwd=out, check=True, env=dict(os.environ, CARGO_NET_OFFLINE="true"))
            only(out, f"hgvssh_{workspace_version()}.zip")


def wheel_for_the_rest(wheel: Path, out: Path) -> Path:
    """The same wheel without its compiled file. pip takes it only where no other one fits."""
    version = workspace_version()
    about = f"hgvs_sh-{version}.dist-info"
    made = out / f"hgvs_sh-{version}-py3-none-any.whl"
    record = []
    with zipfile.ZipFile(wheel) as source, zipfile.ZipFile(made, "w", zipfile.ZIP_DEFLATED) as target:
        for name in source.namelist():
            if name == f"{about}/RECORD" or name.startswith("hgvs_sh/_native.") and not name.endswith(".pyi"):
                continue
            body = source.read(name)
            if name == f"{about}/WHEEL":
                body = re.sub(rb"(?m)^Tag: .*$", b"Tag: py3-none-any", body).replace(b"Purelib: false", b"Purelib: true")
            target.writestr(name, body)
            digest = base64.urlsafe_b64encode(hashlib.sha256(body).digest()).rstrip(b"=").decode()
            record.append(f"{name},sha256={digest},{len(body)}\n")
        target.writestr(f"{about}/RECORD", "".join(record) + f"{about}/RECORD,,\n")
    return made


def pack_node(natives: list[Path], destination: Path) -> None:
    with TemporaryDirectory() as raw:
        package = Path(raw) / "package"
        shutil.copytree(REPO_ROOT / "sdk/typescript", package, ignore=shutil.ignore_patterns("node_modules", "dist", "native", "*.tgz"))
        (package / "native").mkdir()
        for path in natives:
            shutil.copyfile(path, package / "native" / path.name)
        for command in (["npm", "ci"], ["npm", "run", "build"], ["npm", "pack", "--pack-destination", str(destination.resolve())]):
            subprocess.run([shutil.which("npm") or "npm", *command[1:]], cwd=package, check=True)


def pack_rust(out: Path) -> Path:
    with TemporaryDirectory() as raw:
        subprocess.run(["cargo", "package", "--locked", "--no-verify", "--allow-dirty", "-p", "hgvs-sh", "--target-dir", raw],
                       cwd=REPO_ROOT, check=True)
        return Path(shutil.copy2(only(Path(raw) / "package", "hgvs-sh-*.crate"), out))


def join(out: Path, platforms: list[str]) -> None:
    version = workspace_version()
    # What an earlier join made is made again.
    (out / "built-join.txt").unlink(missing_ok=True)
    commit, there = read_records(out)
    if commit != source_commit():
        sys.exit(f"The pieces come from {commit}, and this checkout is {source_commit()}")
    wheels = [out / f"hgvs_sh-{version}-cp310-abi3-{WHEEL_TAGS[name]}.whl" for name in platforms]
    natives = [out / f"native/{SYSTEMS[name]}.node" for name in platforms]
    if missing := [path.name for path in wheels + natives if path.relative_to(out).as_posix() not in there]:
        sys.exit(f"Missing in {out}: {', '.join(missing)}")
    pack_node(natives, out)
    subprocess.run([sys.executable, str(REPO_ROOT / "sdk/r/scripts/build_tarball.py"), "--out", str(out)], check=True)
    made = [only(out, f"hgvs-sh-{version}.tgz"), wheel_for_the_rest(wheels[0], out), only(out, f"hgvssh_{version}.tar.gz"),
            pack_rust(out), Path(shutil.copy2(REPO_ROOT / "install.sh", out))]
    record(out, "join", made, commit)
    for path in [*made, *wheels]:
        print(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}  {path.stat().st_size} bytes")


def verify_windows(out: Path) -> None:
    """Install the release wheel and Node file away from the checkout, before or after join."""
    with TemporaryDirectory() as raw:
        app = Path(raw)
        env = dict(os.environ, HGVS_REPO_ROOT=str(REPO_ROOT), HGVS_SERVER_DIR=str(REPO_ROOT / "sdk/python/tests"),
                   HGVS_NODE_SERVER=str(REPO_ROOT / "sdk/typescript/tests/server.mjs"))
        subprocess.run([sys.executable, "-m", "venv", str(app / "venv")], check=True)
        python = app / "venv/Scripts/python.exe"
        wheel = only(out, "*-cp310-abi3-win_amd64.whl")
        subprocess.run([python, "-m", "pip", "install", "--no-index", str(wheel.resolve())], check=True)
        npm = shutil.which("npm") or "npm.cmd"
        r_lib = app / "library"
        r_lib.mkdir()
        subprocess.run(["R.exe", "CMD", "INSTALL", "-l", str(r_lib), str(only(out, "hgvssh_*.zip").resolve())],
                       cwd=app, check=True)
        subprocess.run(["Rscript", "--vanilla", "-e", f"library(hgvssh, lib.loc={r_lib.as_posix()!r})"], cwd=app, check=True)
        if not list(out.glob("hgvs-sh-*.tgz")):
            pack_node([out / "native/win32-x64.node"], app)
            out = app
        subprocess.run([npm, "install", "--offline", "--no-audit", "--no-fund", str(only(out, "hgvs-sh-*.tgz").resolve())],
                       cwd=app, check=True)
        node = Path(shutil.which("node")).resolve()
        env.update(PATH=os.environ["SystemRoot"] + r"\System32", HGVS_ABSENT="cargo rustc")
        subprocess.run([python, "-c", PYTHON_CHECK], cwd=app, env=env, check=True)
        subprocess.run([node, "--input-type=module", "-e", NODE_CHECK], cwd=app, env=env, check=True)


def verify_linux(spec: dict[str, str], out: Path) -> None:
    def clean(image: str, script: str, *arguments: str) -> str:
        """Run a script in this image, without a network. It sees only the packages and the recorded replies."""
        done = subprocess.run([
            *docker_base_cmd(spec["docker_platform"]), "--network", "none",
            "-v", f"{out.resolve()}:/packages:ro",
            "-v", f"{(REPO_ROOT / 'conformance').resolve()}:/verify/conformance:ro",
            "-v", f"{(REPO_ROOT / 'sdk/python/tests/server.py').resolve()}:/verify/server.py:ro",
            "-v", f"{(REPO_ROOT / 'sdk/typescript/tests/server.mjs').resolve()}:/verify/server.mjs:ro",
            "-e", "HGVS_REPO_ROOT=/verify", "-e", "HGVS_SERVER_DIR=/verify", "-e", "HGVS_NODE_SERVER=/verify/server.mjs",
            "-e", "HGVS_ABSENT=cargo rustc cc gcc", image, "sh", "-eu", "-c", script, "verify", *arguments,
        ], text=True, capture_output=True, check=False)
        if done.returncode:
            sys.exit(f"{image} ended with {done.returncode}:\n{done.stdout}{done.stderr}")
        return done.stdout

    pip = "pip install --quiet --root-user-action ignore --no-index --find-links /packages hgvs-sh; "
    npm = "mkdir /app; cd /app; echo '{\"type\": \"module\"}' > package.json; npm install --offline --silent /packages/hgvs-sh-*.tgz; "
    absent = "! command -v cargo && ! command -v cc && ! command -v gcc; "
    print(clean("python:3.13-slim", pip + 'python -c "$1"', PYTHON_CHECK), end="")
    print(clean("node:22-slim", absent + npm + 'printf %s "$1" > check.mjs; node check.mjs', NODE_CHECK), end="")
    # Alpine has musl in place of glibc.
    for image, script in (("python:3.13-alpine", pip + "! python -c 'import hgvs_sh' 2>&1"),
                          ("node:22-alpine", npm + "! node -e 'import(\"hgvs-sh\")' 2>&1")):
        said = clean(image, script)
        told = [line.strip() for line in said.splitlines() if f"Error: {REFUSED}" in line]
        if not told:
            sys.exit(f"{image} must say that it isn't supported:\n{said}")
        print(f"{image}: {told[0]}")


def verify_macos(platform_name: str, out: Path) -> None:
    """Python and Node come fresh into a temporary folder, also for the other kind of processor."""
    arch = {"darwin-arm64": "aarch64", "darwin-x86_64": "x86_64"}[platform_name]
    with TemporaryDirectory() as raw:
        tmp = Path(raw).resolve()
        subprocess.run(["uv", "python", "install", "--no-bin", "--install-dir", str(tmp / "python"), f"cpython-3.13-macos-{arch}-none"], check=True)
        listing = "https://nodejs.org/dist/latest-v22.x/"
        with urllib.request.urlopen(listing + "SHASUMS256.txt", timeout=60) as reply:
            [(digest, name)] = re.findall(rf"^(\w+)  (node-v[\d.]+-{SYSTEMS[platform_name]}\.tar\.gz)$", reply.read().decode(), re.M)
        with urllib.request.urlopen(listing + name, timeout=300) as reply:
            packed = reply.read()
        if hashlib.sha256(packed).hexdigest() != digest:
            sys.exit(f"{name} isn't what its checksum says")
        (tmp / name).write_bytes(packed)
        with tarfile.open(tmp / name) as archive:
            archive.extractall(tmp / "node", filter="tar")
        node = tmp / "node" / name.removesuffix(".tar.gz") / "bin"
        app = tmp / "app"
        app.mkdir()
        (app / "package.json").write_text('{"type": "module"}\n', encoding="utf-8")
        (app / "check.mjs").write_text(NODE_CHECK, encoding="utf-8")
        env = {"HOME": str(tmp / "home"), "TMPDIR": raw, "PATH": f"{node}:/usr/bin:/bin", "HGVS_REPO_ROOT": str(REPO_ROOT),
               "HGVS_SERVER_DIR": str(REPO_ROOT / "sdk/python/tests"), "HGVS_ABSENT": "cargo rustc",
               "HGVS_NODE_SERVER": str(REPO_ROOT / "sdk/typescript/tests/server.mjs"), "PIP_NO_INDEX": "1", "PIP_FIND_LINKS": str(out.resolve())}
        python = tmp / "venv/bin/python"
        for command in ([str(only(tmp / "python", "cpython-3.13.*") / "bin/python3.13"), "-m", "venv", str(tmp / "venv")],
                        [str(python), "-m", "pip", "install", "--quiet", "hgvs-sh"], [str(python), "-c", PYTHON_CHECK],
                        ["npm", "install", "--offline", "--silent", str(only(out, "hgvs-sh-*.tgz").resolve())], ["node", "check.mjs"]):
            subprocess.run([shutil.which(command[0], path=env["PATH"]) or command[0], *command[1:]], cwd=app, env=env, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    steps = parser.add_subparsers(dest="step", required=True)
    one = steps.add_parser("build")
    one.add_argument("--platform", required=True, choices=sorted(PLATFORMS))
    one.add_argument("--out", required=True, type=Path)
    joined = steps.add_parser("join")
    joined.add_argument("--platform", action="append", choices=sorted(PLATFORMS))
    joined.add_argument("folder", type=Path)
    last = steps.add_parser("verify")
    last.add_argument("--platform", required=True, choices=sorted(PLATFORMS))
    last.add_argument("folder", type=Path)
    args = parser.parse_args()
    os.environ["PATH"] = os.pathsep.join([os.environ["PATH"], str(Path.home() / ".cargo/bin"), str(Path.home() / ".local/bin")])
    if args.step == "build":
        build(args.platform, args.out)
    elif args.step == "join":
        join(args.folder, args.platform or list(PLATFORMS))
    elif PLATFORMS[args.platform]["os"] == "linux":
        verify_linux(PLATFORMS[args.platform], args.folder)
    elif args.platform == "windows-x86_64":
        verify_windows(args.folder)
    else:
        verify_macos(args.platform, args.folder)
    if args.step == "verify":
        print(f"Package verification passed on {args.platform}")


if __name__ == "__main__":
    main()
