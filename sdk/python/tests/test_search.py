"""Searches against the recorded replies of a real service, the same for every client."""

from __future__ import annotations

from copy import deepcopy
from dataclasses import asdict, dataclass, fields, replace
import json
import pickle
import threading
from typing import Any

import pytest

from server import LoopbackServer, RecordedCall, ScriptedReply, conformance_handler, load_conformance
from test_gene import NEW_FIELDS, add_everywhere

RECORDED: dict[str, Any] = load_conformance("search/replies.json")
BUILDS = ("GRCh38", "GRCh37")


@pytest.mark.parametrize("build", BUILDS)
def test_every_recorded_answer_and_refusal_comes_through(build: str) -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url, assembly=build) as client:
        for name, one in RECORDED[build]["single"].items():
            if not name.strip():
                continue
            reply = one["reply"]
            if one["http_status"] == 200:
                assert client.search(name).to_dict() == {**reply, "input": name}, name
            else:
                with pytest.raises(hgvs.HgvsError) as refused:
                    client.search(name)
                assert refused.value.code == reply["error"]["code"], name
                assert (refused.value.details or {}) == reply["error"]["details"], name
                assert "`/" not in refused.value.message, name
                if name == "BRAF":
                    assert 'ask `gene_variants("BRAF")`.' in refused.value.message


def test_changes_readings_and_single_variants_are_typed() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server:
        hgvs.configure(url=server.url)
        shared = hgvs.search("SHOX R168W").changes
        assert shared is not None
        assert shared[0].address == "/variant/GRCh38-X-640836-C-T?transcripts=NM_000451.3"
        assert shared[0].address_on_y == "/variant/GRCh38-Y-640836-C-T?transcripts=NM_000451.3"
        assert not shared[0].more
        found = hgvs.search("BRAF V600E")
        assert (found.ok, found.status, found.kind, found.gene) == (True, "ok", "changes", "BRAF")
        assert found.answer == hgvs.StandsOut(
            "/variant/GRCh38-7-140753336-A-T", "the only change of a single base, and ClinVar has a record of it"
        )
        assert hgvs.search("PTEN K183*").answer is None
        multiple = hgvs.search("MECP2 Arg306Cys")
        assert multiple.answer is None and multiple.readings is not None and len(multiple.readings) == 2
        assert found.changes is not None
        assert [change.hgvs_c for change in found.changes] == [
            "NM_004333.6:c.1799T>A",
            "NM_004333.6:c.1799_1800delinsAA",
        ]
        first, second = found.changes
        assert first.clinvar is not None and first.clinvar.records is not None
        assert first.clinvar.records[0].submission_count == 45
        assert second.clinvar is not None and second.clinvar.status == "no_match"

        either = hgvs.search("KRAS G12X")
        assert either.kind == "readings" and either.changes is None
        assert either.readings is not None
        assert [(r.means, r.variant, len(r.changes)) for r in either.readings] == [
            ("any_change", "KRAS G12", 7),
            ("stop", "KRAS G12*", 3),
        ]

        older = hgvs.search("HBB E6V")
        assert older.kind == "readings" and older.changes is None and older.readings is not None
        assert older.answer is not None and older.answer.address == older.readings[0].changes[0].address
        [counted] = older.readings
        assert (counted.means, counted.variant) == ("another_count", "HBB E7V")
        assert (counted.left_out, counted.clinvar_lists) == (1, "E6V")
        unlisted = hgvs.search("SOD1 V148I").readings
        assert unlisted is not None and unlisted[0].clinvar_lists is None
        offered = hgvs.search("SOD1 V119L").older_count
        assert offered is not None and offered[0].clinvar is not None
        assert offered[0].clinvar.records is not None
        assert offered[0].clinvar.records[0].variant_id == 1489352

        paper = hgvs.search("KCND3:c.1798G>A (p.Gly600Arg)")
        assert paper.kind == "variant" and paper.read_as is not None
        assert paper.read_as.name == "NM_001378969.1:c.1798G>A"
        assert paper.read_as.chose_default_transcript is True
        assert paper.read_as.protein_agrees is True
        assert paper.hgvs_g == "NC_000001.11:g.111776247C>T"

        papers_mean = hgvs.search("F7 R304Q").also_listed
        assert papers_mean is not None
        assert [(other.name, other.variant) for other in papers_mean] == [("R304Q", "NM_019616.4:c.1025G>A")]
        old = hgvs.search("BRCA2 6174delT").read_as
        assert old is not None
        assert (old.old_name, old.by_todays_numbers) == ("6174delT", "NM_000059.4:c.6174delT")


