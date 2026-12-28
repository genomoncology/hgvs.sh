"""What the service adds to an answer in a sentence, on the recorded replies of a real service."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest
from server import LoopbackServer, RecordedCall, ScriptedReply, load_conformance

RECORDED: dict[str, Any] = load_conformance("notes/replies.json")
THERE = {
    "assembly": "GRCh37",
    "hgvs_g": "NC_000017.10:g.7577538C>T",
    "gene": "TP53",
    "hgvs_c": "NM_000546.6:c.743G>A",
    "message": "Read on GRCh38. On GRCh37 the same number is TP53 c.743G>A.",
}
OTHER_BASES = (
    "On GRCh37 the genome has other bases here than NM_004260.4, so a paper can have another name for this change."
)


def without_gnomad(entries: dict[str, Any]) -> dict[str, Any]:
    return {key: value for key, value in entries.items() if key != "gnomad"}


def answer(call: RecordedCall) -> ScriptedReply:
    asked = call.json_body
    # gnomAD's frequencies were recorded too, and nobody asks for them here.
    reply = without_gnomad(RECORDED[call.path[1:]][asked.get("assembly", "GRCh38")])
    reply["releases"] = without_gnomad(reply["releases"])
    rows = {row["input"]: without_gnomad(row) for row in reply.pop("results")}
    if "variants" in asked:
        return ScriptedReply(200, {**reply, "results": [rows[name] for name in asked["variants"]]})
    return ScriptedReply(200, {**reply, **rows[asked["variant"]]})


@pytest.mark.parametrize(("look_up", "name"), [("annotate", "17|7577538|C|T"), ("search", "17:7577538 C>T")])
def test_a_position_without_its_build_names_its_place_on_the_other_one(
    look_up: str, name: str, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=answer) as server:
        with hgvs.Client(url=server.url) as client:
            ask = getattr(client, look_up)
            there = ask(name).same_number_on_other_build
            assert there == hgvs.SameNumber(**THERE)
            assert ask(name).to_dict()["same_number_on_other_build"] == THERE
            assert [row.same_number_on_other_build for row in ask([name, name])] == [there] * 2
            # Whoever names the build doesn't see it.
            assert ask(name, assembly="GRCh38").same_number_on_other_build is None
            assert "same_number_on_other_build" not in ask(name, assembly="GRCh38").to_dict()
            assert ask([name], assembly="GRCh38")[0].same_number_on_other_build is None
        with hgvs.Client(url=server.url, assembly="GRCh38") as client:
            assert getattr(client, look_up)(name).same_number_on_other_build is None
        # A build in the settings says nothing about this position.
        file_cfg = tmp_path / "file.toml"
        file_cfg.write_text('assembly = "GRCh38"\n', encoding="utf-8")
        # Base file uses GRCh37 so the profile's GRCh38 cannot be masked by the base file.
        prof_cfg = tmp_path / "prof.toml"
        prof_cfg.write_text('assembly = "GRCh37"\n[profiles.lab]\nassembly = "GRCh38"\n', encoding="utf-8")
        for opts in ({"config": str(file_cfg)}, {"config": str(prof_cfg), "profile": "lab"}):
            with hgvs.Client(url=server.url, **opts) as client:
                got = getattr(client, look_up)(name)
                assert got.same_number_on_other_build == there
                assert got.to_dict()["same_number_on_other_build"] == THERE
        monkeypatch.setenv("HGVS_ASSEMBLY", "GRCh38")
        with hgvs.Client(url=server.url) as client:
            got = getattr(client, look_up)(name)
            assert got.same_number_on_other_build == there
            assert got.to_dict()["same_number_on_other_build"] == THERE


@pytest.mark.parametrize(
    ("look_up", "name"), [("annotate", "chr8|145738769|GC|G"), ("search", "chr8:g.145738770del p.Leu765fs")]
)
def test_a_name_where_the_genome_has_other_bases_has_a_note(look_up: str, name: str) -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        found = getattr(client, look_up)(name, assembly="GRCh37")
    assert found.names[0].note == hgvs.NameNote("other_bases", OTHER_BASES)
    assert found.to_dict()["names"][0]["note"] == {"code": "other_bases", "message": OTHER_BASES}
