"""People join an answer to their own table by the name they sent, so it comes back as typed."""

from __future__ import annotations

from typing import Any

import pytest

from server import LoopbackServer, conformance_handler

NAME = "NM_004333.6:c.1799T>A"
CELLS = [f" {NAME}", NAME, NAME, f"{NAME}\t", "  "]


@pytest.mark.parametrize(
    "function", ["parse", "validate", "normalize", "transcripts", "g_to_c", "c_to_g", "c_to_p", "annotate"]
)
def test_a_name_comes_back_as_it_was_typed(function: str) -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url) as client:
        ask: Any = getattr(client, function)
        rows = ask(CELLS)
        assert [row.input for row in rows] == CELLS
        assert ask(CELLS[0]).input == CELLS[0]
        listed, alone = server.calls
        assert listed.json_body["variants"] == [NAME] * 4 + [""]
        assert alone.json_body["variant"] == NAME


def test_a_refused_name_and_a_stream_keep_it_too() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(handler=conformance_handler) as server, hgvs.Client(url=server.url) as client:
        [refused, _] = client.parse([" not-hgvs ", NAME])
        assert isinstance(refused, hgvs.ItemError)
        assert refused.input == " not-hgvs "
        assert refused.error.details["span"] == {"start": 1, "end": 2}
        assert [row.input for row in client.annotate_iter(CELLS)] == CELLS
