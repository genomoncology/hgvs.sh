"""A gene's totals and all its variants, on the recorded replies of a real service."""

from __future__ import annotations

from collections.abc import Callable
from copy import deepcopy
import signal
import subprocess
import sys
import threading
from typing import Any

import pytest

from server import LoopbackServer, RecordedCall, ScriptedReply, conformance_handler, load_conformance

REPLIES: dict[str, Any] = load_conformance("gene/replies.json")["replies"]
SHARED = ("gene", "assembly", "canonical_set", "releases")


def expected(typed: str, build: str) -> list[dict[str, Any]]:
    """The rows of the recorded pages, with what the gene says for all of them."""
    totals = REPLIES[f"/gene/{typed}?assembly={build}"]["reply"]
    shared = {"input": typed, **{name: totals[name] for name in SHARED}}
    pages = range(1, totals["pages"] + 1)
    found = [REPLIES[f"/gene/{typed}/variants/{page}?assembly={build}"]["reply"] for page in pages]
    return [{**row, **shared} for page in found for row in page["rows"]]


def second_page(instead: Callable[[dict[str, Any]], ScriptedReply]) -> Callable[[RecordedCall], ScriptedReply]:
    def handler(call: RecordedCall) -> ScriptedReply:
        reply = conformance_handler(call)
        if "/variants/2?" not in call.path:
            return reply
        assert isinstance(reply.body, dict)
        return instead(deepcopy(reply.body))

    return handler


def test_every_recorded_gene_comes_through() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url) as client:
        for path, one in REPLIES.items():
            gene, _, build = path.removeprefix("/gene/").partition("?assembly=")
            if "/" in gene:
                continue
            if one["http_status"] == 200:
                assert client.gene(gene, assembly=build).to_dict() == {**one["reply"], "input": gene}, path
            else:
                with pytest.raises(hgvs.NotFoundError) as refused:
                    client.gene(gene, assembly=build)
                assert refused.value.code == "gene_not_found"
                with pytest.raises(hgvs.NotFoundError) as missing:
                    next(client.gene_variants(gene, assembly=build))
                assert missing.value.code == "gene_not_found"
                assert missing.value.completed is None
                assert missing.value.first_unfinished is None


def test_all_variants_come_in_order_each_once() -> None:
    import hgvs_sh as hgvs

    genes = [("H3-3A", "GRCh38"), ("ASMT", "GRCh38"), ("H4-16", "GRCh38"), ("CRLF2", "GRCh37"), ("OR4F29", "GRCh38")]
    with LoopbackServer(handler=conformance_handler) as server:
        hgvs.configure(url=server.url)
        for gene, build in genes:
            found = [variant.to_dict() for variant in hgvs.gene_variants(gene, assembly=build)]
            assert found == expected(gene, build), gene


def test_a_gene_is_typed() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url) as client:
        gene = client.gene("H3-3A")
        assert (gene.ok, gene.status, gene.input, gene.gene, gene.variants) == (True, "ok", "H3-3A", "H3-3A", 62)
        assert gene.tumor.counts[0].summary() == "Tier I - Strong, for diagnosis (4)"
        assert gene.tumor.top[0].clinvar.classifications[0].summary() == "Tier I - Strong, for diagnosis (2)"
        assert [(one.reason, one.variants) for one in gene.not_listed] == [("no_exact_place", 37)]
        first = next(client.gene_variants("asmt".upper()))
        assert first.name is not None and first.name.location is not None
        assert first.hgvs_g_on_y is not None and first.name.location.region in ("exon", "intron")
        renamed = client.gene("H4-16")
        assert (renamed.input, renamed.gene, renamed.clinvar_names) == ("H4-16", "H4C16", None)
        assert client.gene("SURMIR").clinvar_names == ["LOC131768270"]


def new_release(page: dict[str, Any]) -> ScriptedReply:
    page["releases"]["clinvar"] = "2026_June"
    return ScriptedReply(200, page)


def failed(_: dict[str, Any]) -> ScriptedReply:
    return ScriptedReply(500, {"error": {"code": "internal", "message": "The service failed."}})


