"""Exercise the PowerShell guide, Windows file permissions and a real console."""

import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def check_install(release, version):
    sys.path.insert(0, str(ROOT / "sdk/python/tests"))
    from server import LoopbackServer

    with TemporaryDirectory(prefix="hgvs Größe ") as raw:
        work = Path(raw)
        archive = f"hgvs-{version}-windows-x86_64.zip"
        guide = (ROOT / "docs/guides/command.md").read_text(encoding="utf-8")
        lines = [line.strip() for line in guide.split("### Windows x64\n")[1].split("\n## ")[0].splitlines()
                 if line.startswith("    ")]
        assert len(lines) == 3 and archive in lines[0]
        shutil.copy(ROOT / "install.ps1", work)
        shutil.copy(release / archive, work)
        sums = work / "SHA256SUMS"
        good = (release / sums.name).read_text()
        binary = work / "bin/hgvs.exe"
        binary.parent.mkdir()
        binary.write_bytes(b"previous install")
        for wrong in ("", good * 2, f"{'0' * 64}  {archive}\n"):
            sums.write_text(wrong)
            refused = subprocess.run(lines[0].split(), cwd=work, capture_output=True)
            assert refused.returncode and b"SHA-256" in refused.stderr, refused
            assert binary.read_bytes() == b"previous install"
        sums.write_text(good)
        start = time.monotonic()
        result = subprocess.check_output(["pwsh", "-NoProfile", "-Command", "\n".join(lines)], cwd=work, text=True)
        elapsed = time.monotonic() - start
        assert result.splitlines()[-1] == f"hgvs {version}", result
        with zipfile.ZipFile(work / archive) as packed:
            assert binary.read_bytes() == packed.read("hgvs.exe")
        assert list(binary.parent.iterdir()) == [binary]
        with LoopbackServer() as server:
            answer = subprocess.check_output([binary, "--url", server.url, "parse", "NP_004324.2:p.(V600E)"])
            assert b"NP_004324.2:p.(Val600Glu)" in answer and len(server.calls) == 1, answer
        binary.unlink()
        binary.parent.rmdir()
        return {"install_ms": round(elapsed * 1000), "version": version}


def check_console(binary):
    # Read the screen buffer itself, with a legacy output code page and non-default colors.
    script = r"""
$ErrorActionPreference = 'Stop'
$screen = $Host.UI.RawUI
$screen.ForegroundColor = 'Yellow'
$screen.BackgroundColor = 'DarkBlue'
[Console]::OutputEncoding = [Text.Encoding]::GetEncoding(437)
$width = $screen.BufferSize.Width
$line = $screen.CursorPosition.Y
$word = 'Größe-Ω'
& $env:HGVS_TEST_BINARY --config $word config path
$rect = [Management.Automation.Host.Rectangle]::new(0,$line,($width-1),$line)
$cells = $screen.GetBufferContents($rect)
for ($i=0; $i -lt $word.Length; $i++) {
    $cell = $cells[0,$i]
    if ($cell.Character -cne $word[$i] -or $cell.ForegroundColor -ne 'Yellow' -or $cell.BackgroundColor -ne 'DarkBlue') { exit 1 }
}
if ($screen.CursorPosition.Y -ne ($line+1) -or $screen.BufferSize.Width -ne $width) { exit 2 }
"""
    subprocess.run(["pwsh", "-NoProfile", "-Command", script], creationflags=subprocess.CREATE_NEW_CONSOLE,
                   env=dict(os.environ, HGVS_TEST_BINARY=str(binary)), timeout=30, check=True)


def check_refusal(binary):
    with socket.socket() as reserved:
        reserved.bind(("127.0.0.1", 0))
        host = "127.0.0.1:" + str(reserved.getsockname()[1])
    for args in ([], ["--timeout", "2000"]):
        start = time.monotonic()
        result = subprocess.run([binary, "--url", "http://" + host, *args, "info"],
                                capture_output=True, text=True, timeout=35)
        print(f"Closed port {args or 'default'} in {time.monotonic() - start:.3f}s: {result.stderr.strip()}")
        assert result.returncode == 4 and not result.stdout and host in result.stderr
        assert "connect" in result.stderr or (args and "timed out" in result.stderr)


