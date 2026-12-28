"""Build the hgvs-sh npm tarball and run outside-in tests in an empty folder."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory


REPO_ROOT = Path(__file__).resolve().parents[3]
TS_SDK_DIR = REPO_ROOT / "sdk/typescript"
TESTS_DIR = TS_SDK_DIR / "tests"
EXAMPLES_DIR = TS_SDK_DIR / "examples"
PAGES = [TS_SDK_DIR / "README.md", REPO_ROOT / "docs/node.md", REPO_ROOT / "docs/guides/node.md"]


def run(cmd: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    print(f"+ {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def extract_readme_ts_examples(target_dir: Path) -> list[Path]:
    blocks = []
    for page in PAGES:
        found = re.findall(r"```(?:ts|typescript|js|javascript)\n(.*?)```", page.read_text(encoding="utf-8"), flags=re.DOTALL)
        if not found:
            sys.exit(f"No TypeScript/JavaScript examples found in {page}")
        blocks += found
    out_files: list[Path] = []
    for idx, block in enumerate(blocks):
        out = target_dir / f"readme_example_{idx}.ts"
        out.write_text(block, encoding="utf-8")
        out_files.append(out)
    return out_files


def cdylib_name() -> str:
    if sys.platform == "darwin":
        return "libhgvs_sh_node.dylib"
    if sys.platform == "win32":
        return "hgvs_sh_node.dll"
    return "libhgvs_sh_node.so"


def verify_tarball(tarball_path: Path) -> None:
    with tarfile.open(tarball_path, "r:gz") as archive:
        names = archive.getnames()
        for member_name in names:
            parts = Path(member_name).parts
            if "package-lock.json" in parts or "npm-shrinkwrap.json" in parts:
                sys.exit(f"Packed tarball must not contain a lock file: {member_name}")
            if "node_modules" in parts:
                sys.exit(f"Packed tarball must not contain node_modules: {member_name}")
        pkg_member = archive.extractfile("package/package.json")
        if pkg_member is None:
            sys.exit("Packed tarball is missing package/package.json")
        pkg_json = json.loads(pkg_member.read().decode("utf-8"))
        for dep_key in ("dependencies", "optionalDependencies", "peerDependencies"):
            if pkg_json.get(dep_key):
                sys.exit(f"Packed tarball must have no {dep_key}, found {pkg_json[dep_key]}")


def readme_install_steps() -> str:
    block = re.search(r"```sh\n(.*?)```", PAGES[1].read_text(encoding="utf-8"), flags=re.DOTALL)
    if block is None:
        sys.exit(f"No install steps found in {PAGES[1]}")
    # The page tells readers to swap this one file name for their system.
    return block.group(1).replace("libhgvs_sh_node.dylib", cdylib_name())


def build_tarball(tmp: Path, env: dict[str, str]) -> tuple[Path, str, Path]:
    """Follow the install steps of docs/node.md in a clean copy of the repository."""
    checkout = tmp / "checkout"
    listed = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=REPO_ROOT
    )
    for name in os.fsdecode(listed).split("\0"):
        if name and (REPO_ROOT / name).is_file():
            (checkout / name).parent.mkdir(parents=True, exist_ok=True)
            # Do not preserve old mtimes: CARGO_TARGET_DIR is reused, so an older edit would look already built.
            shutil.copy(REPO_ROOT / name, checkout / name)
    target_dir = Path(env["CARGO_TARGET_DIR"])
    target_dir.mkdir(parents=True, exist_ok=True)
    if os.name == "nt":
        # Git Bash can follow a junction without Developer Mode or elevation.
        run(["cmd", "/c", "mklink", "/J", str(checkout / "target"), str(target_dir)])
    else:
        (checkout / "target").symlink_to(target_dir, target_is_directory=True)

    run(
        ["sh", "-ex", "-c", readme_install_steps()],
        cwd=checkout,
        env={**env, "npm_config_prefer_offline": "true"},
    )

    package = checkout / "sdk/typescript"
    tsc = package / "node_modules/.bin" / ("tsc.cmd" if os.name == "nt" else "tsc")
    if not tsc.is_file():
        sys.exit(f"Installed devDependencies are missing {tsc}")
    tarballs = sorted(package.glob("hgvs-sh-*.tgz"))
    if len(tarballs) != 1:
        sys.exit(f"Expected 1 packed tarball, found {tarballs}")
    verify_tarball(tarballs[0])
    return tarballs[0], str(tsc), package / "node_modules/@types"


HELPERS = {"server.mjs", "worker.mjs"}


def test_files(folder: Path = TESTS_DIR) -> list[Path]:
    found = sorted(folder.rglob("*.test.mjs"))
    extra = sorted(
        p for p in folder.rglob("*")
        if p.is_file() and p.suffix in {".mjs", ".js", ".cjs", ".ts"} and p not in found and p.name not in HELPERS
    )
    if extra:
        sys.exit(f"Unrun Node test file(s): {', '.join(str(p.relative_to(folder)) for p in extra)}")
    if not found:
        sys.exit(f"No Node test files found in {folder}")
    return found


def main() -> None:
    allow_missing = "--allow-missing-package" in sys.argv[1:]
    base_env = dict(os.environ)
    cargo_bin = str(Path.home() / ".cargo/bin")
    local_bin = str(Path.home() / ".local/bin")
    path_parts = base_env.get("PATH", "").split(os.pathsep)
    for extra in (cargo_bin, local_bin):
        if extra not in path_parts:
            path_parts.insert(0, extra)
    base_env["PATH"] = os.pathsep.join(path_parts)
    base_env.setdefault("CARGO_TARGET_DIR", str((REPO_ROOT / "target").resolve()))

    with TemporaryDirectory(prefix="hgvs-node-test-") as raw_tmp:
        tmp = Path(raw_tmp)
        tarball_path: Path | None = None
        tsc: str | None = None
        types_root: Path | None = None

        if (TS_SDK_DIR / "package.json").is_file() and (TS_SDK_DIR / "Cargo.toml").is_file():
            tarball_path, tsc, types_root = build_tarball(tmp, base_env)
        elif not allow_missing:
            sys.exit(f"Missing {TS_SDK_DIR / 'package.json'} or {TS_SDK_DIR / 'Cargo.toml'}")

        clean_dir = tmp / "workdir"
        clean_dir.mkdir()
        (clean_dir / "package.json").write_text(
            json.dumps({"private": True, "type": "module"}) + "\n",
            encoding="utf-8",
        )
        if tarball_path is not None:
            run(
                [shutil.which("npm") or "npm", "install", "--prefer-offline", "--no-audit", "--no-fund", str(tarball_path)],
                cwd=clean_dir,
                env=base_env,
            )

        staged_tests = clean_dir / "tests"
        shutil.copytree(TESTS_DIR, staged_tests)

        test_env = dict(base_env)
        test_env["HGVS_REPO_ROOT"] = str(REPO_ROOT)
        test_env["HGVS_PYTHON"] = sys.executable
        test_env["HGVS_TARBALL_PATH"] = str(tarball_path) if tarball_path else ""
        # Isolate XDG homes so host config files never leak into tests.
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

        sys.path.insert(0, str(REPO_ROOT / "sdk"))
        from checks import Checks
        from check_connect import check_connect
        checks = Checks()
        checks.run("connect", check_connect, ["node", "--input-type=module", "-e", """
