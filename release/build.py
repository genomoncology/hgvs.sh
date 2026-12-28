#!/usr/bin/env python3
"""Build a platform release folder for hgvs and optionally verify it in a clean environment."""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform as py_platform
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import time
import zipfile

if sys.version_info < (3, 11):
    os.execvp("python3.13", ["python3.13", *sys.argv])
import tomllib

REPO_ROOT = Path(__file__).resolve().parents[1]
LICENSE_FILES = ("LICENSE-MIT", "LICENSE-APACHE")
MAX_GLIBC = (2, 28)

PLATFORMS = {
    "windows-x86_64": {"os": "win32", "rust_target": "x86_64-pc-windows-msvc"},
    "linux-x86_64": {
        "os": "linux",
        "rust_target": "x86_64-unknown-linux-gnu",
        "image": "quay.io/pypa/manylinux_2_28_x86_64",
        "docker_platform": "linux/amd64",
    },
    "linux-aarch64": {
        "os": "linux",
        "rust_target": "aarch64-unknown-linux-gnu",
        "image": "quay.io/pypa/manylinux_2_28_aarch64",
        "docker_platform": "linux/arm64",
    },
    "darwin-arm64": {
        "os": "darwin",
        "rust_target": "aarch64-apple-darwin",
        "macho_arch": "arm64",
        "deployment_target": "11.0",
    },
    "darwin-x86_64": {
        "os": "darwin",
        "rust_target": "x86_64-apple-darwin",
        "macho_arch": "x86_64",
        "deployment_target": "11.0",
    },
}

DOCKER_SETUP_SCRIPT = r"""
set -eu
export RUSTUP_HOME=/tmp/rustup
export CARGO_HOME=/tmp/cargo
export CARGO_TARGET_DIR=/tmp/target
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
  | sh -s -- -y --profile minimal --default-toolchain "$RUST_CHANNEL" --no-modify-path
export PATH="$CARGO_HOME/bin:$PATH"
SEP=$(printf '\037')
export CARGO_ENCODED_RUSTFLAGS="-C${SEP}strip=symbols${SEP}--remap-path-prefix=/src=/hgvs${SEP}--remap-path-prefix=/tmp/cargo=/cargo${SEP}--remap-path-prefix=/tmp/rustup=/rustup${SEP}--remap-path-prefix=/tmp/target=/target${SEP}--remap-path-prefix=/root=/home"
export CFLAGS="-ffile-prefix-map=/src=/hgvs -ffile-prefix-map=/tmp/cargo=/cargo -ffile-prefix-map=/tmp/rustup=/rustup -ffile-prefix-map=/root=/home"
"""

DOCKER_BUILD_SCRIPT = DOCKER_SETUP_SCRIPT + r"""
cargo build --locked --manifest-path /src/Cargo.toml --release --target "$RUST_TARGET" -p hgvs-cli --bin hgvs
cp "/tmp/target/$RUST_TARGET/release/hgvs" /out/hgvs
chmod 755 /out/hgvs
readelf -V /out/hgvs > /out/readelf.txt
if [ -n "${HOST_UID:-}" ] && [ -n "${HOST_GID:-}" ]; then
  chown "$HOST_UID:$HOST_GID" /out/hgvs /out/readelf.txt
fi
"""

