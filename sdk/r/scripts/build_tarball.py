"""Build a self-contained R source tarball bundling the Rust SDK and vendored crates.

    python3 sdk/r/scripts/build_tarball.py --out FOLDER    build the tarball
    python3 sdk/r/scripts/build_tarball.py --in-place      only put the Rust code into sdk/r, for R CMD build

.Rbuildignore says what else in sdk/r stays out of the package.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
from typing import Any

if sys.version_info < (3, 11):
    os.execvp("python3.13", ["python3.13", *sys.argv])
import tomllib

REPO_ROOT = Path(__file__).resolve().parents[3]
R_SDK_DIR = REPO_ROOT / "sdk/r"
RUST_SDK_DIR = REPO_ROOT / "crates/hgvs-sdk"


def _format_toml_key(key: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9_-]+", key):
        return key
    return json.dumps(key)


def _format_toml_value(value: Any) -> str:
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return str(value)
    if isinstance(value, str):
        return json.dumps(value)
    if isinstance(value, list):
        return "[" + ", ".join(_format_toml_value(item) for item in value) + "]"
    if isinstance(value, dict):
        items = ", ".join(
            f"{_format_toml_key(k)} = {_format_toml_value(v)}" for k, v in value.items()
        )
        return "{ " + items + " }"
    raise TypeError(f"Unsupported TOML value type: {type(value).__name__}")


def _render_table(header: str, table: dict[str, Any]) -> list[str]:
    lines = [f"[{header}]"]
    for key, value in table.items():
        lines.append(f"{_format_toml_key(key)} = {_format_toml_value(value)}")
    lines.append("")
    return lines


def read_description_version(description_path: Path) -> str:
    match = re.search(
        r"^Version:\s*(\S+)\s*$",
        description_path.read_text(encoding="utf-8"),
        flags=re.MULTILINE,
    )
    if match is None:
        sys.exit(f"Missing Version field in {description_path}")
    return match.group(1)


def build_standalone_cargo_toml(root_manifest_path: Path, r_manifest_path: Path) -> str:
    root = tomllib.loads(root_manifest_path.read_text(encoding="utf-8"))
    r_pkg = tomllib.loads(r_manifest_path.read_text(encoding="utf-8"))

    workspace = root["workspace"]
    ws_package = workspace["package"]
    ws_deps = workspace.get("dependencies", {})
    ws_lints = workspace.get("lints", {})

    r_deps = {}
    for dep_name, dep_spec in r_pkg.get("dependencies", {}).items():
        if dep_name == "hgvs-sh" and isinstance(dep_spec, dict) and "path" in dep_spec:
            updated = dict(dep_spec)
            updated["path"] = "crates/hgvs-sdk"
            r_deps[dep_name] = updated
        else:
            r_deps[dep_name] = dep_spec

    lines: list[str] = []
    ws_header: dict[str, Any] = {"members": [".", "crates/hgvs-sdk"]}
    if "resolver" in workspace:
        ws_header["resolver"] = workspace["resolver"]
    lines.extend(_render_table("workspace", ws_header))
    lines.extend(_render_table("workspace.package", ws_package))
    if ws_deps:
        lines.extend(_render_table("workspace.dependencies", ws_deps))
    for lint_group, lint_table in ws_lints.items():
        lines.extend(_render_table(f"workspace.lints.{lint_group}", lint_table))

    lines.extend(_render_table("package", r_pkg["package"]))
    if "lib" in r_pkg:
        lines.extend(_render_table("lib", r_pkg["lib"]))
    if r_deps:
        lines.extend(_render_table("dependencies", r_deps))
    for lint_group, lint_table in r_pkg.get("lints", {}).items():
        lines.extend(_render_table(f"lints.{lint_group}", lint_table))

    release_profile = root.get("profile", {}).get("release")
    if isinstance(release_profile, dict) and release_profile:
        lines.extend(_render_table("profile.release", release_profile))

    rendered = "\n".join(lines).rstrip() + "\n"
    # Verify syntactic validity before writing.
    tomllib.loads(rendered)
    return rendered


def run(cmd: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    print(f"+ {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def bundle_rust(package: Path, env: dict[str, str]) -> None:
    """Put the Rust code into src/rust of the package in this folder, with all the crates it needs."""
    root_manifest = REPO_ROOT / "Cargo.toml"
    r_manifest = R_SDK_DIR / "Cargo.toml"
    workspace_version = tomllib.loads(root_manifest.read_text(encoding="utf-8"))["workspace"][
        "package"
    ]["version"]
    desc_version = read_description_version(R_SDK_DIR / "DESCRIPTION")
    if desc_version != workspace_version:
        sys.exit(
            f"sdk/r/DESCRIPTION version ({desc_version}) differs from workspace version ({workspace_version})"
        )

    # Standalone Rust workspace under src/rust/.
    rust_dir = package / "src/rust"
    if rust_dir.exists():
        shutil.rmtree(rust_dir)
    rust_src_dir = rust_dir / "src"
    rust_src_dir.mkdir(parents=True)
    for rs_file in sorted((R_SDK_DIR / "src").glob("*.rs")):
        shutil.copy2(rs_file, rust_src_dir / rs_file.name)

    # Bundle crates/hgvs-sdk (source, manifest, README, licenses; no tests/examples needed to build the library).
    bundled_sdk = rust_dir / "crates/hgvs-sdk"
    bundled_sdk.mkdir(parents=True)
    shutil.copy2(RUST_SDK_DIR / "Cargo.toml", bundled_sdk / "Cargo.toml")
    shutil.copy2(RUST_SDK_DIR / "README.md", bundled_sdk / "README.md")
    shutil.copy2(RUST_SDK_DIR / "LICENSE-MIT", bundled_sdk / "LICENSE-MIT")
    shutil.copy2(RUST_SDK_DIR / "LICENSE-APACHE", bundled_sdk / "LICENSE-APACHE")
    shutil.copytree(RUST_SDK_DIR / "src", bundled_sdk / "src")

    # Strip [[example]] / [[test]] / [dev-dependencies] from bundled hgvs-sdk Cargo.toml
    # so cargo vendor only bundles runtime crates required for hgvssh.
    sdk_manifest_lines = (bundled_sdk / "Cargo.toml").read_text(encoding="utf-8").splitlines()
    filtered_lines: list[str] = []
    skip_section = False
    for line in sdk_manifest_lines:
        stripped = line.strip()
        if stripped.startswith("["):
            skip_section = stripped.startswith(("[dev-dependencies", "[[test", "[[example", "[[bench"))
        if not skip_section:
            filtered_lines.append(line)
    (bundled_sdk / "Cargo.toml").write_text("\n".join(filtered_lines) + "\n", encoding="utf-8")

    standalone_manifest = build_standalone_cargo_toml(root_manifest, r_manifest)
    (rust_dir / "Cargo.toml").write_text(standalone_manifest, encoding="utf-8")
    shutil.copy2(REPO_ROOT / "Cargo.lock", rust_dir / "Cargo.lock")

    # Prune Cargo.lock to only the standalone hgvssh workspace while preserving exact pinned versions.
    subprocess.run(
        [
            "cargo",
            "metadata",
            "--format-version=1",
            "--manifest-path",
            str(rust_dir / "Cargo.toml"),
        ],
        cwd=rust_dir,
        env=env,
        check=True,
        stdout=subprocess.DEVNULL,
    )

    # Vendor ONLY the dependencies needed by the standalone hgvssh Rust workspace.
    vendor_dir = rust_dir / "vendor"
    run(
        [
            "cargo",
            "vendor",
            "--locked",
            "--manifest-path",
            str(rust_dir / "Cargo.toml"),
            str(vendor_dir),
        ],
        cwd=rust_dir,
        env=env,
    )

    # Compress vendor directory into src/rust/vendor.tar.xz and remove raw vendor directory.
    vendor_tar = rust_dir / "vendor.tar.xz"
    with tarfile.open(vendor_tar, "w:xz", preset=1) as tf:
        tf.add(vendor_dir, arcname="vendor")
    shutil.rmtree(vendor_dir)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    wanted = parser.add_mutually_exclusive_group(required=True)
    wanted.add_argument("--out", help="Output directory for the built tarball")
    wanted.add_argument("--in-place", action="store_true", help="Put the Rust code into sdk/r/src/rust")
    args = parser.parse_args()

    env = dict(os.environ)
    cargo_bin = str(Path.home() / ".cargo/bin")
    path_parts = env.get("PATH", "").split(os.pathsep)
    for extra in (cargo_bin, "/opt/homebrew/bin", "/usr/local/bin"):
        if extra not in path_parts and Path(extra).is_dir():
            path_parts.insert(0, extra)
    env["PATH"] = os.pathsep.join(path_parts)
    if args.in_place:
        bundle_rust(R_SDK_DIR, env)
        return

    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    r_bin = shutil.which("R", path=env["PATH"])
    if not r_bin:
        sys.exit(f"R binary not found on PATH ({env['PATH']})")

    with TemporaryDirectory(prefix="hgvs-r-stage-") as raw_tmp:
        tmp = Path(raw_tmp)
        stage_pkg = tmp / "hgvssh"
        shutil.copytree(R_SDK_DIR, stage_pkg)
        bundle_rust(stage_pkg, env)

        build_out = tmp / "build"
        build_out.mkdir()
        run(
            [
                r_bin,
                "CMD",
                "build",
                "--no-manual",
                "--no-build-vignettes",
                str(stage_pkg),
            ],
            cwd=build_out,
            env=env,
        )
        tarballs = sorted(build_out.glob("hgvssh_*.tar.gz"))
        if len(tarballs) != 1:
            sys.exit(f"Expected 1 tarball from R CMD build, found {tarballs}")
        dst = out_dir / tarballs[0].name
        shutil.copy2(tarballs[0], dst)
        size = dst.stat().st_size
        print(f"Built {dst} ({size} bytes / {size / (1024 * 1024):.2f} MiB)", flush=True)


if __name__ == "__main__":
    main()