import { createClient } from "hgvs-sh";
const c = createClient();
const ac = new AbortController();
const call = c.parse("x", { signal: ac.signal });
console.log("ready");
setTimeout(() => ac.abort(), 250);
try { await call; } catch (err) {
  if (err !== ac.signal.reason) throw err;
  console.log("interrupted");
}
"""], cwd=clean_dir, env=test_env, node=True)

        if tsc is not None and types_root is not None:
            check_dir = clean_dir / "typecheck"
            check_dir.mkdir()
            shutil.copy2(EXAMPLES_DIR / "typed_examples.ts", check_dir / "typed_examples.ts")
            extract_readme_ts_examples(check_dir)
            tsconfig = {
                "compilerOptions": {
                    "target": "ES2022",
                    "module": "NodeNext",
                    "moduleResolution": "NodeNext",
                    "strict": True,
                    "noUncheckedIndexedAccess": True,
                    "outDir": str(clean_dir / "examples"),
                    "exactOptionalPropertyTypes": True,
                    "typeRoots": [str(types_root)],
                    "types": ["node"],
                },
                "include": ["./*.ts"],
            }
            (check_dir / "tsconfig.json").write_text(
                json.dumps(tsconfig, indent=2) + "\n",
                encoding="utf-8",
            )
            checks.run("tsc", run, [tsc, "-p", str(check_dir / "tsconfig.json")], cwd=clean_dir, env=test_env)

        checks.run("node", run, ["node", "--test", *(str(p) for p in test_files(staged_tests))], cwd=clean_dir, env=test_env)
        checks.finish()


if __name__ == "__main__":
    main()