CLEAN_VERIFY_SCRIPT = r"""
import json, os, re, shutil, subprocess, sys, time
from pathlib import Path

sys.path.insert(0, os.environ["HGVS_SERVER_DIR"])
from server import LoopbackServer

if os.environ.get("HGVS_EXPECT_NO_RUST") == "1":
    assert shutil.which("cargo") is None, "cargo must not be present in clean container"
    assert shutil.which("rustc") is None, "rustc must not be present in clean container"

home = Path(os.environ["HOME"])
install_cmd = json.loads(os.environ["HGVS_INSTALL_CMD"])
env = dict(os.environ)
env["HGVS_INSTALL_URL"] = os.environ["HGVS_RELEASE_DIR"]

t0 = time.monotonic()
res = subprocess.run(install_cmd, env=env, text=True, capture_output=True, check=False)
install_ms = (time.monotonic() - t0) * 1000.0
if res.returncode != 0:
    sys.stderr.write(res.stdout + res.stderr)
    sys.exit(f"install.sh failed with exit {res.returncode}")

binary = home / ".local/bin/hgvs"
assert binary.is_file() and not binary.is_symlink(), "installed binary missing"
version_out = subprocess.check_output([str(binary), "--version"], text=True).strip()
assert version_out == f"hgvs {os.environ['HGVS_VERSION']}", f"unexpected version: {version_out!r}"

max_glibc = None
if os.environ.get("HGVS_CHECK_READELF") == "1":
    readelf = subprocess.check_output(["readelf", "-V", str(binary)], text=True)
    versions = [tuple(int(p) for p in v.split(".")) for v in re.findall(r"GLIBC_(\d+(?:\.\d+)+)", readelf)]
    assert versions, "no GLIBC version symbols found"
    top = max(versions)
    assert top <= (2, 28), f"binary requires GLIBC_{'.'.join(map(str, top))} > 2.28"
    max_glibc = ".".join(map(str, top))

with LoopbackServer() as srv:
    out = subprocess.check_output(
        [str(binary), "--url", srv.url, "--json", "parse", "NP_004324.2:p.(V600E)"],
        env=env, text=True,
    )
parsed = json.loads(out)
assert parsed["status"] == "ok", f"lookup failed: {parsed}"
assert parsed["hgvs"] == "NP_004324.2:p.(Val600Glu)", f"unexpected spelling: {parsed}"

binary.unlink()
(home / ".local/bin").rmdir()
(home / ".local").rmdir()
leftovers = list(home.rglob("*"))
assert not leftovers, f"removal left files behind: {leftovers}"

print(json.dumps({
    "install_ms": round(install_ms, 1),
    "version": version_out,
    "max_glibc": max_glibc,
    "hgvs": parsed["hgvs"],
}))
"""


