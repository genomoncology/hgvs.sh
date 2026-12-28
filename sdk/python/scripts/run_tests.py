"""Build the hgvs-sh wheel and run outside-in tests in a clean environment."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory


REPO_ROOT = Path(__file__).resolve().parents[3]
PYTHON_SDK_DIR = REPO_ROOT / "sdk/python"
TESTS_DIR = PYTHON_SDK_DIR / "tests"
EXAMPLES_DIR = PYTHON_SDK_DIR / "examples"
PAGES = [PYTHON_SDK_DIR / "README.md", REPO_ROOT / "docs/python.md"]
MIGRATE_GUIDE_PATH = REPO_ROOT / "docs/migrate-from-biocommons.md"
BIOCOMMONS_MARKER = "<!-- biocommons -->"


def run(cmd: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    print(f"+ {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def extract_readme_examples(target: Path) -> Path:
    blocks = []
    for page in PAGES:
        found = re.findall(r"```python\n(.*?)```", page.read_text(encoding="utf-8"), flags=re.DOTALL)
        if not found:
            sys.exit(f"No python examples found in {page}")
        blocks += found
    parts = ["from __future__ import annotations\n"]
    for idx, block in enumerate(blocks):
        indented = "\n".join(f"    {line}" if line else "" for line in block.splitlines())
        parts.append(f"def _readme_example_{idx}() -> None:\n{indented}\n")
    out = target / "readme_examples_check.py"
    out.write_text("\n".join(parts), encoding="utf-8")
    return out


def extract_migrate_guide_examples(target: Path) -> tuple[Path, list[str]]:
    if not MIGRATE_GUIDE_PATH.is_file():
        sys.exit(f"Missing migration guide: {MIGRATE_GUIDE_PATH}")
    text = MIGRATE_GUIDE_PATH.read_text(encoding="utf-8")
    pattern = re.compile(
        r"(?P<marker><!--\s*biocommons\s*-->[ \t]*\n(?:[ \t]*\n)*)?```python\n(?P<code>.*?)```",
        flags=re.DOTALL,
    )
    new_blocks: list[str] = []
    old_count = 0
    for match in pattern.finditer(text):
        code = match.group("code")
        if match.group("marker"):
            old_count += 1
            if "hgvs_sh" in code:
                sys.exit(
                    f"Biocommons block #{old_count} in {MIGRATE_GUIDE_PATH} must not reference hgvs_sh"
                )
            compile(code, f"{MIGRATE_GUIDE_PATH}#biocommons-{old_count}", "exec")
            continue
        new_blocks.append(code)
    if not new_blocks:
        sys.exit(f"No runnable hgvs-sh python blocks found in {MIGRATE_GUIDE_PATH}")
    parts = ["from __future__ import annotations\n"]
    for idx, block in enumerate(new_blocks):
        indented = "\n".join(f"    {line}" if line else "" for line in block.splitlines())
        parts.append(f"def _migrate_example_{idx}() -> None:\n{indented}\n")
    out = target / "migrate_guide_examples_check.py"
    out.write_text("\n".join(parts), encoding="utf-8")
    return out, new_blocks


def run_migrate_guide_examples(
    venv_python: str,
    clean_dir: Path,
    new_blocks: list[str],
    test_env: dict[str, str],
) -> None:
    blocks_file = clean_dir / "migrate_guide_blocks.json"
    blocks_file.write_text(json.dumps(new_blocks), encoding="utf-8")
    runner = clean_dir / "run_migrate_guide.py"
    runner.write_text(
        f"""from __future__ import annotations

import json
import os
from pathlib import Path
import sys
from typing import Any

sys.path.insert(0, {str(TESTS_DIR)!r})

import hgvs_sh
from server import LoopbackServer, RecordedCall, ScriptedReply, batch_reply, conformance_handler


NOT_HGVS_ERROR: dict[str, Any] = {{
    "code": "invalid_input",
    "message": "Check the HGVS syntax.",
    "details": {{
        "parser_code": "hgvs.molecule.invalid",
        "span": {{"end": 1, "start": 0}},
    }},
    "request_id": "req-guide-bad",
}}


