"""Changes that ClinVar has only in another record, on the recorded replies of a real service."""

from __future__ import annotations

from typing import Any

from server import LoopbackServer, RecordedCall, ScriptedReply, load_conformance

RECORDED: dict[str, Any] = load_conformance("elsewhere/replies.json")


def answer(call: RecordedCall) -> ScriptedReply:
    reply = RECORDED["annotate"] if call.path == "/annotate" else RECORDED["search"][call.json_body.get("assembly", "GRCh38")]
    rows = {row["input"]: row for row in reply["results"]}
    return ScriptedReply(200, {**reply, "results": [rows[name] for name in call.json_body["variants"]]})


def test_a_change_without_a_record_of_its_own_says_where_clinvar_has_it() -> None:
    import hgvs_sh as hgvs

    names = [row["input"] for row in RECORDED["annotate"]["results"]]
    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        rows = client.annotate(names)
    found = {}
    for row, sent in zip(rows, RECORDED["annotate"]["results"], strict=True):
        assert isinstance(row, hgvs.AnnotationResult) and row.clinvar is not None
        assert row.clinvar.to_dict() == sent["clinvar"], row.input
        found[row.input] = row.clinvar
    together = found["NM_020919.4:c.3529G>T"]
    assert (together.status, together.elsewhere()) == ("no_match", "Only together with others")
    assert together.only_together == hgvs.OnlyTogether(
        208553,
        [hgvs.ClinVarCombination(42138, [
            hgvs.ClinVarPartner(242672, "NM_020919.4(ALS2):c.1821_1825dup (p.Glu609fs)", "NM_020919.4:c.1821_1825dup"),
        ])],
    )
    haplotype = found["NM_000769.4:c.680C>T"]
    assert haplotype.as_haplotype == hgvs.AsHaplotype(39353, "CYP2C19*10", "drug_response")
    assert haplotype.elsewhere() == "As the haplotype CYP2C19*10"
    for name in ("NM_020919.4:c.3529G>C", "chr7|140753336|A|T"):
        assert found[name].elsewhere() is None
        assert (found[name].only_together, found[name].as_haplotype) == (None, None)


def test_what_clinvar_has_elsewhere_comes_through_beside_a_record() -> None:
    """The recorded replies have these fields only beside ``no_match``, so they are put together by hand."""
    import hgvs_sh as hgvs

    name = "chr7|140753336|A|T"
    rows = {row["input"]: row for row in RECORDED["annotate"]["results"]}
    beside = {
        **rows[name]["clinvar"],
        "only_together": rows["NM_020919.4:c.3529G>T"]["clinvar"]["only_together"],
        "as_haplotype": rows["NM_000769.4:c.680C>T"]["clinvar"]["as_haplotype"],
    }
    reply = {**RECORDED["annotate"], "results": [{**rows[name], "clinvar": beside}]}
    with LoopbackServer(replies=[ScriptedReply(200, reply)]) as server, hgvs.Client(url=server.url) as client:
        [row] = client.annotate([name])
    assert isinstance(row, hgvs.AnnotationResult) and row.clinvar is not None
    assert row.clinvar.to_dict() == beside
    assert row.clinvar.only_together is not None and row.clinvar.only_together.variant_id == 208553
    assert row.clinvar.as_haplotype == hgvs.AsHaplotype(39353, "CYP2C19*10", "drug_response")
    assert (row.clinvar.more, row.clinvar.elsewhere()) == ({}, None)


def test_a_search_names_a_transcript_on_which_the_protein_change_agrees() -> None:
    import hgvs_sh as hgvs

    names = [row["input"] for row in RECORDED["search"]["GRCh38"]["results"]]
    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        rows = client.search(names)
    agrees = {}
    for row, sent in zip(rows, RECORDED["search"]["GRCh38"]["results"], strict=True):
        if isinstance(row, hgvs.SearchResult):
            shared = {key: RECORDED["search"]["GRCh38"][key] for key in ("assembly", "canonical_set", "releases")}
            assert row.to_dict() == {**shared, **sent}
            if row.read_as is not None:
                agrees[row.input] = (row.read_as.protein_agrees, row.read_as.protein_agrees_on)
    assert agrees["chr7:g.140753336A>T p.V640E"] == (True, "NM_001374244.1")
    assert agrees["chr7:g.140753336A>T p.V600E"] == (True, None)