def workspace_version() -> str:
    return tomllib.loads((REPO_ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]


def rust_channel() -> str:
    return tomllib.loads((REPO_ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]["channel"]


def source_commit() -> str:
    """The commit that these files are, and whether something in them was changed since."""
    def git(*words: str) -> str:
        return subprocess.check_output(["git", *words], cwd=REPO_ROOT, text=True).strip()

    return git("rev-parse", "HEAD") + (" with changes" if git("status", "--porcelain") else "")


def record(out: Path, step: str, files: list[Path], commit: str) -> None:
    """Write down which files this step made, from which commit. Each step has its own list, so all fit into one folder."""
    lines = [f"commit {commit}\n"]
    lines += [f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.relative_to(out).as_posix()}\n" for path in files]
    (out / f"built-{step}.txt").write_bytes("".join(lines).encode())


def read_records(folder: Path) -> tuple[str, dict[str, str]]:
    """The one commit that everything in this folder was built from, and the checksum of each file."""
    commits: dict[str, str] = {}
    files: dict[str, str] = {}
    for path in sorted(folder.glob("built-*.txt")):
        first, *rest = path.read_text(encoding="utf-8").splitlines()
        commits[path.name] = first.removeprefix("commit ")
        for line in rest:
            digest, name = line.split("  ", 1)
            if not (folder / name).is_file():
                sys.exit(f"{name} is missing in {folder}, and {path.name} lists it")
            if hashlib.sha256((folder / name).read_bytes()).hexdigest() != digest or files.get(name, digest) != digest:
                sys.exit(f"{name} isn't what its checksum in {path.name} says")
            files[name] = digest
    if not commits:
        sys.exit(f"{folder} has no built-*.txt, which release/build.py and release/build_packages.py write")
    if len(set(commits.values())) != 1:
        sys.exit("These pieces come from different commits:\n" + "\n".join(f"  {name}: {commit}" for name, commit in commits.items()))
    return commits.popitem()[1], files


def docker_base_cmd(docker_platform: str) -> list[str]:
    cmd = ["docker", "run", "--rm", "--platform", docker_platform]
    return cmd


def check_glibc_versions(readelf_output: str) -> str:
    versions = [tuple(int(p) for p in v.split(".")) for v in re.findall(r"GLIBC_(\d+(?:\.\d+)+)", readelf_output)]
    if not versions:
        sys.exit("readelf found no GLIBC version symbols in Linux binary")
    top = max(versions)
    if top > MAX_GLIBC:
        sys.exit(f"Linux binary requires GLIBC_{'.'.join(map(str, top))}, above allowed 2.28")
    return ".".join(map(str, top))


def check_macos_binary(binary: Path, expected_arch: str, max_target: str) -> str:
    archs = subprocess.check_output(["lipo", "-archs", str(binary)], text=True).split()
    if archs != [expected_arch]:
        sys.exit(f"Expected Mach-O arch {expected_arch}, got {archs}")
    otool = subprocess.check_output(["otool", "-l", str(binary)], text=True)
    matches = re.findall(
        r"cmd LC_BUILD_VERSION\s+cmdsize \d+\s+platform \S+\s+minos ([0-9.]+)"
        r"|cmd LC_VERSION_MIN_MACOSX\s+cmdsize \d+\s+version ([0-9.]+)",
        otool,
    )
    versions = [a or b for a, b in matches]
    if not versions:
        sys.exit("Could not find macOS deployment target in otool -l output")
    cap = tuple(int(p) for p in max_target.split("."))
    for ver in versions:
        if tuple(int(p) for p in ver.split(".")) > cap:
            sys.exit(f"macOS binary deployment target {ver} exceeds {max_target}")
    return versions[0]


def check_no_build_paths(binary: Path, extra_paths: list[str]) -> None:
    data = binary.read_bytes()
    candidates = {
        str(REPO_ROOT),
        str(REPO_ROOT.resolve()),
        str(Path.home()),
        str(Path.home().resolve()),
        os.getcwd(),
        str(Path(os.getcwd()).resolve()),
        *extra_paths,
    }
    cargo_home = os.environ.get("CARGO_HOME")
    if cargo_home:
        candidates.add(cargo_home)
        candidates.add(str(Path(cargo_home).resolve()))
    found = [p for p in sorted(candidates) if len(p) > 4 and p.encode("utf-8") in data]
    if found:
        sys.exit(f"Build machine path(s) found in {binary}: {found}")


def run_in_build_container(spec: dict[str, str], staging: Path, script: str) -> None:
    """Run a script with the repository at /src, read-only, and `staging` at /out."""
    cores = os.environ.get("CARGO_BUILD_JOBS") or str(os.cpu_count() or 2)
    cmd = [
        *docker_base_cmd(spec["docker_platform"]),
        "-v", f"{REPO_ROOT.resolve()}:/src:ro",
        "-v", f"{staging.resolve()}:/out",
        "-e", f"RUST_CHANNEL={rust_channel()}",
        "-e", f"RUST_TARGET={spec['rust_target']}",
        "-e", f"CARGO_BUILD_JOBS={cores}",
    ]
    if sys.platform == "linux":
        cmd += ["-e", f"HOST_UID={os.getuid()}", "-e", f"HOST_GID={os.getgid()}"]
    cmd += [spec["image"], "sh", "-eu", "-c", script]
    subprocess.run(cmd, check=True)


def build_linux(spec: dict[str, str], staging: Path) -> tuple[Path, str]:
    run_in_build_container(spec, staging, DOCKER_BUILD_SCRIPT)
    binary = staging / "hgvs"
    max_glibc = check_glibc_versions((staging / "readelf.txt").read_text(encoding="utf-8"))
    check_no_build_paths(binary, ["/tmp/cargo", "/tmp/rustup", "/tmp/target", "/root"])
    return binary, f"GLIBC_{max_glibc}"


def native_build_env(platform_name: str, spec: dict[str, str]) -> tuple[dict[str, str], list[str]]:
    """The settings of a build for this platform, and the folders that nothing built may name."""
    if sys.platform != spec["os"]:
        sys.exit(f"{platform_name} must be built on {spec['os']}")
    cargo_bin = str(Path.home() / ".cargo/bin")
    env = dict(os.environ)
    if cargo_bin not in env.get("PATH", "").split(os.pathsep):
        env["PATH"] = cargo_bin + os.pathsep + env.get("PATH", "")

    rust_target = spec["rust_target"]
    installed_targets = subprocess.check_output(
        ["rustup", "target", "list", "--installed"], env=env, text=True
    ).splitlines()
    if rust_target not in installed_targets:
        subprocess.run(["rustup", "target", "add", rust_target], env=env, check=True)

    target_dir = (REPO_ROOT / "target" / "release-build" / platform_name).resolve()
    cargo_home = Path(env.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    rustup_home = Path(env.get("RUSTUP_HOME", Path.home() / ".rustup")).resolve()
    home_raw, home_res = str(Path.home()), str(Path.home().resolve())
    repo_raw, repo_res = str(REPO_ROOT), str(REPO_ROOT.resolve())

    remaps = [
        (repo_res, "/hgvs"), (repo_raw, "/hgvs"),
        (str(target_dir), "/target"),
        (str(cargo_home), "/cargo"),
        (str(rustup_home), "/rustup"),
        (home_res, "/home"), (home_raw, "/home"),
    ]
    rustflags = ["-C", "strip=symbols"]
    cflags = [f"-mmacosx-version-min={spec['deployment_target']}"] if sys.platform == "darwin" else []
    seen: set[str] = set()
    for src, dst in remaps:
        if src not in seen:
            seen.add(src)
            rustflags.append(f"--remap-path-prefix={src}={dst}")
            if sys.platform == "darwin":
                cflags.append(f"-ffile-prefix-map={src}={dst}")
            else:
                rustflags.append(f"--remap-path-prefix={Path(src).as_posix()}={dst}")

    if sys.platform == "darwin":
        env["MACOSX_DEPLOYMENT_TARGET"] = spec["deployment_target"]
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(rustflags)
    env["CFLAGS"] = " ".join(cflags)
    return env, [str(target_dir), str(cargo_home), str(rustup_home)]


def build_native(platform_name: str, spec: dict[str, str], staging: Path) -> tuple[Path, str]:
    env, folders = native_build_env(platform_name, spec)
    rust_target = spec["rust_target"]
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--target", rust_target, "-p", "hgvs-cli", "--bin", "hgvs"],
        cwd=REPO_ROOT, env=env, check=True,
    )
    if sys.platform == "win32":
        binary = Path(env["CARGO_TARGET_DIR"]) / rust_target / "release/hgvs.exe"
        check_no_build_paths(binary, folders)
        return binary, rust_target
    binary = staging / "hgvs"
    shutil.copy2(Path(env["CARGO_TARGET_DIR"]) / rust_target / "release" / "hgvs", binary)
    binary.chmod(0o755)
    minos = check_macos_binary(binary, spec["macho_arch"], spec["deployment_target"])
    check_no_build_paths(binary, folders)
    return binary, f"minos {minos}"


def package_release(platform_name: str, version: str, binary: Path, out_dir: Path) -> tuple[Path, str]:
    out_dir.mkdir(parents=True, exist_ok=True)
    if platform_name == "windows-x86_64":
        archive = out_dir / f"hgvs-{version}-{platform_name}.zip"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as packed:
            packed.write(binary, "hgvs.exe")
            for lic in LICENSE_FILES:
                packed.write(REPO_ROOT / lic, lic)
    else:
        archive = out_dir / f"hgvs-{version}-{platform_name}.tar.gz"
        with tarfile.open(archive, mode="w:gz", format=tarfile.USTAR_FORMAT) as tf:
            for arcname, src, mode in (
                ("hgvs", binary, 0o755),
                ("LICENSE-MIT", REPO_ROOT / "LICENSE-MIT", 0o644),
                ("LICENSE-APACHE", REPO_ROOT / "LICENSE-APACHE", 0o644),
            ):
                data = src.read_bytes()
                info = tarfile.TarInfo(name=arcname)
                info.size = len(data)
                info.mode = mode
                info.uid = info.gid = info.mtime = 0
                info.uname = info.gname = ""
                tf.addfile(info, io.BytesIO(data))

    for lic in LICENSE_FILES:
        shutil.copy2(REPO_ROOT / lic, out_dir / lic)

    sums_lines = []
    for path in sorted([*out_dir.glob("hgvs-*.tar.gz"), *out_dir.glob("hgvs-*.zip")]):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        sums_lines.append(f"{digest}  {path.name}\n")
    (out_dir / "SHA256SUMS").write_bytes("".join(sums_lines).encode())
    return archive, hashlib.sha256(archive.read_bytes()).hexdigest()


def write_sha_tool(bin_dir: Path, name: str = "sha256sum", marker: Path | None = None) -> Path:
    """Write a Python hashlib stand-in for sha256sum or shasum (-a 256 FILE)."""
    check = (
        "assert sys.argv[1:3] == ['-a', '256'] and len(sys.argv) == 4, sys.argv; target = sys.argv[3]"
        if name == "shasum"
        else "assert len(sys.argv) == 2, sys.argv; target = sys.argv[1]"
    )
    mark = f"Path({str(marker)!r}).write_text('used', encoding='utf-8'); " if marker else ""
    code = (
        "import hashlib, sys; from pathlib import Path; "
        f"{mark}{check}; "
        "print(f'{hashlib.sha256(Path(target).read_bytes()).hexdigest()}  {target}')"
    )
    tool = bin_dir / name
    tool.write_text(f"#!/bin/sh\nexec {shlex.quote(sys.executable)} -c {shlex.quote(code)} \"$@\"\n", encoding="utf-8")
    tool.chmod(0o755)
    return tool


def path_with_sha256sum(base_path: str, shim_dir: Path) -> str:
    """Put a Python sha256sum stand-in first on PATH so install.sh uses it consistently."""
    shim_dir.mkdir(parents=True, exist_ok=True)
    write_sha_tool(shim_dir, "sha256sum")
    return f"{shim_dir}:{base_path}" if base_path else str(shim_dir)


def verify_release(platform_name: str, spec: dict[str, str], version: str, out_dir: Path) -> dict[str, object]:
    if spec["os"] == "win32":
        from check_windows import check_install
        return check_install(out_dir.resolve(), version)
    if spec["os"] == "linux":
        cmd = [
            *docker_base_cmd(spec["docker_platform"]),
            "-v", f"{out_dir.resolve()}:/release:ro",
            "-v", f"{(REPO_ROOT / 'install.sh').resolve()}:/install.sh:ro",
            "-v", f"{(REPO_ROOT / 'sdk/python/tests/server.py').resolve()}:/verify/server.py:ro",
            "-v", f"{(REPO_ROOT / 'conformance').resolve()}:/verify/conformance:ro",
            "-e", "HOME=/tmp/clean-home",
            "-e", "HGVS_RELEASE_DIR=/release",
            "-e", "HGVS_SERVER_DIR=/verify",
            "-e", "HGVS_REPO_ROOT=/verify",
            "-e", f"HGVS_VERSION={version}",
            "-e", "HGVS_EXPECT_NO_RUST=1",
            "-e", "HGVS_CHECK_READELF=1",
            "-e", f"HGVS_INSTALL_CMD={json.dumps(['sh', '/install.sh'])}",
            spec["image"],
            "sh", "-eu", "-c",
            "mkdir -p /tmp/clean-home; "
            "PY=$(ls /opt/python/cp312-cp312/bin/python3 /opt/python/cp311-cp311/bin/python3 2>/dev/null | head -n 1); "
            "${PY:-python3} -c \"$1\"",
            "verify", CLEAN_VERIFY_SCRIPT,
        ]
        out = subprocess.check_output(cmd, text=True).strip()
        return json.loads(out.splitlines()[-1])

    with TemporaryDirectory() as clean_root:
        home = Path(clean_root) / "home"
        home.mkdir()
        install_cmd = ["sh", str(REPO_ROOT / "install.sh")]
        if platform_name == "darwin-x86_64" and py_platform.machine() == "arm64":
            install_cmd = ["arch", "-x86_64", *install_cmd]
        env = {
            "HOME": str(home),
            "TMPDIR": clean_root,
            "PATH": path_with_sha256sum("/usr/bin:/bin:/usr/sbin:/sbin", Path(clean_root) / "sha-bin"),
            "HGVS_RELEASE_DIR": str(out_dir.resolve()),
            "HGVS_SERVER_DIR": str(REPO_ROOT / "sdk/python/tests"),
            "HGVS_REPO_ROOT": str(REPO_ROOT),
            "HGVS_VERSION": version,
            "HGVS_EXPECT_NO_RUST": "1",
            "HGVS_CHECK_READELF": "0",
            "HGVS_INSTALL_CMD": json.dumps(install_cmd),
        }
        out = subprocess.check_output([sys.executable, "-c", CLEAN_VERIFY_SCRIPT], env=env, text=True).strip()
        return json.loads(out.splitlines()[-1])


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True, choices=sorted(PLATFORMS))
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--verify", action="store_true", help="Install in a clean environment, run loopback lookup, and remove")
    args = parser.parse_args()

    spec = PLATFORMS[args.platform]
    version = workspace_version()
    commit = source_commit()
    with TemporaryDirectory() as staging_s:
        staging = Path(staging_s)
        t0 = time.monotonic()
        if spec["os"] == "linux":
            binary, compat = build_linux(spec, staging)
        else:
            binary, compat = build_native(args.platform, spec, staging)
        binary_size = binary.stat().st_size
        archive, digest = package_release(args.platform, version, binary, args.out)
        record(args.out, f"command-{args.platform}", [archive], commit)
        build_s = time.monotonic() - t0

    summary: dict[str, object] = {
        "platform": args.platform,
        "version": version,
        "binary_bytes": binary_size,
        "binary_mib": round(binary_size / (1024 * 1024), 2),
        "archive": str(archive),
        "archive_bytes": archive.stat().st_size,
        "sha256": digest,
        "compat": compat,
        "build_s": round(build_s, 1),
    }
    if args.verify:
        summary["verify"] = verify_release(args.platform, spec, version, args.out)
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
