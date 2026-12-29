"""Run job i with a counting service and inspect the outputs independently."""

import csv
import json
import os
from pathlib import Path
import subprocess
import threading
from copy import deepcopy
from xml.etree import ElementTree
from zipfile import ZipFile

from server import LoopbackServer, ScriptedReply

CASES = Path(__file__).resolve().parents[1] / "crates/hgvs-cli/tests/check_table"
FIRST = "NM_004333.6:c.1799T>A"
SECOND = "KRAS c.34G>A"
FIX = "NM_004333.6:c.1798_1799delinsAA"
SHEET = "xl/worksheets/sheet1.xml"


def workbook(path, tabs=False):
    rows = ""
    for n, (key, name) in enumerate([("ID", "Variant"), ("001", FIRST), ("002", SECOND)], 1):
        rows += (f'<row r="{n}"><c r="A{n}" s="0" t="inlineStr"><is><t>{key}</t></is></c>'
                 f'<c r="B{n}" t="inlineStr"><is><t>{name}</t></is></c></row>')
    if tabs:
        rows = rows.replace(FIRST, "chr7:g.140753336A>T").replace(SECOND, "chr7:g.140753337C>T")
    xml = ('<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
           f'<sheetData>{rows}</sheetData></worksheet>')
    with ZipFile(CASES / "everything.xlsx") as old, ZipFile(path, "w") as book:
        for part in old.namelist():
            data = old.read(part)
            if part.startswith("xl/worksheets/sheet") and part.endswith(".xml"):
                data = xml if part == SHEET else xml.replace(rows, "")
            if tabs:
                if part == "xl/workbook.xml":
                    data = data.replace(b"Read me &amp; more", b"hg38").replace(b"Table S2", b"hg19")
                if part == SHEET:
                    data = xml.replace("</sheetData>", rows[rows.rfind("<row "):].replace('3"', '4"') + "</sheetData>")
                if part == "xl/worksheets/sheet2.xml":
                    data = xml.replace("14075333", "14045313")
            book.writestr(part, data)


def saved(path):
    if path.suffix == ".jsonl":
        text = path.read_bytes()
        assert b'"extra":[1.00,null]' in text and b'\r\n' in text
        rows = [json.loads(line) for line in text.splitlines()]
        assert rows[1]["later"] is True
        return rows
    if path.suffix == ".xlsx":
        with ZipFile(path) as book, ZipFile(path.with_name("variants.xlsx")) as source:
            assert book.read("xl/styles.xml") == source.read("xl/styles.xml")
            root = ElementTree.fromstring(book.read(SHEET))
            assert root.find(".//{*}c[@r='A2']").attrib["s"] == "0"
        heads, *data = [{c.attrib["r"].rstrip("0123456789"): "".join(c.itertext()) for c in row.findall("{*}c")}
                        for row in root.iter("{http://schemas.openxmlformats.org/spreadsheetml/2006/main}row")]
        return [{key: row.get(col, "") for col, key in heads.items()} for row in data]
    with path.open(newline="") as handle:
        return list(csv.DictReader(handle, delimiter="," if path.suffix == ".csv" else "\t"))