@pytest.mark.parametrize(("instead", "code"), [(new_release, "list_changed"), (failed, "internal")])
def test_a_list_that_breaks_off_raises_and_says_how_far_it_got(
    instead: Callable[[dict[str, Any]], ScriptedReply], code: str
) -> None:
    import hgvs_sh as hgvs

    found = []
    with LoopbackServer(handler=second_page(instead)) as server, hgvs.Client(url=server.url, max_retries=0) as client:
        with pytest.raises(hgvs.TransportError) as broken:
            for variant in client.gene_variants("ASMT"):
                found.append(variant.to_dict())
    assert found == expected("ASMT", "GRCh38")[:100]
    assert broken.value.code == code
    assert broken.value.message.endswith("Stopped after 100 of 109 variants of ASMT.")
    assert (broken.value.completed, broken.value.first_unfinished) == ([], 101)
    assert broken.value.details["completed"] == 100 and broken.value.details["variants"] == 109


def test_a_service_without_genes_says_so() -> None:
    import hgvs_sh as hgvs

    old = ScriptedReply(404, REPLIES["/no-such-address"]["reply"])
    with LoopbackServer(handler=lambda _: old) as server, hgvs.Client(url=server.url) as client:
        for ask in (client.gene, lambda name: next(client.gene_variants(name))):
            with pytest.raises(hgvs.HgvsError, match="no gene lists yet") as refused:
                ask("TTN")
            assert refused.value.code == "not_found_route"


# Fields that no version knows. One has the name of our own dictionary, and one steers an object in JavaScript.
NEW_FIELDS: dict[str, Any] = {"new_field": "new value", "more": {"depth": [1, None]}, "__proto__": 3}


def add_everywhere(value: Any) -> None:
    if isinstance(value, dict):
        for name, part in value.items():
            if name != "releases":
                add_everywhere(part)
        value.update(deepcopy(NEW_FIELDS))
    elif isinstance(value, list):
        for part in value:
            add_everywhere(part)


def test_a_field_that_is_new_is_kept_in_every_part() -> None:
    import hgvs_sh as hgvs

    def newer(call: RecordedCall) -> ScriptedReply:
        reply = deepcopy(conformance_handler(call))
        add_everywhere(reply.body)
        return reply

    totals = deepcopy(REPLIES["/gene/H3-3A?assembly=GRCh38"]["reply"])
    rows = expected("H3-3A", "GRCh38")
    add_everywhere(totals)
    add_everywhere(rows)
    with LoopbackServer(handler=newer) as server, hgvs.Client(url=server.url) as client:
        gene = client.gene("H3-3A")
        assert gene.more == gene.tumor.counts[0].more == NEW_FIELDS
        assert gene.to_dict() == {**totals, "input": "H3-3A"}
        found = list(client.gene_variants("H3-3A"))
    assert found[0].clinvar.classifications[0].more == NEW_FIELDS
    # Each row has what stands beside the rows of a page.
    assert [variant.to_dict() for variant in found] == [{**row, "envelope": NEW_FIELDS} for row in rows]


@pytest.mark.skipif(sys.platform == "win32", reason="Windows has no SIGINT for another process")
def test_ctrl_c_ends_a_page_that_never_comes() -> None:
    arrived, release = threading.Event(), threading.Event()

    def stalled(call: RecordedCall) -> ScriptedReply:
        if "/variants/2?" in call.path:
            arrived.set()
            release.wait(timeout=30.0)
        return conformance_handler(call)

    script = """
import signal, sys
import hgvs_sh
signal.signal(signal.SIGINT, signal.default_int_handler)
seen = 0
try:
    for variant in hgvs_sh.Client(url=sys.argv[1]).gene_variants("ASMT"):
        seen += 1
        if seen == 100:
            print("ready", flush=True)
except KeyboardInterrupt:
    print(seen, flush=True)
"""
    with LoopbackServer(handler=stalled) as server:
        child = subprocess.Popen([sys.executable, "-c", script, server.url], stdout=subprocess.PIPE, text=True)
        try:
            assert child.stdout is not None
            assert child.stdout.readline() == "ready\n"
            assert arrived.wait(timeout=15.0)
            child.send_signal(signal.SIGINT)
            assert child.communicate(timeout=15.0)[0] == "100\n"
        finally:
            release.set()
            child.kill()
            child.wait()