@pytest.mark.parametrize("build", BUILDS)
def test_a_papers_list_keeps_each_refusal_in_its_place(build: str) -> None:
    import hgvs_sh as hgvs

    reply = RECORDED[build]["paper"]["reply"]
    shared = {key: value for key, value in reply.items() if key != "results"}
    names = [f" {row['input']} " for row in reply["results"]]
    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url) as client:
        rows = client.search(iter(names), assembly=build)
    assert len(rows) == 10
    for name, row, one in zip(names, rows, reply["results"], strict=True):
        wanted = {**one, "input": name}
        if isinstance(row, hgvs.ItemError):
            assert (row.input, row.error.code) == (wanted["input"], wanted["error"]["code"])
        else:
            assert row.to_dict() == {**shared, **wanted}
    assert [i for i, row in enumerate(rows) if not row.ok] == [3, 7]


def test_a_field_that_nobody_knows_is_kept_in_every_part() -> None:
    import hgvs_sh as hgvs

    def newer(call: RecordedCall) -> ScriptedReply:
        reply = deepcopy(conformance_handler(call))
        add_everywhere(reply.body)
        return reply

    with LoopbackServer(handler=newer) as server, hgvs.Client(url=server.url) as client:
        for name in ("BRAF V600E", "KRAS G12X", "HBB E6V", "SOD1 V119L", "BRCA2 6174delT"):
            reply = deepcopy(RECORDED["GRCh38"]["single"][name]["reply"])
            add_everywhere(reply)
            assert client.search(name).to_dict() == {**reply, "input": name}, name
        found = client.search("BRCA2 6174delT")
        assert found.kind == "variant" and found.read_as is not None
        assert found.more == found.read_as.more == NEW_FIELDS


def test_the_services_sentences_about_the_reading_come_through() -> None:
    import hgvs_sh as hgvs

    # A recorded reply. The sentences were added by hand, because no service sends them yet.
    reply: Any = load_conformance("additions/read-as.json")
    with LoopbackServer(handler=lambda _: ScriptedReply(200, reply)) as server:
        with hgvs.Client(url=server.url) as client:
            read = client.search("BRCA2 6174delT").read_as
    assert read is not None and read.said == reply["read_as"]["said"]
    assert read.more == {}


def test_where_else_a_name_fits_comes_through() -> None:
    import hgvs_sh as hgvs

    reply: Any = load_conformance("additions/other-places.json")
    names = [row["input"] for row in reply["results"]]
    with LoopbackServer(handler=lambda _: ScriptedReply(200, reply)) as server:
        with hgvs.Client(url=server.url) as client:
            found = client.search(names)
    places = [row.read_as.other_places for row in found]
    first = hgvs.OtherPlace(
        "NM_001408508.1:c.1573G>A",
        "NC_000017.11:g.43057108C>T",
        "/variant/GRCh38-17-43057108-C-T?transcripts=NM_001408508.1",
        "Conflicting classifications of pathogenicity",
    )
    # The last one states its transcript, so nobody compared.
    assert places == [hgvs.OtherPlaces(2, first), hgvs.OtherPlaces(0), None]
    assert [row.read_as.more for row in found] == [{}] * 3


def test_a_table_asks_no_name_on_another_transcript(tmp_path: Any) -> None:
    import hgvs_sh as hgvs

    reply: Any = load_conformance("additions/other-places.json")
    info: Any = load_conformance("info/one-build.json")
    [build] = info["assemblies"]
    build["releases"] = reply["releases"]
    build["sources"] = ["names", "clinvar"]
    calls = []

    def answer(call: Any) -> ScriptedReply:
        calls.append((call.path, call.json_body["variants"] if call.body else None))
        return ScriptedReply(200, info if call.path == "/info" else reply)

    names = [row["input"] for row in reply["results"]]
    source = tmp_path / "names.csv"
    rows = ["BRCA1,c.1573G>A,p.(Val525Ile)", "KRAS,c.34G>A,p.Gly12Ser", ",NM_004985.5:c.34G>A,"]
    source.write_text("\n".join(["Gene,cDNA,Protein", *rows, ""]))
    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        with hgvs.open_table(source, client=client) as table:
            table.annotate()
            table.save(tmp_path / "checked.csv")
    assert calls == [("/info", None), ("/search", names)]
    checked = (tmp_path / "checked.csv").read_text().splitlines()
    assert "On `NM_001408508.1:c.1573G>A` the change is V525I." in checked[1]
    assert "The same name fits 2 other places too" in checked[1]
    assert "another place" not in "".join(checked[2:])