def guide_handler(call: RecordedCall) -> ScriptedReply:
    if call.method == "POST":
        payload = call.json_body
        if call.path in ("/annotate", "/map/g-to-c", "/map/c-to-g", "/map/c-to-p"):
            if payload.get("variant") == "not-hgvs":
                return ScriptedReply(
                    422,
                    {{
                        "status": "error",
                        "error": dict(NOT_HGVS_ERROR),
                    }},
                )
            if "variants" in payload and "not-hgvs" in payload["variants"]:
                rows = []
                for item in payload.pop("variants"):
                    if item == "not-hgvs":
                        rows.append({{"status": "error", "input": item, "error": NOT_HGVS_ERROR}})
                    else:
                        payload["variant"] = item
                        single = RecordedCall(
                            method=call.method,
                            path=call.path,
                            headers=call.headers,
                            body=json.dumps(payload).encode("utf-8"),
                            client_port=call.client_port,
                        )
                        body = conformance_handler(single).body
                        assert isinstance(body, dict)
                        rows.append(body)
                return batch_reply(rows)
    return conformance_handler(call)


def main() -> None:
    installed_file = Path(hgvs_sh.__file__).resolve()
    source_tree = (Path(os.environ["HGVS_REPO_ROOT"]) / "sdk/python/python").resolve()
    assert not installed_file.is_relative_to(source_tree), (
        f"Migration guide examples must run from the installed wheel: {{installed_file}}"
    )
    blocks: list[str] = json.loads(Path({str(blocks_file)!r}).read_text(encoding="utf-8"))
    with LoopbackServer(handler=guide_handler) as server:
        os.environ["HGVS_URL"] = server.url
        for idx, code in enumerate(blocks):
            hgvs_sh.configure()
            namespace: dict[str, Any] = {{}}
            exec(
                compile(code, f"docs/migrate-from-biocommons.md#example-{{idx}}", "exec"),
                namespace,
            )
    print(f"Executed {{len(blocks)}} migration guide examples against loopback server", flush=True)


if __name__ == "__main__":
    main()
