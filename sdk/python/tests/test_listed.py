"""Names that ClinVar lists in another record, on the recorded replies of a real service."""

from __future__ import annotations

import pickle
from typing import Any

import pytest
from server import LoopbackServer, RecordedCall, ScriptedReply, load_conformance

RECORDED: dict[str, Any] = load_conformance("listed/replies.json")
COL18A1 = "NM_001379500.1:c.2832A>C"
NO_RECORD = "NM_005045.4:c.6523+43_6523+44insTACATTG"


def answer(call: RecordedCall) -> ScriptedReply:
    asked = call.json_body
    # HTT's transcript has no protein, so the service answers only a request for ClinVar alone.
    part = "clinvar" if asked.get("fields") == ["clinvar"] else call.path[1:]
    reply = RECORDED[part][asked.get("assembly", "GRCh38")]
    rows = {row["input"]: row for row in reply["results"]}
    return ScriptedReply(200, {**reply, "results": [rows[name] for name in asked["variants"]]})


@pytest.mark.parametrize("look_up", ["annotate", "clinvar", "search"])
@pytest.mark.parametrize("build", ["GRCh38", "GRCh37"])
def test_every_recorded_entry_comes_through(look_up: str, build: str) -> None:
    import hgvs_sh as hgvs

    sent = RECORDED[look_up][build]["results"]
    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url, assembly=build) as client:
        names = [row["input"] for row in sent]
        if look_up == "clinvar":
            rows: list[Any] = client.annotate(names, fields=["clinvar"])
        else:
            rows = getattr(client, look_up)(names)
    listed = 0
    for row, was in zip(rows, sent, strict=True):
        if was["status"] == "error":
            continue
        assert row.clinvar is not None
        assert row.clinvar.to_dict() == was["clinvar"], row.input
        assert pickle.loads(pickle.dumps(row)) == row
        for entry in row.clinvar.listed_by_name or []:
            assert isinstance(entry, hgvs.ListedByName)
            listed += 1
    assert listed > 3


def test_an_entry_stands_beside_records_or_in_place_of_them() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        rows = client.annotate([COL18A1, NO_RECORD, "NM_004333.6:c.1799T>A"])
    found = []
    for row in rows:
        assert isinstance(row, hgvs.AnnotationResult) and row.clinvar is not None
        found.append(row.clinvar)
    col18a1, no_record, braf = found
    assert col18a1.records is not None and col18a1.records[0].variant_id == 3340102
    assert col18a1.listed_by_name == [hgvs.ListedByName(340260, COL18A1, "NC_000021.9:g.45504529A>C")]
    assert col18a1.elsewhere() is None
    assert no_record.status == "no_match"
    assert no_record.elsewhere() == "Name listed for another change"
    assert (braf.listed_by_name, braf.elsewhere()) == (None, None)


def test_a_reason_that_is_new_to_the_package_is_handed_on() -> None:
    import hgvs_sh as hgvs

    def newer(call: RecordedCall) -> ScriptedReply:
        reply = RECORDED["annotate"]["GRCh38"]
        row = next(row for row in reply["results"] if row["input"] == NO_RECORD)
        entry = {"variant_id": 7, "name": NO_RECORD, "place": "on_the_moon"}
        row = {**row, "clinvar": {"status": "no_match", "listed_by_name": [entry]}}
        return ScriptedReply(200, {**reply, "results": [row for _ in call.json_body["variants"]]})

    with LoopbackServer(handler=newer) as server, hgvs.Client(url=server.url) as client:
        [row] = client.annotate([NO_RECORD])
    assert isinstance(row, hgvs.AnnotationResult) and row.clinvar is not None
    assert row.clinvar.listed_by_name == [hgvs.ListedByName(7, NO_RECORD, place="on_the_moon")]
    assert row.clinvar.elsewhere() == "Name listed"


def test_at_place_belongs_to_the_miss() -> None:
    import hgvs_sh as hgvs

    reply = load_conformance("at-place.json")["clinvar"]["GRCh37"]
    with LoopbackServer(handler=lambda _: ScriptedReply(200, reply)) as server, hgvs.Client(url=server.url, assembly="GRCh37") as client:
        rows = client.annotate([row["input"] for row in reply["results"]], fields=["clinvar"])
    for row in rows:
        assert isinstance(row, hgvs.AnnotationResult) and row.clinvar is not None
        if row.clinvar.records:
            assert row.clinvar.at_place is None
        else:
            assert isinstance(row.clinvar.at_place, hgvs.AtPlace)
            assert row.clinvar.at_place.hgvs_c == "NM_000130.5:c.1600C>T"
            assert row.clinvar.to_dict() == reply["results"][0]["clinvar"]
