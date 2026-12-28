#!/usr/bin/env python3
"""Make a folder that hands out every part of hgvs.sh on your own network, with a page that says how to install each.

    python3 release/own_copy.py PIECES --platform PLATFORM... --address https://files.example.org/hgvs --out FOLDER

PIECES is the folder with everything that release/build.py and release/build_packages.py made. Any web server can hand
out FOLDER at that address. Nothing here uploads anything. docs/own-copy.md has all the steps. Run with Python 3.11+.
"""

from __future__ import annotations

import argparse
from datetime import date
import html
import os
from pathlib import Path
import re
import shutil
import sys
import tarfile

if sys.version_info < (3, 11):
    os.execvp("python3.13", ["python3.13", *sys.argv])

from build import read_records, workspace_version
from build_packages import SYSTEMS, WHEEL_TAGS

VARIANT = "NM_004333.6:c.1799T>A"
VCF = r"##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr7\t140753336\t.\tA\tT\t.\tPASS\t.\n"

STYLE = """
body { font: 16px/1.5 system-ui, sans-serif; max-width: 52rem; margin: 2rem auto; padding: 0 1rem; color: #1b1f24; background: #fff }
pre { padding: .7rem .9rem; background: #f0f3f6; border-radius: 6px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: all }
h2 { margin-top: 2.2rem } p { margin-bottom: .3rem } code, pre { font: 14px/1.5 ui-monospace, monospace }
@media (prefers-color-scheme: dark) { body { color: #e6e9ec; background: #14171a } pre { background: #23282d } a { color: #7db7ff } }
"""


def address(text: str) -> str:
    """An address goes into lines that people paste into a shell, so nothing in it may mean something there."""
    if not re.fullmatch(r"https?://[A-Za-z0-9.-]+(:[0-9]+)?(/[A-Za-z0-9._~/-]*)?", text):
        raise argparse.ArgumentTypeError(f"not a plain http:// or https:// address: {text}")
    return text.rstrip("/")


