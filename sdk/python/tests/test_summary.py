"""What a variant is at a glance, on the recorded replies of a real service."""

from __future__ import annotations

import copy
import pickle
from typing import Any

import pytest
from server import LoopbackServer, RecordedCall, ScriptedReply, load_conformance

RECORDED: dict[str, Any] = load_conformance("summary/replies.json")
BRAF = "NM_004333.6:c.1799T>A"
PARTS = ("summary", "nothing_found", "not_held")


def answer(call: RecordedCall) -> ScriptedReply:
    if call.path.startswith("/gene/"):
        return ScriptedReply(200, RECORDED["opened"]["gene"])
    asked = call.json_body
    if "variants" in asked:
        return ScriptedReply(200, RECORDED["list"])
    if asked.get("fields") == ["gnomad"]:
        return ScriptedReply(200, RECORDED["opened"]["frequency"])
    return ScriptedReply(200, RECORDED["answers"][asked["variant"]]["reply"])


def test_every_recorded_summary_comes_through() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        for name, recorded in RECORDED["answers"].items():
            found = client.annotate(name)
            assert pickle.loads(pickle.dumps(found)) == found
            said = found.to_dict()
            for part in PARTS:
                assert said[part] == recorded["reply"][part], name
        names = [row["input"] for row in RECORDED["list"]["results"]]
        rows = client.annotate(names, fields=["summary"])
        assert server.calls[-1].json_body["fields"] == ["summary"]
    for row, was in zip(rows, RECORDED["list"]["results"], strict=True):
        if isinstance(row, hgvs.AnnotationResult):
            assert row.to_dict()["summary"] == was["summary"]
            assert row.not_held and row.not_held[0].about == RECORDED["list"]["not_held"][0]["about"]


def test_one_call_opens_a_line() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        found = client.annotate(BRAF)
        assert "fields" not in server.calls[-1].json_body
        assert found.summary is not None and found.not_held is not None
        first = found.summary[0]
        assert (first.about, first.finding, first.status) == (
            "frequency",
            "2 of 730,309 people in gnomAD have it",
            "seen",
        )
        assert first.rest is not None and first.rest.startswith("Seen in 1 South Asian")
        assert first.source == "gnomAD 4.1 exomes, April 19, 2024"
        assert first.warnings is None and first.open == hgvs.OpenWith(fields=["gnomad"])

        counts = client.open_line(found, first)
        assert isinstance(counts, hgvs.AnnotationResult) and counts.gnomad is not None
        assert counts.gnomad.status == first.status
        assert server.calls[-1].json_body == {
            "variant": BRAF, "assembly": "GRCh38", "transcripts": "canonical", "fields": ["gnomad"],
        }
        line = next(line for line in found.summary if line.about == "gene")
        gene = client.open_line(found, line)
        assert isinstance(gene, hgvs.Gene) and gene.gene == "BRAF"
        assert server.calls[-1].path == "/gene/BRAF?assembly=GRCh38"

        with pytest.raises(hgvs.InvalidInputError, match="nothing more"):
            client.open_line(found, hgvs.SummaryLine("frequency", "nobody knows"))


def test_an_older_service_and_a_newer_one() -> None:
    import hgvs_sh as hgvs

    older = copy.deepcopy(RECORDED["answers"][BRAF]["reply"])
    for part in PARTS:
        del older[part]
    newer = copy.deepcopy(RECORDED["answers"][BRAF]["reply"])
    newer["summary"][0].update(about="moonlight", status="half_seen", color="blue")
    newer["not_held"][0].update(about="starlight")
    with LoopbackServer(handler=lambda _: ScriptedReply(200, older)) as server, hgvs.Client(url=server.url) as client:
        found = client.annotate(BRAF)
        assert (found.summary, found.nothing_found, found.not_held) == (None, None, None)
        assert found.to_dict() == older
    with LoopbackServer(handler=lambda _: ScriptedReply(200, newer)) as server, hgvs.Client(url=server.url) as client:
        found = client.annotate(BRAF)
    assert found.summary is not None and found.not_held is not None
    line = found.summary[0]
    assert (line.about, line.status, line.more) == ("moonlight", "half_seen", {"color": "blue"})
    assert found.not_held[0].about == "starlight"
    assert found.to_dict() == newer


def test_summary_help_belongs_to_annotation() -> None:
    import hgvs_sh as hgvs

    assert "summary" in (hgvs.AnnotationResult.__doc__ or "")
    assert "summary" not in (hgvs.GToCResult.__doc__ or "")


@pytest.mark.parametrize("info", [{}, {"fields": {"hgvs_g": "Place"}}, {"fields": {"newsource": "Evidence"}}])
def test_new_source(info: dict[str, Any]) -> None:
    import hgvs_sh as hgvs

    def reply(call: RecordedCall) -> ScriptedReply:
        if call.path == "/info":
            return ScriptedReply(200, info)
        return ScriptedReply(200, {
            "input": BRAF, "status": "ok", "assembly": "GRCh38",
            "hgvs_g": "NC_000007.14:g.140753336A>T", "releases": {"newsource": "May"},
            "newsource": {"first_seen": 7},
        })

    with LoopbackServer(handler=reply) as server, hgvs.Client(url=server.url) as client:
        if "newsource" in info.get("fields", {}):
            found = client.annotate(BRAF, fields=["newsource"])
            assert found.more["newsource"] == {"first_seen": 7}
            assert server.calls[-1].json_body["fields"] == ["newsource"]
        else:
            with pytest.raises(hgvs.ConfigError, match="newsource"):
                client.annotate(BRAF, fields=["newsource"])
            assert [call.path for call in server.calls] == ["/info"]


def test_new_source_precision_and_absence() -> None:
    import hgvs_sh as hgvs

    def reply(call: RecordedCall) -> ScriptedReply:
        if call.path == "/info":
            return ScriptedReply(200, {"fields": {"constraint": "Scores", "gnomad_mt": "Counts"}})
        return ScriptedReply(200, {
            "input": BRAF, "status": "ok", "assembly": "GRCh38",
            "hgvs_g": "NC_000007.14:g.140753336A>T", "releases": {"constraint": "May", "gnomad_mt": "3.1"},
            "constraint": {"score": 6.6432e-21},
        })

    with LoopbackServer(handler=reply) as server, hgvs.Client(url=server.url) as client:
        result = client.annotate(BRAF, fields=["constraint"])
        assert result.more["constraint"]["score"] == 6.6432e-21
        result = client.annotate(BRAF, fields=["constraint", "gnomad_mt"])
        assert result.more["gnomad_mt"] == "The service sent nothing from this source."
        assert result.more["constraint"]["score"] == 6.6432e-21
