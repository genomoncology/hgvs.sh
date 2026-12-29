"""In-process HTTP/1.1 loopback test server backed by conformance/ fixtures."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import threading
from typing import Any


def repo_root() -> Path:
    env_root = os.environ.get("HGVS_REPO_ROOT")
    if env_root:
        return Path(env_root)
    return Path(__file__).resolve().parents[3]


def load_conformance(rel_path: str) -> dict[str, Any]:
    path = repo_root() / "conformance" / rel_path
    return json.loads(path.read_text(encoding="utf-8"))  # type: ignore[no-any-return]


SAMPLE_INFO: dict[str, Any] = load_conformance("info/two-builds.json")

SAMPLE_NORMALIZE_3PRIME = load_conformance("normalize/shift-3prime.json")
SAMPLE_NORMALIZE_5PRIME = {
    **SAMPLE_NORMALIZE_3PRIME,
    "hgvs_g": "NC_000001.11:g.12722683_12722684del",
    "shift": "5prime",
    "moved_by": -5,
}


@dataclass
class RecordedCall:
    method: str
    path: str
    headers: dict[str, str]
    body: bytes
    client_port: int

    @property
    def json_body(self) -> Any:
        return json.loads(self.body.decode("utf-8"))


@dataclass
class ScriptedReply:
    status: int = 200
    body: dict[str, Any] | str | bytes = field(default_factory=dict)
    headers: dict[str, str] = field(default_factory=dict)
    raw_http: bytes | None = None
    on_request: Callable[[RecordedCall], None] | None = None
    close_connection: bool = False


HandlerFn = Callable[[RecordedCall], ScriptedReply]


class _ReusableThreadingServer(ThreadingHTTPServer):
    request_queue_size = 128
    allow_reuse_address = True
    daemon_threads = True


class LoopbackServer:
    """Ephemeral IPv4 loopback HTTP/1.1 server with keep-alive and call recording."""

    def __init__(
        self,
        *,
        replies: list[ScriptedReply] | None = None,
        handler: HandlerFn | None = None,
    ) -> None:
        self._lock = threading.Lock()
        self._replies = list(replies) if replies is not None else None
        self._handler = handler
        self.calls: list[RecordedCall] = []
        self._server = _ReusableThreadingServer(("127.0.0.1", 0), self._make_handler())
        host, port = self._server.server_address[:2]
        self.url = f"http://{host}:{port}"
        self._thread = threading.Thread(
            target=self._server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True
        )

    def _make_handler(self) -> type[BaseHTTPRequestHandler]:
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: object) -> None:  # noqa: A002
                return

            def do_GET(self) -> None:  # noqa: N802
                self._handle("GET")

            def do_POST(self) -> None:  # noqa: N802
                self._handle("POST")

            def _handle(self, method: str) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                body = self.rfile.read(length) if length > 0 else b""
                call = RecordedCall(
                    method=method,
                    path=self.path,
                    headers={k.lower(): v for k, v in self.headers.items()},
                    body=body,
                    client_port=self.client_address[1],
                )
                reply = outer._next_reply(call)
                if reply.on_request is not None:
                    reply.on_request(call)
                if reply.raw_http is not None:
                    try:
                        self.wfile.write(reply.raw_http)
                        self.wfile.flush()
                    except OSError:
                        pass
                    self.close_connection = True
                    return
                if isinstance(reply.body, bytes):
                    payload = reply.body
                elif isinstance(reply.body, str):
                    payload = reply.body.encode("utf-8")
                else:
                    payload = json.dumps(reply.body).encode("utf-8")
                self.send_response(reply.status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                if reply.close_connection:
                    self.send_header("Connection", "close")
                    self.close_connection = True
                for name, value in reply.headers.items():
                    self.send_header(name, value)
                self.end_headers()
                try:
                    self.wfile.write(payload)
                    self.wfile.flush()
                except OSError:
                    self.close_connection = True

        return Handler

    def _next_reply(self, call: RecordedCall) -> ScriptedReply:
        with self._lock:
            self.calls.append(call)
            if self._replies is not None:
                if self._replies:
                    return self._replies.pop(0)
                return ScriptedReply(
                    status=500,
                    body={"error": {"code": "internal_error", "message": "Unexpected request"}},
                )
        if self._handler is not None:
            return self._handler(call)
        return conformance_handler(call)

    def __enter__(self) -> LoopbackServer:
        self._thread.start()
        return self

    def __exit__(self, *_: object) -> None:
        self._server.shutdown()
        self._server.server_close()
        self._thread.join(timeout=5.0)


# A service refuses an empty name in its place.
EMPTY_NAME = {
    "input": "", "status": "error", "error": {"code": "invalid_input", "message": "Check the HGVS syntax."}
}


def batch_reply(rows: list[dict[str, Any]]) -> ScriptedReply:
    envelope: dict[str, Any] = {"results": []}
    for row in rows:
        item = dict(row) if row["input"] else dict(EMPTY_NAME)
        for key in ("assembly", "canonical_set", "releases"):
            if key in item:
                envelope[key] = item.pop(key)
        envelope["results"].append(item)
    return ScriptedReply(200, envelope)


def recorded_search(payload: dict[str, Any]) -> ScriptedReply:
    """What a real service answered to the same search."""
    recorded = load_conformance("search/replies.json")[payload["assembly"]]
    if "variants" in payload:
        reply = recorded["paper"]["reply"]
        rows = {row["input"]: row for row in reply["results"]}
        for name in payload["variants"]:
            rows.setdefault(name, {**reply["results"][0], "input": name})
        return ScriptedReply(200, {**reply, "results": [rows[name] for name in payload["variants"]]})
    one = recorded["single"].get(payload["variant"])
    if one is None:
        reply = recorded["single"]["BRAF V600E"]["reply"]
        return ScriptedReply(200, {**reply, "input": payload["variant"]})
    return ScriptedReply(one["http_status"], one["reply"])


def recorded_gene(path: str) -> ScriptedReply:
    """What a real service answered to the same address. The pages were asked for by the typed name."""
    replies = load_conformance("gene/replies.json")["replies"]
    one = replies.get(path.replace("/gene/H4C16/", "/gene/H4-16/"), replies["/no-such-address"])
    return ScriptedReply(one["http_status"], one["reply"])


def conformance_handler(call: RecordedCall) -> ScriptedReply:
    """Serve standard conformance/ responses for single and batch requests."""
    if call.method == "GET" and call.path == "/info":
        return ScriptedReply(200, SAMPLE_INFO)
    if call.method == "GET":
        return recorded_gene(call.path)

    payload = {"assembly": "GRCh38", **call.json_body}
    if call.path == "/parse":
        genomic = load_conformance("parse/genomic.json")
        protein = load_conformance("parse/protein.json")

        def one_parse(v: str) -> tuple[int, dict[str, Any]]:
            if v == genomic["input"]:
                return 200, genomic
            if v == protein["input"]:
                return 200, protein
            if v == "not-hgvs":
                return 422, {
                    "status": "error",
                    "error": {
                        "code": "invalid_input",
                        "message": "Check the HGVS syntax.",
                        "details": {
                            "parser_code": "hgvs.molecule.invalid",
                            "span": {"end": 1, "start": 0},
                        },
                        "request_id": "req-parse-bad",
                    },
                }
            res = dict(genomic)
            res["input"] = v
            res["hgvs"] = v
            return 200, res

        if "variants" in payload:
            return batch_reply([
                {**one_parse(v)[1], "input": v} for v in payload["variants"]
            ])
        status, body = one_parse(payload["variant"])
        return ScriptedReply(status, body)

    if call.path == "/search":
        return recorded_search(payload)

    if call.path == "/validate":
        mismatch = load_conformance("validate/mismatch.json")

        def one_val(v: str) -> dict[str, Any]:
            assembly, check_ref = payload["assembly"], payload["check_ref"]
            if v == mismatch["input"] and check_ref:
                res = dict(mismatch)
                res["assembly"] = assembly
                res["status"] = "ok"
                return res
            if v == "not-hgvs":
                return {
                    "status": "ok",
                    "input": v,
                    "assembly": assembly,
                    "valid": False,
                    "syntax_ok": False,
                    "reference_ok": None,
                    "issues": [{"code": "invalid_input", "message": "Invalid syntax"}],
                }
            return {
                "status": "ok",
                "input": v,
                "assembly": assembly,
                "valid": True,
                "syntax_ok": True,
                "reference_ok": True if check_ref else None,
                "issues": [],
            }

        if "variants" in payload:
            return batch_reply([one_val(v) for v in payload["variants"]])
        return ScriptedReply(200, one_val(payload["variant"]))

    fixture = {
        "/transcripts": "transcripts/overlap.json",
        "/map/g-to-c": "map/to-transcript.json",
        "/map/c-to-g": "map/to-genome.json",
        "/map/c-to-p": "map/protein.json",
    }.get(call.path)
    if fixture or call.path == "/normalize":
        if fixture:
            template = load_conformance(fixture)
        else:
            template = SAMPLE_NORMALIZE_5PRIME if payload["shift"] == "5prime" else SAMPLE_NORMALIZE_3PRIME
        if payload.get("transcript"):
            template["transcript"] = payload["transcript"]
            template["hgvs_c"] = f"{payload['transcript']}:c.1799T>A"
        if payload.get("in_par"):
            template["allele_key"]["chrom"] = payload["in_par"]
        special = {}
        if call.path == "/map/c-to-p":
            for name in ("unknown", "splice-site", "absent"):
                row = load_conformance(f"map/protein-{name}.json")
                special[row["input"]] = row
            change = "Val600Glu" if payload["three_letter"] else "V600E"
            if payload["predicted"]:
                change = f"({change})"
            template["protein"]["hgvs_p"] = f"NP_004324.2:p.{change}"

        def one(v: str) -> dict[str, Any]:
            return dict(special.get(v, template), input=v, assembly=payload["assembly"])

        if "variants" in payload:
            return batch_reply([one(v) for v in payload["variants"]])
        return ScriptedReply(200, one(payload["variant"]))

    if call.path == "/annotate":
        # What a real service gave to one variant without fields, and to the first line of that.
        recorded = load_conformance("summary/replies.json")
        known = recorded["answers"].get(payload.get("variant"))
        if known and payload["assembly"] == "GRCh38" and "fields" not in payload and payload.get("transcripts") != "all":
            return ScriptedReply(200, known["reply"])
        counts = recorded["opened"]["frequency"]
        if payload.get("variant") == counts["input"] and payload.get("fields") == ["gnomad"]:
            return ScriptedReply(200, counts)

        # One variant can come without them. Then an older service gives these two.
        fields: list[str] = payload.get("fields", ["names", "clinvar"])

        def wants(path: str) -> bool:
            return any(
                f == path or path.startswith(f + ".") or f.startswith(path + ".")
                for f in fields
            )

        want_names = wants("names")
        want_catalog = wants("names.catalog")
        want_strand = wants("names.strand")
        want_label = wants("names.label")
        want_protein = wants("names.protein")
        want_hgvs_p = wants("names.protein.hgvs_p")
        want_location = wants("names.location")
        want_loc_region = wants("names.location.region")
        want_loc_number = wants("names.location.number")
        want_loc_total = wants("names.location.total")
        want_clinvar = wants("clinvar")
        want_classes = wants("clinvar.records.classifications")
        want_review = wants("clinvar.records.classifications.review_status")

        def build_row(v: str) -> dict[str, Any]:
            is_braf = v in ("chr7|140753336|A|T", "NM_004333.6:c.1799T>A")
            row: dict[str, Any] = {
                "status": "ok",
                "input": v,
                "hgvs_g": "NC_000007.14:g.140753336A>T",
            }
            if want_names:
                name_obj: dict[str, Any] = {
                    "transcript": "NM_004333.6" if is_braf else "NM_999999999.1",
                    "gene": "BRAF" if is_braf else "SYNGENE",
                    "canonical": True,
                    "hgvs_c": "NM_004333.6:c.1799T>A" if is_braf else "NM_999999999.1:c.4G>A",
                }
                if want_catalog:
                    name_obj["catalog"] = "refseq"
                if want_strand:
                    name_obj["strand"] = "-" if is_braf else "+"
                if want_label:
                    name_obj["label"] = "mane_select"
                if is_braf and wants("names.mane_ensembl"):
                    name_obj["mane_ensembl"] = "ENST00000646891.2"
                if want_protein:
                    prot_obj: dict[str, Any] = {"prediction": "known"}
                    if want_hgvs_p:
                        prot_obj["hgvs_p"] = (
                            "NP_004324.2:p.(Val600Glu)"
                            if is_braf
                            else "NP_999999999.1:p.(Ala2Thr)"
                        )
                    name_obj["protein"] = prot_obj
                if want_location:
                    loc_obj: dict[str, Any] = {}
                    if want_loc_region:
                        loc_obj["region"] = "exon"
                    if want_loc_number:
                        loc_obj["number"] = 15 if is_braf else 1
                    if want_loc_total:
                        loc_obj["total"] = 18 if is_braf else 1
                    name_obj["location"] = loc_obj
                row["names"] = [name_obj]
                row["names_available"] = 17 if is_braf else 1
            if want_clinvar:
                rec: dict[str, Any] = {"variant_id": 13961 if is_braf else 900000001}
                if want_classes:
                    if is_braf:
                        entry: dict[str, Any] = {
                            "kind": "germline",
                            "text": "Conflicting classifications of pathogenicity",
                        }
                        if want_review:
                            entry["review_status"] = (
                                "criteria provided, conflicting classifications"
                            )
                        rec["classifications"] = [entry]
                    else:
                        c1: dict[str, Any] = {"kind": "germline", "text": "Pathogenic"}
                        c2: dict[str, Any] = {"kind": "germline", "text": None}
                        rec["classifications"] = [c1, c2]
                row["clinvar"] = {"records": [rec]}
            return row

        def build_releases(is_braf: bool) -> dict[str, str]:
            rel: dict[str, str] = {}
            if want_names:
                rel["names"] = "2026-12-23" if is_braf else "synthetic"
            if want_clinvar:
                rel["clinvar"] = "2026_May" if is_braf else "synthetic"
            return rel

        if "variants" in payload:
            variants = payload["variants"]
            is_braf_batch = any(
                v in ("chr7|140753336|A|T", "NM_004333.6:c.1799T>A") for v in variants
            )
            env_body: dict[str, Any] = {
                "assembly": payload["assembly"],
                "releases": build_releases(is_braf_batch),
                "results": [build_row(v) if v else EMPTY_NAME for v in variants],
            }
            if want_names:
                env_body["canonical_set"] = "mane"
            return ScriptedReply(200, env_body)

        v = payload["variant"]
        if v == "NM_999999999.1:c.4G>A" and set(fields) == {"names", "clinvar"} and payload["assembly"] == "GRCh38":
            return ScriptedReply(200, load_conformance("first-lookup/response.json"))
        is_braf = v in ("chr7|140753336|A|T", "NM_004333.6:c.1799T>A")
        single = build_row(v)
        single["assembly"] = payload["assembly"]
        if want_names:
            single["canonical_set"] = "mane"
        single["releases"] = build_releases(is_braf)
        return ScriptedReply(200, single)

    return ScriptedReply(404, {"error": {"code": "not_found", "message": "Unknown route"}})


FILES = repo_root() / "conformance/files"

SERVICE = json.loads((FILES / "service.json").read_bytes())


def replies(path, transcripts=None, *, damaged=False):
    data = json.loads(path.read_bytes())

    spec = SERVICE["vcf"]

    def serve(call):
        if (call.method, call.path) == ("GET", "/info"):
            return ScriptedReply(200, json.loads((FILES / spec["info"]).read_bytes()))
        assert (call.method, call.path) == (spec["method"], spec["path"])
        body = call.json_body
        assert body["assembly"] == spec["assembly"]
        assert body["transcripts"] == (transcripts or spec["transcripts"])
        releases = spec["releases"].copy()
        for key, version in spec["whenRequested"].items():
            if any(f.startswith(key) for f in body["fields"]):
                releases[key] = version
        results = []
        for name in body["variants"]:
            if damaged and "|100000002|" in name:
                results.append(None)
                continue
            row = dict(data[name.removesuffix(spec["optionalSuffix"])], input=name)
            for key in spec["whenRequested"].keys() - releases.keys():
                row.pop(key, None)
            results.append(row)
        return ScriptedReply(200, dict(assembly=spec["assembly"], releases=releases, results=results))
    return serve


def table_server(case=None):
    def answer(call):
        for route in SERVICE["tables"]:
            if (call.method, call.path) == (route["method"], route["path"]):
                expected = (case or {}).get("requests", {}).get(call.path, route.get("body"))
                assert (call.json_body if call.body else None) == expected
                return ScriptedReply(200, route["response"])
        raise AssertionError(call.path)
    return answer


def saved(path):
    import csv
    if path.suffix == ".xlsx":
        from xml.etree import ElementTree
        from zipfile import ZipFile
        with ZipFile(path) as book:
            sheet = ElementTree.fromstring(book.read("xl/worksheets/sheet1.xml"))
        headers, row = [{cell.attrib["r"][:-1]: "".join(cell.itertext()) for cell in r.findall("{*}c")}
                        for r in sheet.iterfind(".//{*}row")]
        return {key: row.get(col, "") for col, key in headers.items()}
    if path.suffix == ".jsonl":
        return json.loads(path.read_bytes())
    with path.open(newline="") as handle:
        row, = csv.DictReader(handle, delimiter="," if path.suffix == ".csv" else "\t")
        return row