def page(url: str, service: str | None, version: str, commit: str, platforms: list[str], files: dict[str, str]) -> str:
    plain = url.startswith("http://")
    host = url.split("/")[2]
    crate = f"hgvs-sh-{version}"
    node = f"{crate}.tgz"

    def line(name: str, text: str) -> str:
        return f'<pre id="{name}">{html.escape(text, quote=False)}</pre>\n'

    def part(name: str, title: str, before: str, install: str, try_it: str, remove: str, after: str = "", more: str = "") -> str:
        return (f"<h2>{title}</h2>\n<p>{before}</p>\n" + line(f"{name}-install", install) + (f"<p>{after}</p>\n" if after else "")
                + "<p>Try it:</p>\n" + line(f"{name}-try", try_it) + more + "<p>Remove it:</p>\n" + line(f"{name}-remove", remove))

    setting = ""
    if service:
        allow = service.startswith("http://")
        in_r = f'Sys.setenv(HGVS_URL = "{service}"' + (', HGVS_ALLOW_INSECURE_HTTP = "true")' if allow else ")")
        setting = ("<h2>First: which service to ask</h2>\n<p>Every part asks the service that this line names. Run it in your terminal, "
                   "and put it into <code>~/.zshrc</code> on a Mac or <code>~/.bashrc</code> on Linux to keep it.</p>\n"
                   + line("service", f"export HGVS_URL={service}" + (" HGVS_ALLOW_INSECURE_HTTP=true" if allow else ""))
                   + "<p>RStudio and R's own window on a Mac don't read those files. There, run this in R:</p>\n" + line("service-r", in_r)
                   + ("<p>The address isn't encrypted, so others on this network can read which variants you look up.</p>\n" if allow else ""))
    rust = f"""fn main() -> Result<(), Box<dyn std::error::Error>> {{
    let client = hgvs_sh::ClientOptions::default().resolve_with_env()?.build_client()?;
    for name in client.annotate("{VARIANT}")?.result.names.iter().flatten() {{
        println!("{{}} {{:?}}", name.gene, name.protein.as_ref().and_then(|protein| protein.hgvs_p.as_deref()));
    }}
    Ok(())
}}"""
    parts = [
        part("command", "The command, with the terminal viewer", "On Linux or macOS. It becomes one file, <code>~/.local/bin/hgvs</code>.",
             f"curl -fsSL {url}/install.sh | HGVS_INSTALL_URL={url} sh" + (" -s -- --allow-insecure-http" if plain else ""),
             f"~/.local/bin/hgvs annotate '{VARIANT}'", "rm -f ~/.local/bin/hgvs",
             "If your terminal doesn't find <code>hgvs</code>, use the line that the installer printed.",
             more="<p>Open the viewer with a small VCF file. There, <code>l</code> looks its variant up, <code>?</code> lists the keys and <code>q</code> leaves:</p>\n"
                  + line("command-view", f"printf '{VCF}' > braf.vcf && ~/.local/bin/hgvs view braf.vcf")),
        part("python", "Python", "Needs Python 3.10 or later. The line makes an environment in this folder. If you have one that is active, begin at <code>pip</code>. "
             "Ubuntu and Debian need the system package <code>python3-venv</code> for it. The <code>python3</code> that comes with a Mac is too old: "
             "write another one that you have in its place, such as <code>python3.13</code>. If you tried the old one before, first delete the folder <code>hgvs-env</code>.",
             "python3 -m venv hgvs-env && . hgvs-env/bin/activate && pip install --force-reinstall --no-index "
             + (f"--trusted-host {host} " if plain else "") + f"--find-links {url}/ hgvs-sh",
             f"python -c 'import hgvs_sh as hgvs; print(hgvs.annotate(\"{VARIANT}\").names[0].protein.hgvs_p)'", "pip uninstall -y hgvs-sh",
             "In a new terminal, <code>. hgvs-env/bin/activate</code> makes the environment active again."),
        # From npm 12 on, npm refuses an address by default, but it takes a file.
        part("node", "Node.js", "Needs Node.js 22 or later. Run it in your project's folder, or in a new empty one. The package stays there as a file.",
             f"curl -fsSLO {url}/{node} && npm install ./{node}",
             "node --input-type=module -e 'import * as hgvs from \"hgvs-sh\"; "
             f"console.log((await hgvs.annotate(\"{VARIANT}\")).names[0].protein.hgvsP)'", f"npm uninstall hgvs-sh && rm {node}"),
        part("r", "R", "Needs R 4.2 or later and <a href=\"https://rustup.rs\">Rust</a> 1.95 or later. R builds the package, which takes a few minutes. Run it in R, and say yes if it asks for a personal library.",
             f'install.packages("{url}/hgvssh_{version}.tar.gz", repos = NULL)',
             f'hgvssh::hgvs_flatten(hgvssh::hgvs_annotate("{VARIANT}"))$hgvs_p', 'remove.packages("hgvssh")'),
        part("rust", "Rust", "Needs Rust 1.95 or later. Run it in the folder of a Cargo project, which <code>cargo new</code> makes. "
             f"The package's code goes into the folder <code>{crate}</code> there.",
             f"curl -fsSLO {url}/{crate}.crate && tar -xzmf {crate}.crate && cargo add --path {crate}",
             rust, f"cargo remove hgvs-sh && rm -r {crate} {crate}.crate", "Put what follows into <code>src/main.rs</code>, then <code>cargo run</code>."),
    ]
    # pip reads this list. It would take the Node package for one of its own if that had a link.
    names = "".join(f'<li><a href="{name}#sha256={digest}">{name}</a></li>\n' if name.endswith(".whl") else f"<li>{name}</li>\n"
                    for name, digest in files.items())
    return f"""<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Install hgvs.sh {version}</title>
<style>{STYLE}</style>
<h1>Install hgvs.sh</h1>
<p>Version {version}, commit <code>{commit}</code>, {date.today().isoformat()}, for {", ".join(platforms)}. For research only.</p>
<p><strong>To update a part, run its install line again.</strong> The version can stay the same while the commit above changes.</p>
{setting}{"".join(parts)}<h2>The files</h2>
<p><a href="SHA256SUMS">SHA256SUMS</a> has the checksum of each.</p>
<ul>
{names}</ul>
</html>
"""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("pieces", type=Path)
    parser.add_argument("--platform", action="append", required=True, choices=sorted(name for name in SYSTEMS if not name.startswith("windows")),
                        help="Give it once for each platform that the folder is for")
    parser.add_argument("--address", required=True, type=address, help="Where people will find the folder")
    parser.add_argument("--service", type=address, help="The service that the parts should ask")
    parser.add_argument("--out", required=True, type=Path, help="A new folder")
    args = parser.parse_args()
    if args.out.exists():
        sys.exit(f"{args.out} exists already. Name a new folder")

    version = workspace_version()
    commit, there = read_records(args.pieces)
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        sys.exit(f"The pieces were built from files that nobody committed: {commit}")
    node = f"hgvs-sh-{version}.tgz"
    wanted = ["install.sh", *(f"hgvs-{version}-{name}.tar.gz" for name in args.platform),
              *(f"hgvs_sh-{version}-cp310-abi3-{WHEEL_TAGS[name]}.whl" for name in args.platform),
              f"hgvs_sh-{version}-py3-none-any.whl", node, f"hgvssh_{version}.tar.gz", f"hgvs-sh-{version}.crate"]
    if missing := [name for name in wanted if name not in there]:
        sys.exit(f"Missing in {args.pieces}: {', '.join(missing)}")
    with tarfile.open(args.pieces / node) as packed:
        inside = packed.getnames()
    if missing := [SYSTEMS[name] for name in args.platform if f"package/native/{SYSTEMS[name]}.node" not in inside]:
        sys.exit(f"{node} was made without {', '.join(missing)}")

    files = {name: there[name] for name in wanted}
    args.out.mkdir(parents=True)
    for name in files:
        shutil.copyfile(args.pieces / name, args.out / name)
    (args.out / "SHA256SUMS").write_text("".join(f"{digest}  {name}\n" for name, digest in files.items()), encoding="utf-8")
    (args.out / "index.html").write_text(page(args.address, args.service, version, commit, args.platform, files), encoding="utf-8")
    print(f"Made {args.out} from {commit}. Hand it out at {args.address}/")


if __name__ == "__main__":
    main()
