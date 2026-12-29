"""What ClinVar's tumor tiers are about, in the same words as the command and the website."""

from __future__ import annotations

import json
from typing import Any

from server import LoopbackServer, RecordedCall, ScriptedReply, load_conformance

TIERS: dict[str, Any] = load_conformance("annotate/tumor-tiers.json")


def test_a_summary_says_what_each_tier_is_about() -> None:
    import hgvs_sh as hgvs

    asked = [row["input"] for row in TIERS["results"]]
    with LoopbackServer(handler=lambda _: ScriptedReply(200, TIERS)) as server, hgvs.Client(url=server.url) as client:
        rows = client.annotate(asked, fields=["clinvar"])
    said = []
    for row, sent in zip(rows, TIERS["results"], strict=True):
        assert isinstance(row, hgvs.AnnotationResult) and row.clinvar is not None and row.clinvar.records is not None
        assert row.clinvar.to_dict() == sent["clinvar"]
        said.append((row.clinvar.records[0].classifications or [])[0].summary())
    assert said == [
        "Tier I - Strong, for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3)",
        "Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)",
        "Tier I - Strong, for a poorer outlook (1)",
        "Tier I - Strong, for response to a drug (3)",
        "Tier I - Strong, for resistance to a drug (1)",
        "Tier I - Strong, for diagnosis (2); also Tier III - Unknown, no use given (1)",
        "Oncogenic",
    ]


def test_a_submission_says_its_own_use_and_a_new_word_is_kept() -> None:
    import hgvs_sh as hgvs

    def answer(call: RecordedCall) -> ScriptedReply:
        entry = {"kind": "somatic", "text": "Tier I - Strong", "assertion_type": "therapeutic", "clinical_significance": "toxicity"}
        one = {"submitter": None, "classifications": [entry], "origins": ["somatic"], "conditions": None}
        record = {"variant_id": 1, "submissions": [one]}
        return ScriptedReply(200, {
            "status": "ok", "assembly": "GRCh38", "releases": {"clinvar": "test"}, "input": json.loads(call.body)["variant"],
            "hgvs_g": "NC_000001.11:g.1A>T", "clinvar": {"records": [record]},
        })

    with LoopbackServer(handler=answer) as server, hgvs.Client(url=server.url) as client:
        row = client.annotate("chr1|1|A|T", fields=["clinvar.records.submissions"])
    assert row.clinvar is not None and row.clinvar.records is not None
    [submission] = row.clinvar.records[0].submissions or []
    [entry] = submission.classifications
    assert entry.kind == "somatic_clinical_impact"
    assert submission.origins == ["somatic"]
    assert (entry.assertion_type, entry.clinical_significance, entry.statements) == ("therapeutic", "toxicity", None)
    assert entry.summary() == "Tier I - Strong, for therapy, toxicity"