def test_a_field_that_nobody_knows_makes_no_other_allele() -> None:
    import hgvs_sh as hgvs

    here = hgvs.AlleleKey("7", 140753335, "A", "T")
    newer = hgvs.AlleleKey("7", 140753335, "A", "T", more={"new_field": 1})
    assert here == newer and len({here, newer}) == 1


def test_each_part_has_its_own_more_and_copies_pickles_and_compares() -> None:
    from copy import copy
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url) as client:
        first = client.search("BRCA2 6174delT")
        second = client.search("BRCA2 6174delT")
    assert first.read_as is not None and second.read_as is not None
    assert first.names is not None and second.names is not None
    dict.update(first.read_as.more, {"name": "changed"})
    first.names[0].more.__init__(other_call=1)
    assert second.read_as.more == {}
    assert second.names[0].more == {}
    assert second.to_dict() == {**RECORDED["GRCh38"]["single"]["BRCA2 6174delT"]["reply"], "input": "BRCA2 6174delT"}

    here, there = hgvs.AlleleKey("7", 1, "A", "T"), hgvs.AlleleKey("7", 1, "A", "T")
    assert here == there and hash(here) == hash(there)
    here.more["new_field"] = 1
    assert there.more == {}
    assert here == there and hash(here) == hash(there)

    clean = hgvs.NameLocation(region="exon", number=1, total=2)
    other = hgvs.NameLocation(region="exon", number=1, total=2)
    assert clean == other
    assert copy(clean) == clean and deepcopy(clean) == clean
    copied = deepcopy(clean)
    copied.more["x"] = 1
    assert clean.more == {} and copied != clean
    plain = {"region": "exon", "number": 1, "total": 2, "more": {}}
    again = pickle.loads(pickle.dumps(clean))
    assert asdict(clean) == asdict(again) == plain and again.to_dict() == clean.to_dict()
    newer = replace(clean, more={"new_field": 1})
    assert asdict(pickle.loads(pickle.dumps(newer)))["more"] == {"new_field": 1}
    assert copy(newer).more == {"new_field": 1}
    deep = deepcopy(newer)
    deep.more["new_field"] = 2
    assert newer.more == {"new_field": 1}

    # Plain field: already present in instance state, in fields(), and safe under concurrent threads.
    fresh = hgvs.ReadAs("NM_004333.6:c.1799T>A", "GRCh38", "request", True)
    assert "more" in vars(fresh) and vars(fresh)["more"] == {}
    assert any(f.name == "more" for f in fields(fresh))
    assert "more" not in fresh.to_dict()
    literal_more = replace(fresh, more={"more": 123})
    assert literal_more.to_dict()["more"] == 123

    barrier = threading.Barrier(2)
    seen: list[dict[str, Any]] = []

    def touch(key: str) -> None:
        barrier.wait()
        bag = fresh.more
        bag[key] = 1
        seen.append(bag)

    threads = [threading.Thread(target=touch, args=(k,)) for k in ("a", "b")]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert seen[0] is seen[1] is fresh.more
    assert fresh.more == {"a": 1, "b": 1}

    @dataclass(frozen=True, slots=True)
    class _SlottedReadAs(hgvs.ReadAs):
        tag: str = "t"

    _SlottedReadAs.__qualname__ = "_SlottedReadAs"
    globals()["_SlottedReadAs"] = _SlottedReadAs

    s1 = _SlottedReadAs("NM_004333.6:c.1799T>A", "GRCh38", "request", True)
    s2 = _SlottedReadAs("NM_004333.6:c.1799T>A", "GRCh38", "request", True)
    assert type(s1.more) is dict and s1.more == {} and s1.more is not s2.more
    assert s1.to_dict() == {
        "name": "NM_004333.6:c.1799T>A",
        "assembly": "GRCh38",
        "assembly_from": "request",
        "chose_default_transcript": True,
        "tag": "t",
    }
    assert "more" not in s1.to_dict()
    assert asdict(s1)["more"] == {}
    assert replace(s1, more={"k": 1}).to_dict()["k"] == 1
    assert pickle.loads(pickle.dumps(s1)) == s1
    s1_newer = replace(s1, more={"k": 2})
    assert pickle.loads(pickle.dumps(s1_newer)) == s1_newer