def check_tables(binary, app, checks):
    records = json.loads((CASES / "replies.json").read_bytes())
    notes = json.loads((CASES.parents[3] / "conformance/notes/replies.json").read_bytes())
    formats = ("csv", "tsv", "jsonl", "xlsx")
    pipes = ("pipe",) if hasattr(os, "mkfifo") else ()

    def check(kind):
        folder = app / kind
        folder.mkdir()
        if kind == "tabs":
            workbook(folder / "tabs.xlsx", tabs=True)
        if kind == "pipe":
            os.mkfifo(folder / "source.tsv")
            os.link(folder / "source.tsv", folder / "link.tsv")
        infos = 0
        requests = []
        started = threading.Event()
        release = threading.Event()

        def reply(call):
            nonlocal infos
            if kind in formats:
                assert (folder / "planned").exists()
            if call.path == "/info":
                infos += 1
                info = deepcopy(records["info"])
                info["limits"]["max_batch_size"] = 100
                if kind.startswith("more") and infos > 1:
                    for build in info["assemblies"]:
                        build["releases"]["names"] = "fresh"
                    return ScriptedReply(200, info)
                if kind == "correct-build":
                    # Offer frequency lookups on both builds to exercise the second request.
                    info["assemblies"][1]["sources"].append("gnomad")
                    info["assemblies"][1]["releases"]["gnomad"] = "4.1 exomes"
                    info["assemblies"][1]["fields"] = info["assemblies"][0]["fields"]
                if kind in ("follow", "wrong-annotation", "correct-build"):
                    return ScriptedReply(200, info)
                for build in info["assemblies"]:
                    build["sources"] = ["names", "clinvar"]
                    build["releases"].pop("gnomad", None)
                    build["fields"] = [f for f in build["fields"] if not f.startswith("gnomad")]
                    if infos >= {"switch": 4, "release": 2, "correct-release": 2, "unstable": 4}.get(kind, 100):
                        build["releases"]["names"] = "fresh"
                return ScriptedReply(200, info)
            if call.path == "/annotate":
                batch = deepcopy(records["annotate"])
                rows = {r["input"]: r for r in batch["results"]}
                names = call.json_body["variants"]
                if kind == "correct-build" and call.json_body["assembly"] == "GRCh37":
                    batch["assembly"] = "GRCh37"
                    batch["results"] = [{"status": "error", "input": n,
                                         "error": {"code": "not_found", "message": "Unavailable"}} for n in names]
                else:
                    if kind == "wrong-annotation":
                        batch["assembly"] = "GRCh37"
                    batch["results"] = [rows[n] for n in names]
                return ScriptedReply(200, batch)
            assert call.path == "/search"
            requests.append(call.json_body)
            build = call.json_body.get("assembly", "GRCh38")
            names = call.json_body["variants"]
            if kind == "interrupt":
                started.set()
                assert release.wait(15)
                return ScriptedReply(raw_http=b"", close_connection=True)
            if kind == "outage" and len(requests) == 2:
                return ScriptedReply(raw_http=b"", close_connection=True)
            batch = deepcopy(records["search" if build == "GRCh38" else "on_grch37"])
            rows = {r["input"]: r for r in batch["results"]}
            if kind == "mixed" or (kind == "correct-build" and len(requests) > 1):
                # Another recording, which can be from older data. The data doesn't change here.
                row = deepcopy(notes["search"][build]["results"][2])
                row.pop("same_number_on_other_build", None)
                batch["results"] = [{**row, "input": names[0]}]
            elif kind == "batch" or (kind == "row-error" and len(requests) == 2):
                code = "not_found" if kind == "batch" else "service_unavailable"
                batch["results"] = [{"status": "error", "input": n,
                                     "error": {"code": code, "message": "Unavailable"}} for n in names]
            else:
                batch["results"] = [rows[n] for n in names]
            if kind == "wrong-search":
                batch["assembly"] = "GRCh37"
            changed = kind.startswith("more") or kind in ("release", "correct-release")
            if (changed and len(requests) > 1) or kind == "unstable" or (kind == "switch" and infos == 4):
                batch["releases"]["names"] = "fresh"
            return ScriptedReply(200, batch)

        with LoopbackServer(handler=reply) as server:
            env = dict(os.environ, HGVS_URL=server.url, HGVS_MAX_RETRIES="0", HGVS_PARALLEL="1")
            if kind in ("release", "unstable", "outage", "row-error"):
                env["HGVS_BATCH_SIZE"] = "1"
            if kind in ("configured", "tabs"):
                env["HGVS_ASSEMBLY"] = "GRCh37"
            command = [binary, "table-" + kind]
            if kind == "pipe":
                with subprocess.Popen(command, cwd=folder, env=env) as child:
                    with (folder / "source.tsv").open("w") as pipe:
                        pipe.write(f"Variant\n{FIRST}\n")
                    assert child.wait(timeout=15) == 0
                assert (folder / "source.tsv").is_fifo() and (folder / "link.tsv").is_fifo()
            elif kind == "interrupt":
                with subprocess.Popen(command, cwd=folder, env=env, stdin=subprocess.PIPE) as child:
                    try:
                        assert started.wait(15)
                        child.communicate(input=b"x", timeout=2)
                        assert child.returncode == 0
                    finally:
                        release.set()
            else:
                subprocess.run(command, cwd=folder, env=env, check=True, timeout=40)
            if kind == "correct-build":
                assert requests[1:] == [{"assembly": "GRCh37", "variants": [name]} for name in (
                    "NC_000017.10:g.7577538C>T", "GRCh37-17-7577538-C-T")]
                assert saved(folder / "corrected.tsv")[0]["hgvs_data"].startswith("GRCh37,")
                posts = [c.json_body for c in server.calls if c.path == "/annotate"]
                assert [(p["assembly"], p["variants"]) for p in posts] == [
                    ("GRCh38", ["NC_000007.14:g.140753336A>T", "NC_000012.12:g.25245351C>T"]),
                    ("GRCh37", ["NC_000017.10:g.7577538C>T"])]
            if kind.startswith("more"):
                assert [c.path for c in server.calls] == (
                    ["/info", "/search", "/search"] if kind == "more" else ["/info", "/search"])
                assert [r["variants"] for r in requests] == ([[FIRST], [FIX]] if kind == "more" else [[FIRST]])
            if kind == "labels":
                row = saved(folder / "duplicate.csv")[0]
                assert (row["hgvs_g"], row.get("hgvs_g_2")) == ("001", "NC_000007.14:g.140753336A>T")
                assert requests == [{"variants": [FIRST]}, {"assembly": "GRCh37", "variants": [FIRST]}]
            if kind in ("offline", "tabs"):
                assert not server.calls
            if kind in formats:
                assert [c.json_body if c.body else None for c in server.calls] == [
                    None, {"variants": [FIRST, SECOND]}, {"variants": [FIX]}]
            if kind == "follow":
                assert [c.path for c in server.calls] == ["/info", "/search", "/annotate"]
                assert requests == [{"variants": [FIRST, SECOND]}]
                assert server.calls[-1].json_body["variants"] == [
                    "NC_000007.14:g.140753336A>T", "NC_000012.12:g.25245351C>T"]
            if kind == "correct-release":
                assert [r["variants"] for r in requests] == [[FIRST, SECOND], [FIX], [FIX, SECOND]]
            if kind == "mixed":
                assert requests == [{"assembly": b, "variants": [f"{b}-17-7577538-C-T"]}
                                    for b in ("GRCh38", "GRCh37")]
                assert [r["hgvs_g"] for r in saved(folder / "mixed.csv")] == [
                    f"NC_000017.{version}:g.7577538C>T" for version in (10, 11, 10)]
            if kind == "switch":
                assert requests == [{"variants": [FIRST, SECOND]}] + [
                    {"assembly": "GRCh37", "variants": [FIRST, SECOND]}] * 3
            if kind in ("outage", "row-error"):
                assert [r["variants"] for r in requests] == [[FIRST], [SECOND], [SECOND]]
            if kind == "release":
                assert [r["variants"] for r in requests] == [[FIRST], [SECOND]] * 2
            if kind == "batch":
                assert [len(r["variants"]) for r in requests] == [100, 21]
                assert sum((r["variants"] for r in requests), []) == [
                    f"NM_004333.6:c.{i}T>A" for i in range(1, 122)]
        if kind not in formats:
            return
        for output, name in [("checked", FIRST), ("fixed", FIX)]:
            rows = saved(folder / f"{output}.{kind}")
            assert [(r["ID"], r["Variant"]) for r in rows] == [("001", FIRST), ("002", SECOND)]
            assert rows[0]["hgvs_read_as"] == name, rows
            assert rows[1]["hgvs_g"] == "NC_000012.12:g.25245351C>T"

    for kind in (*formats, *pipes, "tabs", "correct-build", "conflict", "labels", "more", "more-token", "more-client",
                 "io", "wrong-search", "wrong-annotation", "offline", "follow", "mixed", "configured", "switch", "stamp", "correct-release", "release", "unstable",
                 "outage", "row-error", "batch", "interrupt", "write"):
        checks.run(f"table-{kind}", check, kind)