def check_share(binary):
    share = Path(os.environ["HGVS_TEST_SHARE"])
    local = Path("C:/").joinpath(*share.parts[1:])
    source = local / "Größe 日本.vcf"
    data = (b"##fileformat=VCFv4.2\r\n##reference=GRCh38\r\n"
            b"#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\r\n"
            b"chr7\t100000001\t.\tA\tT\t.\tPASS\t.\r\n")
    source.write_bytes(data)
    remote = share / source.name
    extended = Path(r"\\?\UNC" + str(remote)[1:])
    link = local / "other.vcf"
    link.hardlink_to(source)
    command = [binary, "vcf", "--no-lookup", "--out-format", "vcf"]
    expected = data.replace(b"\r\n", b"\n")
    (local / "pipe").mkdir()
    for path in (remote, extended):
        out = share / "pipe/saved.vcf"
        out.write_bytes(b"replace this")
        subprocess.run([*command, path, "-o", out], check=True, timeout=15)
        assert (local / "pipe" / out.name).read_bytes() == expected
        for alias in (source, link, share / link.name, remote.with_suffix(".VCF")):
            result = subprocess.run([*command, path, "-o", alias], capture_output=True, timeout=15)
            assert result.returncode and b"overwrite" in result.stderr, result
            assert source.read_bytes() == alias.read_bytes() == data
    assert remote.read_bytes() == data


def check_files(binary):
    with TemporaryDirectory(prefix="hgvs 日本 ") as raw:
        work = Path(raw)
        env = dict(os.environ, APPDATA=raw, LOCALAPPDATA=raw)
        for key in ("XDG_CONFIG_HOME", "XDG_STATE_HOME", "HGVS_CONFIG"):
            env.pop(key, None)
        config = work / "hgvs/config.toml"
        installed = subprocess.check_output([binary, "config", "init"], env=env)
        assert Path(installed.decode().strip()) == config
        original = config.read_bytes()
        assert original.startswith(b"# hgvs configuration file\n")
        subprocess.run([binary, "shell", "--save-history", "--force-interactive"], input=b":show\n:quit\n",
                       cwd=work, env=env, check=True)
        for file in (config, work / "hgvs/history"):
            assert file.stat().st_size
            subprocess.run(["pwsh", "-NoProfile", "-Command", """
$ErrorActionPreference = 'Stop'
$acl = Get-Acl -LiteralPath $env:CHECK_FILE
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
$rules = $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
if (!$acl.AreAccessRulesProtected -or $rules.Count -ne 1 -or $rules[0].IdentityReference -ne $sid) { exit 1 }
"""], env=dict(env, CHECK_FILE=str(file)), check=True)
        # A second session must append without needing PowerShell again.
        history = work / "hgvs/history"
        previous = history.read_bytes()
        outside = work / "other profile"
        outside.mkdir()
        for profile, warnings in [(work, 0), (outside, 1)]:
            again = subprocess.run([binary, "shell", "--save-history", "--force-interactive"],
                                   input=b":assembly GRCh37\n:show\n:quit\n", capture_output=True,
                                   env=dict(env, SYSTEMROOT=raw, USERPROFILE=str(profile)), check=True)
            previous += b":assembly GRCh37\n:show\n"
            assert history.read_bytes() == previous
            assert again.stderr.count(b"Others may be able to read") == warnings, again.stderr
        refused = [r"\\.\pipe\hgvs", r"\\.\C:\hgvs", r"\\localhost\PiPe\hgvs",
                   r"\\?\UNC\localhost\PIPE\hgvs", "//localhost/pipe/hgvs",
                   r"\\localhost\C$\nul.txt", r"\\localhost\C$\case.vcf:stream",
                   "con", "com1.txt", "nul", "case.vcf:stream"]
        for path, why in [(work.anchor, b"directory"), *((p, b"Windows") for p in refused)]:
            for extra in ([], ["-o", str(config)]):
                run = subprocess.run([binary, "vcf", path, *extra], env=env, capture_output=True, timeout=10)
                assert run.returncode and why in run.stderr and not run.stdout, run
                assert config.read_bytes() == original


if __name__ == "__main__":
    command = Path(sys.argv[1]).resolve(strict=True)
    failures = []
    for check in (check_share, check_files, check_console, check_refusal):
        try:
            check(command)
        except Exception as error:
            failures.append(error)
    if failures:
        raise ExceptionGroup("Windows checks failed", failures)
    print("Windows paths, private settings, history and console passed.")