def test_an_answer_of_an_unknown_kind_is_kept() -> None:
    import hgvs_sh as hgvs

    reply = deepcopy(RECORDED["GRCh38"]["single"]["BRAF V600E"]["reply"])
    del reply["changes"]
    del reply["answer"]
    reply["fusions"] = [{"with": "KIAA1549"}]
    with LoopbackServer(handler=lambda _: ScriptedReply(200, reply)) as server:
        with hgvs.Client(url=server.url) as client:
            answer = client.search("BRAF V600E")
    assert answer.kind == "unknown"
    assert answer.more == {"fusions": [{"with": "KIAA1549"}], "gene": "BRAF", "fits_canonical": True}
    assert answer.gene is None
    assert answer.to_dict() == reply


def test_a_new_kind_that_uses_a_known_name_for_something_else_is_kept() -> None:
    import hgvs_sh as hgvs

    shared = {"status": "ok", "assembly": "GRCh38", "releases": {"names": "1"}}
    fields: list[dict[str, Any]] = [
        {"hgvs_g": "NC_000007.14:g.140753336A>T"},
        {"hgvs_g": "NC_000007.14:g.140753336A>T", "names": "BRAF V600E"},
        {"gene": ["BRAF", "KIAA1549"]},
        {"clinvar": [{"variant_id": 13961}]},
    ]
    for more in fields:
        reply = {**shared, "input": "x", **more}
        with LoopbackServer(handler=lambda _, reply=reply: ScriptedReply(200, reply)) as server:
            with hgvs.Client(url=server.url) as client:
                answer = client.search("x")
        assert (answer.kind, answer.more) == ("unknown", more)
        assert answer.to_dict() == reply


def test_messages_name_functions_and_an_empty_name_is_called_empty() -> None:
    import hgvs_sh as hgvs

    error = {
        "code": "unsupported_syntax",
        "message": "Several DNA changes can give one protein change. Send this to `/search` to list them.",
        "details": {"send_to": "/search"},
    }

    def refuse(call: RecordedCall) -> ScriptedReply:
        asked = json.loads(call.body)
        if call.path == "/search":
            return ScriptedReply(404, {"error": {"code": "not_found_route", "message": "Nothing is here."}})
        if "variants" in asked:
            rows = [{"status": "error", "input": name, "error": error} for name in asked["variants"]]
            return ScriptedReply(200, {"assembly": "GRCh38", "releases": {}, "results": rows})
        return ScriptedReply(422, {"error": error})

    with LoopbackServer(handler=refuse) as server, hgvs.Client(url=server.url) as client:
        with pytest.raises(hgvs.HgvsError, match="Send this to `search` to list them"):
            client.annotate("BRAF V600E")
        refused, empty = client.annotate(["BRAF V600E", "  "])
        assert isinstance(refused, hgvs.ItemError) and isinstance(empty, hgvs.ItemError)
        assert "`search`" in refused.error.message
        assert (empty.error.code, empty.error.message) == ("invalid_input", "The name is empty.")
        with pytest.raises(hgvs.InvalidInputError, match="The name is empty"):
            client.annotate(" ")
        with pytest.raises(hgvs.HgvsError, match="This service has no search yet.*`annotate`"):
            client.search("BRAF V600E")


@pytest.mark.parametrize("method,fixture", [
    ("c_to_p", "map/protein-gene.json"),
    ("validate", "validate/wrong-gene.json"),
    ("search", "search/number.json"),
])
def test_recorded_answer(method: str, fixture: str) -> None:
    import hgvs_sh as hgvs

    reply = load_conformance(fixture)
    with LoopbackServer(replies=[ScriptedReply(200, reply)]) as server, hgvs.Client(url=server.url) as client:
        result = getattr(client, method)(reply["input"])
        assert result.to_dict() == reply
        if method == "search":
            assert result.kind == "number"
            assert [v.hgvs_c for v in result.variants] == ["NM_000518.5:c.20A>C", "NM_000518.5:c.20A>T"]


@pytest.mark.parametrize("fixture", ["number-dbsnp", "number-merged", "number-dbsnp-record"])
def test_recorded_number_of_dbsnp(fixture: str) -> None:
    import hgvs_sh as hgvs

    reply = load_conformance(f"search/{fixture}.json")
    with LoopbackServer(replies=[ScriptedReply(200, reply)]) as server, hgvs.Client(url=server.url) as client:
        result = client.search(reply["input"])
        assert result.to_dict() == reply
        assert result.kind == "number"
        assert [v.variant_id for v in result.variants] == [None, None]
        assert [v.hgvs_g for v in result.variants] == [v["hgvs_g"] for v in reply["variants"]]