""",
        encoding="utf-8",
    )
    run([venv_python, str(runner)], cwd=clean_dir, env=test_env)


def executable(venv: Path, tool: str) -> str:
    return str(venv / ("Scripts/" + tool + ".exe" if os.name == "nt" else "bin/" + tool))


def find_or_install_maturin(tmp: Path, env: dict[str, str]) -> str:
    existing = shutil.which("maturin", path=env.get("PATH"))
    if existing:
        return existing
    build_venv = tmp / "maturin-venv"
    run(["uv", "venv", "--python", "3.13", str(build_venv)], env=env)
    maturin_python = executable(build_venv, "python")
    run(["uv", "pip", "install", "--python", maturin_python, "maturin"], env=env)
    return executable(build_venv, "maturin")


HELPERS = {"server.py", "conftest.py"}


def test_files(folder: Path = TESTS_DIR) -> list[Path]:
    found = sorted(
        p for p in folder.rglob("*.py")
        if p.name.startswith("test_") or p.name.endswith("_test.py")
    )
    extra = sorted(
        p for p in folder.rglob("*.py")
        if p not in found and p.name not in HELPERS and "__pycache__" not in p.parts
    )
    if extra:
        sys.exit(f"Unrun Python test file(s): {', '.join(str(p.relative_to(folder)) for p in extra)}")
    if not found:
        sys.exit(f"No Python test files found in {folder}")
    return found


def main() -> None:
    allow_missing = "--allow-missing-wheel" in sys.argv[1:]
    base_env = dict(os.environ)
    cargo_bin = str(Path.home() / ".cargo/bin")
    local_bin = str(Path.home() / ".local/bin")
    path_parts = base_env.get("PATH", "").split(os.pathsep)
    for extra in (cargo_bin, local_bin):
        if extra not in path_parts:
            path_parts.insert(0, extra)
    base_env["PATH"] = os.pathsep.join(path_parts)
    base_env.setdefault("CARGO_TARGET_DIR", str((REPO_ROOT / "target").resolve()))

    with TemporaryDirectory(prefix="hgvs-py-test-") as raw_tmp:
        tmp = Path(raw_tmp)
        wheel_path: Path | None = None

        if (PYTHON_SDK_DIR / "pyproject.toml").is_file():
            wheels_dir = tmp / "wheels"
            wheels_dir.mkdir()
            maturin = find_or_install_maturin(tmp, base_env)
            build_cmd = [
                maturin,
                "build",
                "--release",
                "--manifest-path",
                str(PYTHON_SDK_DIR / "Cargo.toml"),
                "--out",
                str(wheels_dir),
                "--locked",
            ]
            run(build_cmd, cwd=REPO_ROOT, env=base_env)
            wheels = sorted(wheels_dir.glob("hgvs_sh-*.whl"))
            if len(wheels) != 1:
                sys.exit(f"Expected 1 built wheel, found {wheels}")
            wheel_path = wheels[0]
        elif not allow_missing:
            sys.exit(f"Missing {PYTHON_SDK_DIR / 'pyproject.toml'}")

        venv_dir = tmp / "clean-venv"
        run(["uv", "venv", "--python", "3.13", str(venv_dir)], env=base_env)
        venv_python = executable(venv_dir, "python")
        install_args = ["uv", "pip", "install", "--python", venv_python, "pytest", "mypy", "pyright", "polars", "pandas"]
        if wheel_path is not None:
            install_args.append(str(wheel_path))
        run(install_args, env=base_env)

        clean_dir = tmp / "workdir"
        clean_dir.mkdir()
        test_env = dict(base_env)
        test_env.pop("PYTHONPATH", None)
        test_env["HGVS_REPO_ROOT"] = str(REPO_ROOT)
        test_env["HGVS_WHEEL_PATH"] = str(wheel_path) if wheel_path else ""
        if not test_env.get("HGVS_TEST_BINARY"):
            cli_binary = Path(base_env["CARGO_TARGET_DIR"]) / "debug" / ("hgvs.exe" if os.name == "nt" else "hgvs")
            if not cli_binary.is_file():
                run(["cargo", "build", "--locked", "-p", "hgvs-cli", "--bin", "hgvs"], cwd=REPO_ROOT, env=base_env)
            test_env["HGVS_TEST_BINARY"] = str(cli_binary)
        # Isolate XDG homes so host config files never leak into tests.
        test_env["XDG_CONFIG_HOME"] = str(tmp / "xdg-config")
        test_env["XDG_STATE_HOME"] = str(tmp / "xdg-state")
        test_env.pop("HGVS_URL", None)
        test_env.pop("HGVS_ALLOW_INSECURE_HTTP", None)
        test_env.pop("HGVS_API_KEY", None)
        test_env.pop("HGVS_CONFIG", None)
        test_env.pop("HGVS_PROFILE", None)
        test_env.pop("HGVS_ASSEMBLY", None)
        test_env.pop("HGVS_FIELDS", None)
        test_env.pop("HGVS_BATCH_SIZE", None)
        test_env.pop("HGVS_PARALLEL", None)
        test_env.pop("HGVS_MAX_RETRIES", None)
        test_env.pop("HGVS_TIMEOUT_MS", None)

        sys.path.insert(0, str(REPO_ROOT / "sdk"))
        from checks import Checks
        from check_connect import check_connect, CONSOLE
        checks = Checks()
        checks.run("connect", check_connect, [venv_python, "-c", """
import hgvs_sh, signal
signal.signal(signal.SIGINT, signal.default_int_handler)
with hgvs_sh.Client() as client:
    print("ready", flush=True)
    try:
        client.parse("x")
    except KeyboardInterrupt:
        print("interrupted")
"""], cwd=clean_dir, env=test_env)

        # Only this test process and its sender may receive the large-table Ctrl+C.
        checks.run("pytest", subprocess.run, [venv_python, "-m", "pytest", "-v", *(str(p) for p in test_files())],
                       cwd=clean_dir, env=test_env, check=True, stdout=sys.stdout, stderr=sys.stderr, **CONSOLE)

        migrate_check_file, migrate_blocks = extract_migrate_guide_examples(clean_dir)
        checks.run("migration guide", run_migrate_guide_examples, venv_python, clean_dir, migrate_blocks, test_env)

        readme_check_file = extract_readme_examples(clean_dir)
        examples = [str(EXAMPLES_DIR / "typed_examples.py"), str(readme_check_file), str(migrate_check_file)]
        checks.run(
            "mypy", run, [executable(venv_dir, "mypy"), "--strict", "--no-namespace-packages", *examples],
            cwd=clean_dir,
            env=test_env,
        )
        # Check the same examples with pyright as well as mypy.
        checks.run("pyright", run, [executable(venv_dir, "pyright"), "--pythonpath", venv_python, *examples], cwd=clean_dir, env=test_env)
        checks.finish()


if __name__ == "__main__":
    main()
