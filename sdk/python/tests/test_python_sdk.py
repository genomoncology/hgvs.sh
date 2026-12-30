"""Outside-in tests for the installed hgvs-sh Python wheel."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import FrozenInstanceError, asdict, fields, is_dataclass, replace
import gzip
import json
import os
from pathlib import Path
import pickle
import re
import signal
import socket
import subprocess
import sys
import threading
import time
from typing import Any
import zipfile

import pytest
from check_connect import CONSOLE, interrupt

from server import (
    SAMPLE_INFO,
    SAMPLE_NORMALIZE_3PRIME,
    SAMPLE_NORMALIZE_5PRIME,
    LoopbackServer,
    RecordedCall,
    ScriptedReply,
    conformance_handler,
    load_conformance,
    repo_root,
)


def test_package_installed_from_wheel_with_licenses_py_typed_and_no_cli() -> None:
    """Table row: Package — wheel in clean venv, abi3 py310+, py.typed, licenses, no CLI, no request at import."""
    import hgvs_sh

    installed_file = Path(hgvs_sh.__file__).resolve()
    source_tree = (repo_root() / "sdk/python/python").resolve()
    assert not installed_file.is_relative_to(source_tree), (
        f"Tests must run against the installed wheel, not source tree: {installed_file}"
    )
    assert (installed_file.parent / "py.typed").is_file()

    # No CLI entrypoint shipped by the Python wheel.
    bin_dir = Path(sys.executable).parent
    assert not (bin_dir / ("hgvs.exe" if os.name == "nt" else "hgvs")).exists(), "Python package must not ship the hgvs CLI"

    wheel_env = os.environ.get("HGVS_WHEEL_PATH", "")
    assert wheel_env, "HGVS_WHEEL_PATH must point to the built wheel"
    wheel_path = Path(wheel_env)
    assert wheel_path.is_file()
    assert "cp310-abi3-" in wheel_path.name, f"Expected cp310-abi3 wheel, got {wheel_path.name}"

    with zipfile.ZipFile(wheel_path) as zf:
        names = zf.namelist()
        assert "hgvs_sh/py.typed" in names
        for license_name in ("LICENSE-MIT", "LICENSE-APACHE"):
            matches = [n for n in names if n.endswith(f"/{license_name}") or n == license_name]
            assert matches, f"Wheel missing {license_name}: {names}"
            expected_bytes = (repo_root() / license_name).read_bytes()
            assert zf.read(matches[0]) == expected_bytes
        assert not any("bin/hgvs" in n or n.endswith(".data/scripts/hgvs") for n in names)

    # Importing hgvs_sh must make zero network requests even if HGVS_URL points to a closed port.
    env = dict(os.environ, HGVS_URL="http://127.0.0.1:1")
    proc = subprocess.run(
        [sys.executable, "-c", "import hgvs_sh"],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert proc.returncode == 0, f"Import failed or contacted network: {proc.stderr}"


def test_all_nine_functions_at_module_and_client_level_without_p_to_c() -> None:
    """Table row: Functions — 9 functions at module level & on Client, no p_to_c, one POST per single lookup."""
    import hgvs_sh as hgvs

    assert not hasattr(hgvs, "p_to_c")
    assert not hasattr(hgvs.Client, "p_to_c")

    with LoopbackServer() as server:
        hgvs.configure(url=server.url, assembly="GRCh38")

        # 1. info
        info_res = hgvs.info()
        assert info_res.version == SAMPLE_INFO["version"]
        assert info_res.limits.max_batch_size == 25
        assert len(server.calls) == 1
        assert server.calls[-1].method == "GET"
        assert server.calls[-1].path == "/info"

        # 2. parse
        p_res = hgvs.parse("NC_000001.11:g.942934A>T")
        assert p_res.hgvs == "NC_000001.11:g.942934A>T"
        assert server.calls[-1].path == "/parse"
        assert server.calls[-1].json_body == {"variant": "NC_000001.11:g.942934A>T"}

        # 3. validate
        v_res = hgvs.validate("NC_000001.11:g.942934A>T", assembly="GRCh38", check_ref=False)
        assert v_res.valid is True
        assert v_res.reference_ok is None
        assert server.calls[-1].json_body == {
            "variant": "NC_000001.11:g.942934A>T",
            "assembly": "GRCh38",
            "check_ref": False,
        }

        # 4. normalize
        n_res = hgvs.normalize("NC_000001.11:g.12722688_12722689delTT", shift="5prime")
        assert n_res.moved_by == -5
        assert n_res.allele_key.pos == 12722695
        assert server.calls[-1].json_body == {
            "variant": "NC_000001.11:g.12722688_12722689delTT",
            "assembly": "GRCh38",
            "shift": "5prime",
        }

        # 5. transcripts
        t_res = hgvs.transcripts("NC_000001.11:g.2000000C>T")
        assert t_res.names is not None and len(t_res.names) == 2
        assert t_res.names[0].label == "mane_select"
        assert server.calls[-1].json_body == {
            "variant": "NC_000001.11:g.2000000C>T",
            "assembly": "GRCh38",
        }

        with pytest.raises(TypeError, match="tx"):
            hgvs.g_to_c("NC_000007.14:g.140753336A>T", tx="NM_001374258.1")

        # 6. g_to_c
        g2c_res = hgvs.g_to_c(
            "NC_000007.14:g.140753336A>T",
            transcript="NM_004333.6",
            assembly="GRCh38",
            normalize=True,
        )
        assert g2c_res.transcript == "NM_004333.6"
        assert g2c_res.hgvs_c == "NM_004333.6:c.1799T>A"
        assert server.calls[-1].json_body == {
            "variant": "NC_000007.14:g.140753336A>T",
            "assembly": "GRCh38",
            "normalize": True,
            "transcript": "NM_004333.6",
        }

        # 7. c_to_g
        c2g_res = hgvs.c_to_g("NM_004333.6:c.1799T>A", in_par="X", normalize=True)
        assert c2g_res.allele_key.chrom == "X"
        assert server.calls[-1].json_body == {
            "variant": "NM_004333.6:c.1799T>A",
            "assembly": "GRCh38",
            "normalize": True,
            "in_par": "X",
        }

        # 8. c_to_p
        c2p_res = hgvs.c_to_p("NM_004333.6:c.1799T>A", three_letter=False, predicted=False)
        assert c2p_res.protein.hgvs_p == "NP_004324.2:p.V600E"
        assert server.calls[-1].json_body == {
            "variant": "NM_004333.6:c.1799T>A",
            "assembly": "GRCh38",
            "three_letter": False,
            "predicted": False,
        }

        # 9. annotate
        first_req = load_conformance("first-lookup/request.json")
        ann_res = hgvs.annotate(
            first_req["variant"],
            assembly=first_req["assembly"],
            transcripts=first_req["transcripts"],
            fields=first_req["fields"],
        )
        assert ann_res.to_dict() == load_conformance("first-lookup/response.json")
        assert server.calls[-1].json_body == first_req

        # Exactly 9 HTTP calls total (1 per single lookup, zero discovery calls).
        assert len(server.calls) == 9

        # Same 9 operations via isolated Client context manager.
        with hgvs.Client(url=server.url) as client:
            assert client.info().version == SAMPLE_INFO["version"]
            assert client.parse("NP_004324.2:p.(V600E)").hgvs == "NP_004324.2:p.(Val600Glu)"
            assert client.validate("NC_000001.11:g.942934A>T").valid is False
            assert client.normalize("NC_000001.11:g.12722688_12722689delTT").shift == "3prime"
            assert client.transcripts("NC_000001.11:g.2000000C>T").canonical.label == "mane_select"
            assert client.g_to_c("NC_000007.14:g.140753336A>T").transcript == "NM_004333.6"
            assert client.c_to_g("NM_004333.6:c.1799T>A").hgvs_g == "NC_000007.14:g.140753336A>T"
            assert client.c_to_p("NM_004333.6:c.1799T>A").codon == 600
            assert (
                client.annotate(
                    first_req["variant"],
                    transcripts=first_req["transcripts"],
                    fields=first_req["fields"],
                ).clinvar
                is not None
            )
        assert len(server.calls) == 18


def test_settings_precedence_and_isolation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Table row: Settings — configure(), Client(), with Client(), argument > env > profile > file > default."""
    import hgvs_sh as hgvs

    with LoopbackServer() as server_a, LoopbackServer() as server_b:
        cfg = tmp_path / "config.toml"
        cfg.write_text(
            f"""
url = "{server_a.url}"
assembly = "GRCh37"
profile = "clinvar_only"
fields = ["names.protein.hgvs_p"]
batch_size = 5
max_retries = 0

[profiles.clinvar_only]
assembly = "GRCh38"
fields = ["clinvar.records.variant_id"]
batch_size = 3

[profiles.both]
url = "{server_b.url}"
fields = ["names", "clinvar"]
""",
            encoding="utf-8",
        )

        # File + default profile ("clinvar_only"): uses server_a, GRCh38, clinvar.
        with hgvs.Client(config=str(cfg)) as c_file:
            res = c_file.annotate("NM_999999999.1:c.4G>A")
            assert res.assembly == "GRCh38"
            assert res.clinvar is not None
            assert res.names is None
        assert server_a.calls[-1].json_body == {
            "variant": "NM_999999999.1:c.4G>A",
            "assembly": "GRCh38",
            "transcripts": "canonical",
            "fields": ["clinvar.records.variant_id"],
        }

        # Environment overrides profile/file.
        monkeypatch.setenv("HGVS_CONFIG", str(cfg))
        monkeypatch.setenv("HGVS_PROFILE", "both")
        monkeypatch.setenv("HGVS_ASSEMBLY", "GRCh37")
        monkeypatch.setenv("HGVS_FIELDS", "clinvar.records.variant_id")
        with hgvs.Client() as c_env:
            c_env.annotate("NM_999999999.1:c.4G>A")
        assert server_b.calls[-1].json_body == {
            "variant": "NM_999999999.1:c.4G>A",
            "assembly": "GRCh37",
            "transcripts": "canonical",
            "fields": ["clinvar.records.variant_id"],
        }

        # Explicit Client arguments override env; isolated from module configure().
        hgvs.configure(url=server_a.url, assembly="GRCh38", fields=["names"])
        with hgvs.Client(
            url=server_b.url,
            assembly="GRCh38",
            fields=["names.protein.hgvs_p", "clinvar.records.classifications"],
        ) as c_arg:
            ann = c_arg.annotate("NM_999999999.1:c.4G>A")
            assert ann.clinvar is not None
            assert ann.clinvar.records is not None
            assert ann.clinvar.records[0].classifications is not None
            assert [c.text for c in ann.clinvar.records[0].classifications] == ["Pathogenic", None]

        # Module client stayed isolated on server_a with fields=["names"].
        hgvs.annotate("NM_999999999.1:c.4G>A")
        assert server_a.calls[-1].json_body["fields"] == ["names"]
        hgvs.configure()  # reset

        # Secret API key is refused locally without sending requests or leaking sentinel.
        sentinel = "super-secret-sentinel-value"
        monkeypatch.setenv("HGVS_API_KEY", sentinel)
        before_calls = len(server_a.calls)
        with pytest.raises(hgvs.ConfigError) as exc_info:
            hgvs.Client(url=server_a.url)
        assert sentinel not in str(exc_info.value)
        assert sentinel not in repr(exc_info.value)
        assert len(server_a.calls) == before_calls


def test_single_string_returns_result_or_raises() -> None:
    """Table row: One string — returns result, or raises typed error."""
    import hgvs_sh as hgvs

    with LoopbackServer() as server:
        with hgvs.Client(url=server.url) as client:
            ok = client.parse("NC_000001.11:g.942934A>T")
            assert isinstance(ok, hgvs.ParseResult)
            assert ok.ok is True

            with pytest.raises(hgvs.InvalidInputError) as exc_info:
                client.parse("not-hgvs")
            assert exc_info.value.code == "invalid_input"
            assert exc_info.value.message == "Check the HGVS syntax."
            assert exc_info.value.status == 422
            assert exc_info.value.request_id == "req-parse-bad"
            assert exc_info.value.details == {
                "parser_code": "hgvs.molecule.invalid",
                "span": {"end": 1, "start": 0},
            }


def test_iterable_of_strings_preserves_order_item_errors_and_empty_no_request() -> None:
    """Table row: Iterable of strings — list in input order, Result or ItemError with .ok, empty makes no request."""
    import hgvs_sh as hgvs

    with LoopbackServer() as server:
        with hgvs.Client(url=server.url) as client:
            # Empty list and empty generator make zero HTTP requests.
            assert client.parse([]) == []
            assert client.annotate(x for x in []) == []
            assert client.validate(()) == []
            assert len(server.calls) == 0

            # Mixed generator with duplicates preserves exact order and ItemError.
            inputs = ("NC_000001.11:g.942934A>T", "not-hgvs", "NC_000001.11:g.942934A>T")
            outcomes = client.parse(v for v in inputs)
            assert len(server.calls) == 1
            assert len(outcomes) == 3

            assert outcomes[0].ok is True
            assert isinstance(outcomes[0], hgvs.ParseResult)
            assert outcomes[0].hgvs == "NC_000001.11:g.942934A>T"

            assert outcomes[1].ok is False
            assert isinstance(outcomes[1], hgvs.ItemError)
            assert outcomes[1].error.code == "invalid_input"
            assert outcomes[1].error.message == "Check the HGVS syntax."
            assert outcomes[1].error.details == {
                "parser_code": "hgvs.molecule.invalid",
                "span": {"end": 1, "start": 0},
            }
            assert outcomes[1].error.request_id == "req-parse-bad"

            assert outcomes[2].ok is True
            assert outcomes[2] == outcomes[0]


def test_annotate_iter_reads_input_lazily_chunk_by_chunk() -> None:
    """Table row: annotate_iter(variants) — yields chunk by chunk and reads input only as fast as consumed."""
    import hgvs_sh as hgvs

    read_count = 0

    def lazy_variants() -> Any:
        nonlocal read_count
        for i in range(5):
            read_count += 1
            yield f"NM_999999999.1:c.{i + 1}G>A"

    with LoopbackServer() as server:
        with hgvs.Client(url=server.url, batch_size=2, parallel=1) as client:
            it = client.annotate_iter(
                lazy_variants(),
                transcripts="canonical",
                fields=["names", "clinvar"],
            )
            # Creating the iterator reads nothing and sends nothing.
            assert read_count == 0
            assert len(server.calls) == 0

            first = next(it)
            assert first.ok is True
            assert first.input == "NM_999999999.1:c.1G>A"
            assert read_count == 2, f"Expected only chunk 1 (2 items) read, got {read_count}"
            assert len(server.calls) == 1

            second = next(it)
            assert second.ok is True
            assert second.input == "NM_999999999.1:c.2G>A"
            assert read_count == 2, "Consuming buffered chunk 1 must not pull chunk 2 yet"
            assert len(server.calls) == 1

            third = next(it)
            assert third.ok is True
            assert third.input == "NM_999999999.1:c.3G>A"
            assert read_count == 4, f"Expected chunk 2 (4 total) read, got {read_count}"
            assert len(server.calls) == 2

            rest = list(it)
            assert len(rest) == 2
            assert read_count == 5
            assert len(server.calls) == 3

            # Empty iterator sends zero requests.
            assert list(client.annotate_iter([])) == []
            assert len(server.calls) == 3


def test_later_chunk_failure_carries_completed_and_first_unfinished() -> None:
    """Table row: A later chunk fails — raises with .completed and 1-based .first_unfinished."""
    import hgvs_sh as hgvs

    chunk1 = {
        "assembly": "GRCh38",
        "releases": {"clinvar": "synthetic"},
        "results": [
            {
                "status": "ok",
                "input": "v1",
                "hgvs_g": "NC_000001.11:g.1A>G",
                "clinvar": {"records": [{"variant_id": 101}]},
            },
            {
                "status": "error",
                "input": "v2",
                "error": {"code": "invalid_input", "message": "Bad input v2"},
            },
        ],
    }
    chunk2_err = ScriptedReply(
        status=503,
        body={"error": {"code": "service_unavailable", "message": "Backend down"}},
        headers={"X-Request-Id": "req-chunk-2"},
    )

    with LoopbackServer(replies=[ScriptedReply(200, chunk1), chunk2_err]) as server:
        with hgvs.Client(url=server.url, batch_size=2, parallel=1, max_retries=0) as client:
            with pytest.raises(hgvs.TransportError) as exc_info:
                client.annotate(["v1", "v2", "v3", "v4", "v5"], fields=["clinvar.records.variant_id"])
            exc = exc_info.value
            assert exc.status == 503
            assert exc.code == "service_unavailable"
            assert exc.request_id == "req-chunk-2"
            assert exc.first_unfinished == 3
            assert exc.completed is not None
            assert len(exc.completed) == 2
            assert exc.completed[0].ok is True
            assert exc.completed[0].input == "v1"
            assert exc.completed[1].ok is False
            assert isinstance(exc.completed[1], hgvs.ItemError)
            assert len(server.calls) == 2

    # Also verify annotate_iter reports 1-based first_unfinished when chunk 2 fails.
    with LoopbackServer(replies=[ScriptedReply(200, chunk1), chunk2_err]) as server:
        with hgvs.Client(url=server.url, batch_size=2, parallel=1, max_retries=0) as client:
            it = client.annotate_iter(["v1", "v2", "v3", "v4"], fields=["clinvar.records.variant_id"])
            got = [next(it), next(it)]
            assert len(got) == 2
            with pytest.raises(hgvs.TransportError) as exc_info:
                next(it)
            assert exc_info.value.first_unfinished == 3


def test_validate_on_bad_variant_returns_invalid_result_without_raising() -> None:
    """Table row: validate on a bad variant — returns ValidationResult(valid=False), never raises."""
    import hgvs_sh as hgvs

    with LoopbackServer() as server:
        with hgvs.Client(url=server.url) as client:
            mismatch = client.validate("NC_000001.11:g.942934A>T", check_ref=True)
            assert isinstance(mismatch, hgvs.ValidationResult)
            assert mismatch.valid is False
            assert mismatch.syntax_ok is True
            assert mismatch.reference_ok is False
            assert mismatch.expected_ref == "A"
            assert mismatch.observed_ref == "G"
            assert (mismatch.matching_assembly, mismatch.matching_name) == ("GRCh37", "NC_000001.10:g.942934A>T")
            assert len(mismatch.issues) == 1
            assert mismatch.issues[0].code == "reference_mismatch"

            bad_syntax = client.validate("not-hgvs", check_ref=True)
            assert isinstance(bad_syntax, hgvs.ValidationResult)
            assert bad_syntax.valid is False
            assert bad_syntax.syntax_ok is False
            assert bad_syntax.reference_ok is None
            assert bad_syntax.expected_ref is None
            assert bad_syntax.observed_ref is None
            assert (bad_syntax.matching_assembly, bad_syntax.matching_name) == (None, None)
            assert bad_syntax.issues[0].code == "invalid_input"


def test_results_are_frozen_dataclasses_with_repr_eq_pickle_and_json_to_dict() -> None:
    """Table row: Results — frozen dataclasses, JSON field names, repr, ==, pickle, to_dict() == CLI --json."""
    import hgvs_sh as hgvs

    with LoopbackServer() as server:
        with hgvs.Client(url=server.url) as client:
            results_and_expected: list[tuple[Any, dict[str, Any]]] = [
                (client.info(), SAMPLE_INFO),
                (
                    client.parse("NC_000001.11:g.942934A>T"),
                    load_conformance("parse/genomic.json"),
                ),
                (
                    client.parse("NP_004324.2:p.(V600E)"),
                    load_conformance("parse/protein.json"),
                ),
                (
                    client.validate("NC_000001.11:g.942934A>T", check_ref=True),
                    load_conformance("validate/mismatch.json"),
                ),
                (
                    client.normalize("NC_000001.11:g.12722688_12722689delTT", shift="3prime"),
                    SAMPLE_NORMALIZE_3PRIME,
                ),
                (
                    client.normalize("NC_000001.11:g.12722688_12722689delTT", shift="5prime"),
                    SAMPLE_NORMALIZE_5PRIME,
                ),
                (
                    client.transcripts("NC_000001.11:g.2000000C>T"),
                    load_conformance("transcripts/overlap.json"),
                ),
                (
                    client.g_to_c("NC_000007.14:g.140753336A>T"),
                    load_conformance("map/to-transcript.json"),
                ),
                (
                    client.c_to_g("NM_004333.6:c.1799T>A"),
                    load_conformance("map/to-genome.json"),
                ),
                (
                    client.c_to_p("NM_004333.6:c.1799T>A"),
                    load_conformance("map/protein.json"),
                ),
                (
                    client.annotate(
                        "NM_999999999.1:c.4G>A",
                        transcripts="canonical",
                        fields=["names", "clinvar"],
                    ),
                    load_conformance("first-lookup/response.json"),
                ),
            ]

            for res, expected in results_and_expected:
                assert is_dataclass(res), f"{type(res)} is not a dataclass"
                assert res.to_dict() == expected, f"to_dict mismatch for {type(res).__name__}"
                # repr contains class name and key data
                r_text = repr(res)
                assert type(res).__name__ in r_text
                # Equality and pickling round-trip
                restored = pickle.loads(pickle.dumps(res))
                assert restored == res
                assert restored.to_dict() == expected
                # Frozen: mutating any field raises FrozenInstanceError
                first_field = next(iter(res.__dataclass_fields__))
                with pytest.raises(FrozenInstanceError):
                    setattr(res, first_field, "mutated")

            # Also verify ClinVar no_match round-trips to_dict().
            no_match_reply = {
                "status": "ok",
                "assembly": "GRCh38",
                "releases": {"clinvar": "synthetic"},
                "input": "NM_999999999.1:c.4G>A",
                "hgvs_g": "NC_000007.14:g.140753336A>T",
                "clinvar": {"status": "no_match"},
            }
            with LoopbackServer(replies=[ScriptedReply(200, no_match_reply)]) as nm_srv:
                with hgvs.Client(url=nm_srv.url) as nm_client:
                    nm_res = nm_client.annotate("NM_999999999.1:c.4G>A", fields=["clinvar"])
                    assert nm_res.clinvar is not None
                    assert nm_res.clinvar.status == "no_match"
                    assert nm_res.to_dict() == no_match_reply


def test_protein_three_way_prediction_known_unknown_and_absent() -> None:
    """Table row: Protein answer — prediction is known/unknown/absent, hgvs_p is None when absent."""
    import hgvs_sh as hgvs

    c2p_known = load_conformance("map/protein.json")
    c2p_unknown = load_conformance("map/protein-unknown.json")
    c2p_splice = load_conformance("map/protein-splice-site.json")
    c2p_absent = load_conformance("map/protein-absent.json")
    ann_splice = load_conformance("annotate/no-clinvar-match.json")
    # What an older service says about the same two.
    ann_absent = json.loads(json.dumps(ann_splice))
    ann_absent["names"][0]["protein"] = {"prediction": "absent"}
    ann_unknown = {
        "status": "ok",
        "assembly": "GRCh38",
        "canonical_set": "mane",
        "releases": {"names": "2026-12-23"},
        "input": "NM_004333.6:c.1A>G",
        "hgvs_g": "NC_000007.14:g.140924703T>C",
        "names": [
            {
                "transcript": "NM_004333.6",
                "gene": "BRAF",
                "canonical": True,
                "hgvs_c": "NM_004333.6:c.1A>G",
                "protein": {"prediction": "unknown", "hgvs_p": "NP_004324.2:p.?"},
            }
        ],
        "names_available": 1,
    }

    replies = [
        ScriptedReply(200, c2p_known),
        ScriptedReply(200, c2p_unknown),
        ScriptedReply(200, c2p_splice),
        ScriptedReply(200, c2p_absent),
        ScriptedReply(200, ann_splice),
        ScriptedReply(200, ann_absent),
        ScriptedReply(200, ann_unknown),
    ]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            r_known = client.c_to_p("NM_004333.6:c.1799T>A")
            assert r_known.protein.prediction == "known"
            assert r_known.protein.hgvs_p == "NP_004324.2:p.(Val600Glu)"

            r_unknown = client.c_to_p("NM_004333.6:c.1A>G")
            assert r_unknown.protein.prediction == "unknown"
            assert r_unknown.protein.hgvs_p == "NP_004324.2:p.(Met1?)"
            assert r_unknown.consequence == "start_codon"
            assert r_unknown.to_dict() == c2p_unknown

            r_splice = client.c_to_p("NM_004333.6:c.1860+1G>A")
            assert r_splice.protein.prediction == "unknown"
            assert r_splice.protein.hgvs_p == "NP_004324.2:p.?"
            assert r_splice.consequence == "splice_donor"
            assert r_splice.so_terms == ["SO:0001575"]
            assert r_splice.to_dict() == c2p_splice

            r_absent = client.c_to_p("NM_004333.6:c.1860+20T>C")
            assert r_absent.protein.prediction == "absent"
            assert r_absent.protein.hgvs_p is None
            assert r_absent.consequence == "intronic"
            assert r_absent.so_terms == ["SO:0001627"]
            assert "hgvs_p" not in r_absent.protein.to_dict()
            assert r_absent.to_dict() == c2p_absent

            a_splice = client.annotate("NM_004333.6:c.1860+1G>A")
            assert a_splice.canonical is not None and a_splice.canonical.protein is not None
            assert a_splice.canonical.protein.prediction == "unknown"
            assert a_splice.to_dict() == ann_splice

            a_absent = client.annotate("NM_004333.6:c.1860+1G>A")
            assert a_absent.canonical is not None
            assert a_absent.canonical.protein is not None
            assert a_absent.canonical.protein.prediction == "absent"
            assert a_absent.canonical.protein.hgvs_p is None
            assert a_absent.to_dict() == ann_absent

            a_unknown = client.annotate("NM_004333.6:c.1A>G", fields=["names.protein.hgvs_p"])
            assert a_unknown.canonical is not None
            assert a_unknown.canonical.protein is not None
            assert a_unknown.canonical.protein.prediction == "unknown"
            assert a_unknown.canonical.protein.hgvs_p == "NP_004324.2:p.?"
            assert a_unknown.to_dict() == ann_unknown


@pytest.mark.parametrize(
    ("status", "code", "headers", "expected_cls_name"),
    [
        (422, "invalid_input", {}, "InvalidInputError"),
        (422, "unsupported_syntax", {}, "InvalidInputError"),
        (422, "reference_mismatch", {}, "ReferenceMismatchError"),
        (422, "not_found", {}, "NotFoundError"),
        (422, "limit_exceeded", {}, "LimitError"),
        (422, "limit.indel_span", {}, "LimitError"),
        (413, "body_too_large", {}, "LimitError"),
        (401, "auth_required", {}, "AuthError"),
        (403, "forbidden", {}, "AuthError"),
        (429, "rate_limited", {"Retry-After": "12"}, "RateLimitError"),
        (500, "internal_error", {}, "TransportError"),
        (503, "service_unavailable", {}, "TransportError"),
        (422, "ambiguous_transcript", {}, "HgvsError"),
    ],
)
def test_error_taxonomy_from_service(
    status: int,
    code: str,
    headers: dict[str, str],
    expected_cls_name: str,
) -> None:
    """Table rows: Exception taxonomy — every service error maps to its exact HgvsError subclass with all fields."""
    import hgvs_sh as hgvs

    expected_cls = getattr(hgvs, expected_cls_name)
    reply_headers = {"X-Request-Id": f"req-{code}", **headers}
    body = {
        "error": {
            "code": code,
            "message": f"Service said {code}",
            "details": {"field": "variant"},
            "new_field": {"depth": 1},
        },
        "beside_it": [1],
    }
    with LoopbackServer(replies=[ScriptedReply(status, body, headers=reply_headers)]) as server:
        with hgvs.Client(url=server.url, max_retries=0) as client:
            with pytest.raises(hgvs.HgvsError) as exc_info:
                client.parse("NC_000001.11:g.942934A>T")
            exc = exc_info.value
            assert type(exc) is expected_cls, f"Expected {expected_cls_name}, got {type(exc).__name__}"
            assert isinstance(exc, hgvs.HgvsError)
            assert exc.code == code
            assert f"Service said {code}" in exc.message
            assert exc.request_id == f"req-{code}"
            assert exc.status == status
            assert isinstance(exc.details, dict)
            assert exc.details["field"] == "variant"
            assert exc.more == pickle.loads(pickle.dumps(exc)).more == {"beside_it": [1], "error": {"new_field": {"depth": 1}}}
            if status == 429:
                assert exc.details["retry_after_seconds"] == 12


def test_errors_and_parts_pickled_by_older_version_load() -> None:
    """Pickles saved before `more` was added still load."""
    import base64
    import hgvs_sh as hgvs

    # Made by the version before `more` was added (protocol 4).
    old_error = base64.b64decode(
        "gASVvwAAAAAAAACMD2hndnNfc2guX2Vycm9yc5SMDl9yZWJ1aWxkX2Vycm9ylJOUKGgAjBFJbnZhbGlk"
        "SW5wdXRFcnJvcpSTlIwNaW52YWxpZF9pbnB1dJSMFkNoZWNrIHRoZSBIR1ZTIHN5bnRheC6UfZSMBWZp"
        "ZWxklIwHdmFyaWFudJRzjApyZXEtbWFpbi0xlE2mAYwpaHR0cHM6Ly9oZ3ZzLnNoL2RvY3MvZXJyb3Jz"
        "I2ludmFsaWRfaW5wdXSUTk50lFKULg=="
    )
    err = pickle.loads(old_error)
    assert type(err) is hgvs.InvalidInputError
    assert err.code == "invalid_input"
    assert err.message == "Check the HGVS syntax."
    assert err.details == {"field": "variant"}
    assert err.request_id == "req-main-1"
    assert err.status == 422
    assert err.docs_url == "https://hgvs.sh/docs/errors#invalid_input"
    assert err.completed is None
    assert err.first_unfinished is None
    assert err.more == {}

    old_key = base64.b64decode(
        "gASVUwAAAAAAAACMDmhndnNfc2guX3R5cGVzlIwJQWxsZWxlS2V5lJOUKYGUfZQojAVjaHJvbZSMATeU"
        "jANwb3OUSri5YwiMA3JlZpSMAUGUjANhbHSUjAFUlHViLg=="
    )
    key = pickle.loads(old_key)
    assert key == hgvs.AlleleKey("7", 140753336, "A", "T")
    assert key.more == {}
    assert key.to_dict() == {"chrom": "7", "pos": 140753336, "ref": "A", "alt": "T"}

    old_loc = base64.b64decode(
        "gASVUAAAAAAAAACMDmhndnNfc2guX3R5cGVzlIwMTmFtZUxvY2F0aW9ulJOUKYGUfZQojAZyZWdpb26U"
        "jARleG9ulIwGbnVtYmVylEsPjAV0b3RhbJRLEnViLg=="
    )
    loc = pickle.loads(old_loc)
    assert loc == hgvs.NameLocation(region="exon", number=15, total=18)
    assert loc.more == {}
    assert loc.to_dict() == {"region": "exon", "number": 15, "total": 18}

    old_search_unk = base64.b64decode(
        "gASVbwEAAAAAAACMDmhndnNfc2guX3R5cGVzlIwMU2VhcmNoUmVzdWx0lJOUKYGUfZQojAhhc3NlbWJs"
        "eZSMBkdSQ2gzOJSMCHJlbGVhc2VzlH2UjAVuYW1lc5SMATGUc4wFaW5wdXSUjAF4lIwNY2Fub25pY2Fs"
        "X3NldJROjARnZW5llE6MDmZpdHNfY2Fub25pY2FslE6MDWNhbm9uaWNhbF9oYXOUTowLb2xkZXJfY291"
        "bnSUTowHY2hhbmdlc5ROjAhyZWFkaW5nc5ROjAdyZWFkX2FzlE6MBmhndnNfZ5ROaAlOjA9uYW1lc19h"
        "dmFpbGFibGWUTowXZ2VuZXNfd2l0aG91dF9jYW5vbmljYWyUTowHY2xpbnZhcpROjARtb3JllH2UKGgO"
        "XZQojAFBlIwBQpRljAZmdXR1cmWUfZSMAXqUiHN1jAthbHNvX2xpc3RlZJROjBpzYW1lX251bWJlcl9v"
        "bl9vdGhlcl9idWlsZJROdWIu"
    )
    found = pickle.loads(old_search_unk)
    expected_unk = {
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"names": "1"},
        "input": "x",
        "gene": ["A", "B"],
        "future": {"z": True},
    }
    assert found.more == {"gene": ["A", "B"], "future": {"z": True}}
    assert found != hgvs.SearchResult(assembly="GRCh38", releases={"names": "1"}, input="x")
    assert found.to_dict() == expected_unk
    assert "more" not in found.to_dict()
    assert replace(found).to_dict() == expected_unk

    old_search_clean = base64.b64decode(
        "gASVbAEAAAAAAACMDmhndnNfc2guX3R5cGVzlIwMU2VhcmNoUmVzdWx0lJOUKYGUfZQojAhhc3NlbWJs"
        "eZSMBkdSQ2gzOJSMCHJlbGVhc2VzlH2UjAVuYW1lc5SMATGUc4wFaW5wdXSUjAF4lIwNY2Fub25pY2Fs"
        "X3NldJROjARnZW5llE6MDmZpdHNfY2Fub25pY2FslE6MDWNhbm9uaWNhbF9oYXOUTowLb2xkZXJfY291"
        "bnSUTowHY2hhbmdlc5ROjAhyZWFkaW5nc5ROjAdyZWFkX2FzlE6MBmhndnNfZ5SMG05DXzAwMDAwNy4x"
        "NDpnLjE0MDc1MzMzNkE+VJRoCV2UjA9uYW1lc19hdmFpbGFibGWUTowXZ2VuZXNfd2l0aG91dF9jYW5v"
        "bmljYWyUTowHY2xpbnZhcpROjARtb3JllH2UjAthbHNvX2xpc3RlZJROjBpzYW1lX251bWJlcl9vbl9v"
        "dGhlcl9idWlsZJROdWIu"
    )
    clean_search = pickle.loads(old_search_clean)
    assert clean_search.more == {}
    assert clean_search.to_dict() == {
        "status": "ok",
        "assembly": "GRCh38",
        "releases": {"names": "1"},
        "input": "x",
        "hgvs_g": "NC_000007.14:g.140753336A>T",
        "names": [],
    }
    assert "more" not in clean_search.to_dict()

    old_gene_origins = base64.b64decode(
        "gASVWgAAAAAAAACMDmhndnNfc2guX3R5cGVzlIwLR2VuZU9yaWdpbnOUk5QpgZR9lCiMB2NsaW52YXKU"
        "SwqMC3RyYW5zY3JpcHRzlEsCjARtb3JllH2UjAVleHRyYZRLAXN1Yi4="
    )
    origins = pickle.loads(old_gene_origins)
    assert origins.more == {"extra": 1}
    assert origins.to_dict() == {"clinvar": 10, "transcripts": 2, "extra": 1}
    assert asdict(origins)["more"] == {"extra": 1}
    assert any(f.name == "more" for f in fields(origins))


def test_a_refusal_names_the_other_build_that_fits() -> None:
    """The details name a genome build where the written base fits, and the message says it."""
    import hgvs_sh as hgvs

    said = "You wrote A. The reference here is T."
    details = {"expected_ref": "A", "observed_ref": "T", "matching_assembly": "GRCh37"}
    error = {"code": "reference_mismatch", "message": said, "details": details}
    with LoopbackServer(replies=[ScriptedReply(422, {"error": error})]) as server:
        with hgvs.Client(url=server.url) as client:
            with pytest.raises(hgvs.ReferenceMismatchError) as exc_info:
                client.annotate("chr7|140453136|A|T")
    assert exc_info.value.message == f"{said} It fits GRCh37. If you mean GRCh37, ask for that build."
    assert exc_info.value.details == details


def test_client_side_errors_config_limit_and_transport(tmp_path: Path) -> None:
    """Table rows: ConfigError, LimitError (oversized reply), TransportError (connection/timeout/broken reply)."""
    import hgvs_sh as hgvs

    # Bad URL -> ConfigError
    for bad_url in ("http://example.com", "ftp://hgvs.sh", "https://user:pass@hgvs.sh", "not-a-url"):
        with pytest.raises(hgvs.ConfigError) as exc_info:
            hgvs.Client(url=bad_url)
        assert exc_info.value.status is None
        assert exc_info.value.code
        assert exc_info.value.message
        assert exc_info.value.details is None
        assert exc_info.value.request_id is None

    # Bad config file, missing file, unknown profile, bad setting -> ConfigError
    bad_toml = tmp_path / "bad.toml"
    bad_toml.write_text('unknown_key = "nope"\n', encoding="utf-8")
    with pytest.raises(hgvs.ConfigError):
        hgvs.Client(url="http://127.0.0.1:9999", config=str(bad_toml))
    with pytest.raises(hgvs.ConfigError) as exc_info:
        hgvs.Client(url="http://127.0.0.1:9999", config=str(tmp_path / "missing.toml"))
    assert "missing.toml" in exc_info.value.message
    with pytest.raises(hgvs.ConfigError) as exc_info:
        hgvs.Client(url="http://127.0.0.1:9999", profile="does_not_exist")
    assert "does_not_exist" in exc_info.value.message
    with pytest.raises(hgvs.ConfigError) as exc_info:
        with LoopbackServer() as server, hgvs.Client(url=server.url, fields=["clnvar"]) as client:
            client.annotate("test")
    assert exc_info.value.code == "invalid_config"
    assert "clnvar" in exc_info.value.message and "clinvar" in exc_info.value.message
    with pytest.raises(hgvs.ConfigError):
        hgvs.Client(url="http://127.0.0.1:9999", assembly="hg19")
    with pytest.raises(hgvs.ConfigError):
        hgvs.Client(url="http://127.0.0.1:9999", batch_size=0)

    # Oversized reply body -> LimitError
    oversized = b'{"status":"ok"}' + (b" " * (8 * 1024 * 1024 + 512))
    with LoopbackServer(replies=[ScriptedReply(200, oversized)]) as server:
        with hgvs.Client(url=server.url, max_retries=0) as client:
            with pytest.raises(hgvs.LimitError) as exc_info:
                client.parse("NC_000001.11:g.942934A>T")
            assert exc_info.value.code == "response_too_large"
            assert exc_info.value.status == 200
    with LoopbackServer(replies=[ScriptedReply(200, oversized)]) as server:
        with hgvs.Client(url=server.url, batch_size=2, max_retries=0) as client:
            with pytest.raises(hgvs.LimitError) as exc_info:
                client.parse(["one", "two"])
            assert exc_info.value.code == "response_too_large"
            assert "Send fewer variants at once" in exc_info.value.message
            assert "batch_size" in exc_info.value.message
            assert "--batch-size" not in exc_info.value.message

    # Broken/non-JSON reply -> TransportError
    with LoopbackServer(replies=[ScriptedReply(200, "<html>broken</html>")]) as server:
        with hgvs.Client(url=server.url, max_retries=0) as client:
            with pytest.raises(hgvs.TransportError) as exc_info:
                client.parse("NC_000001.11:g.942934A>T")
            assert exc_info.value.status == 200
            assert "broken" not in exc_info.value.message

    # Timeout -> TransportError
    release = threading.Event()
    with LoopbackServer(
        replies=[ScriptedReply(200, load_conformance("parse/genomic.json"), on_request=lambda _: release.wait(2.0))]
    ) as server:
        try:
            with hgvs.Client(url=server.url, max_retries=0, timeout_ms=200) as client:
                with pytest.raises(hgvs.TransportError) as exc_info:
                    client.parse("NC_000001.11:g.942934A>T")
                assert exc_info.value.code == "timeout"
        finally:
            release.set()

    # Connection refused -> TransportError (bind and close ephemeral port)
    with LoopbackServer() as closed_server:
        dead_url = closed_server.url
    with hgvs.Client(url=dead_url, max_retries=0, timeout_ms=2000) as client:
        with pytest.raises(hgvs.TransportError) as exc_info:
            client.parse("NC_000001.11:g.942934A>T")
        assert exc_info.value.status is None


def test_other_threads_keep_running_while_call_waits() -> None:
    """Concurrency row 1: GIL is released during blocking I/O so other threads run freely."""
    import hgvs_sh as hgvs

    request_entered = threading.Event()
    worker_progressed = threading.Event()
    counter = 0

    def background_worker() -> None:
        nonlocal counter
        assert request_entered.wait(timeout=5.0)
        while counter < 20_000:
            counter += 1
        worker_progressed.set()

    def slow_handler(_: RecordedCall) -> ScriptedReply:
        request_entered.set()
        progressed = worker_progressed.wait(timeout=5.0)
        assert progressed, "Background Python thread was starved while HTTP call waited (GIL held!)"
        return ScriptedReply(200, load_conformance("parse/genomic.json"))

    worker = threading.Thread(target=background_worker)
    worker.start()
    try:
        with LoopbackServer(handler=slow_handler) as server:
            with hgvs.Client(url=server.url, timeout_ms=10_000) as client:
                res = client.parse("NC_000001.11:g.942934A>T")
                assert res.hgvs == "NC_000001.11:g.942934A>T"
    finally:
        request_entered.set()
        worker.join(timeout=5.0)

    assert counter >= 20_000


def test_ctrl_c_during_slow_call_raises_keyboard_interrupt_within_five_seconds() -> None:
    """Concurrency row 2: Ctrl-C (SIGINT) during a slow call raises KeyboardInterrupt within 5 seconds."""
    request_arrived = threading.Event()
    release_server = threading.Event()

    def hold_open(_: RecordedCall) -> ScriptedReply:
        request_arrived.set()
        release_server.wait(timeout=15.0)
        return ScriptedReply(200, load_conformance("parse/genomic.json"))

    script = """
import signal, sys
import hgvs_sh as hgvs

# Non-interactive CI runners may spawn jobs with SIGINT ignored (SIG_IGN);
# restore Python's standard Ctrl-C handler so SIGINT delivers KeyboardInterrupt.
signal.signal(signal.SIGINT, signal.default_int_handler)

url = sys.argv[1]
with hgvs.Client(url=url, timeout_ms=15000, max_retries=0) as client:
    try:
        client.parse("NC_000001.11:g.942934A>T")
        print("NO_INTERRUPT", flush=True)
        sys.exit(2)
    except KeyboardInterrupt:
        print("INTERRUPTED", flush=True)
        sys.exit(0)
"""

    with LoopbackServer(handler=hold_open) as server:
        proc = subprocess.Popen(
            [sys.executable, "-c", script, server.url], **CONSOLE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            assert request_arrived.wait(timeout=10.0), "Child process did not send request in time"
            interrupt(proc.pid)
            stdout, stderr = proc.communicate(timeout=5.0)
        finally:
            release_server.set()
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5.0)

    assert proc.returncode == 0, f"Expected KeyboardInterrupt exit 0, got {proc.returncode}; stdout={stdout!r}, stderr={stderr!r}"
    assert stdout.strip() == "INTERRUPTED", f"Unexpected stdout: {stdout!r}"


def test_ctrl_c_during_stalled_tls_handshake_raises_within_five_seconds() -> None:
    """Ctrl-C works before any HTTP response starts, including a stalled TLS handshake."""
    accepted = threading.Event()
    release = threading.Event()

    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", 0))
    srv.listen(5)
    port = srv.getsockname()[1]

    def accept_and_stall() -> None:
        srv.settimeout(10.0)
        try:
            conn, _ = srv.accept()
        except OSError:
            return
        with conn:
            accepted.set()
            release.wait(timeout=15.0)

    acceptor = threading.Thread(target=accept_and_stall, daemon=True)
    acceptor.start()

    script = """
import signal, sys
import hgvs_sh as hgvs

signal.signal(signal.SIGINT, signal.default_int_handler)
url = sys.argv[1]
with hgvs.Client(url=url, timeout_ms=15000, max_retries=0) as client:
    try:
        client.parse("NC_000001.11:g.942934A>T")
        print("NO_INTERRUPT", flush=True)
        sys.exit(2)
    except KeyboardInterrupt:
        print("INTERRUPTED", flush=True)
        sys.exit(0)
"""
    try:
        proc = subprocess.Popen(
            [sys.executable, "-c", script, f"https://127.0.0.1:{port}"], **CONSOLE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            assert accepted.wait(timeout=10.0), "Child did not connect for TLS handshake"
            interrupt(proc.pid)
            stdout, stderr = proc.communicate(timeout=5.0)
        finally:
            release.set()
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5.0)
    finally:
        srv.close()
        acceptor.join(timeout=5.0)

    assert proc.returncode == 0, f"Expected KeyboardInterrupt exit 0, got {proc.returncode}; stdout={stdout!r}, stderr={stderr!r}"
    assert stdout.strip() == "INTERRUPTED", f"Unexpected stdout: {stdout!r}"


def test_ctrl_c_does_not_start_another_retry_or_chunk() -> None:
    """After Ctrl-C, the background helper finishes its one request without another retry or chunk."""
    for reply_mode in ("retry_503", "next_chunk_200"):
        arrived = threading.Event()
        release = threading.Event()
        extra_call = threading.Event()
        call_count = 0

        def handler(call: RecordedCall) -> ScriptedReply:
            nonlocal call_count
            call_count += 1
            if call_count > 1:
                extra_call.set()
            arrived.set()
            release.wait(timeout=15.0)
            if reply_mode == "retry_503":
                return ScriptedReply(
                    status=503,
                    body={"error": {"code": "service_unavailable", "message": "Busy"}},
                )
            return conformance_handler(call)

        script = """
import signal, sys
import hgvs_sh as hgvs

signal.signal(signal.SIGINT, signal.default_int_handler)
url = sys.argv[1]
with hgvs.Client(url=url, batch_size=1, parallel=1, timeout_ms=15000, max_retries=2) as client:
    try:
        client.parse(["NC_000001.11:g.1001A>T", "NC_000001.11:g.1002A>T"])
        print("NO_INTERRUPT", flush=True)
        sys.exit(2)
    except KeyboardInterrupt:
        print("INTERRUPTED", flush=True)
        sys.stdin.read()
        sys.exit(0)
"""
        with LoopbackServer(handler=handler) as server:
            proc = subprocess.Popen(
                [sys.executable, "-c", script, server.url], **CONSOLE,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                assert arrived.wait(timeout=10.0), f"Child did not send request ({reply_mode})"
                sent_at = time.monotonic()
                interrupt(proc.pid)
                assert proc.stdout is not None
                line = proc.stdout.readline().strip()
                elapsed = time.monotonic() - sent_at
                assert line == "INTERRUPTED", f"Expected INTERRUPTED ({reply_mode}), got {line!r}"
                assert elapsed < 5.0, f"Ctrl-C took {elapsed:.3f}s ({reply_mode})"
                release.set()
                assert not extra_call.wait(timeout=0.5), (
                    f"Interrupted helper started another request in mode {reply_mode}"
                )
                _, stderr = proc.communicate(input="", timeout=5.0)
                assert proc.returncode == 0, f"Child failed ({reply_mode}): {stderr!r}"
                assert len(server.calls) == 1, (
                    f"Expected exactly 1 request in mode {reply_mode}, got {len(server.calls)}"
                )
            finally:
                release.set()
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=5.0)


def test_ctrl_c_on_main_thread_does_not_affect_worker_thread_on_same_client() -> None:
    """Item 3: SIGINT on the main thread raises KeyboardInterrupt there while workers on the same Client get their answers."""
    worker_variants = [
        "NC_000001.11:g.1001A>T",
        "NC_000001.11:g.1002A>T",
        "NC_000001.11:g.1003A>T",
    ]
    main_variant = "NC_000001.11:g.2000A>T"
    workers_arrived = threading.Barrier(len(worker_variants) + 1, timeout=10.0)
    main_arrived = threading.Event()
    release_workers = threading.Event()
    release_main = threading.Event()

    def handler(call: RecordedCall) -> ScriptedReply:
        variant = call.json_body["variant"]
        if variant == main_variant:
            main_arrived.set()
            release_main.wait(timeout=15.0)
            return conformance_handler(call)
        workers_arrived.wait()
        release_workers.wait(timeout=15.0)
        return conformance_handler(call)

    script = """
import json, signal, sys, threading
import hgvs_sh as hgvs

signal.signal(signal.SIGINT, signal.default_int_handler)
url = sys.argv[1]
worker_variants = json.loads(sys.argv[2])
main_variant = sys.argv[3]
worker_results = {}

with hgvs.Client(url=url, timeout_ms=15000, max_retries=0) as client:
    def run_worker(variant):
        try:
            res = client.parse(variant)
            worker_results[variant] = {"status": "ok", "hgvs": res.hgvs}
        except BaseException as exc:
            worker_results[variant] = {"status": "err", "error": f"{type(exc).__name__}: {exc}"}

    threads = [threading.Thread(target=run_worker, args=(v,)) for v in worker_variants]
    for t in threads:
        t.start()
    try:
        client.parse(main_variant)
        print("NO_INTERRUPT", flush=True)
        sys.exit(2)
    except KeyboardInterrupt:
        print("MAIN_INTERRUPTED", flush=True)
    for t in threads:
        t.join(timeout=10.0)
        assert not t.is_alive(), "Worker thread hung after main thread Ctrl-C"
    print("WORKERS:" + json.dumps(worker_results), flush=True)
"""
    with LoopbackServer(handler=handler) as server:
        proc = subprocess.Popen(
            [sys.executable, "-c", script, server.url, json.dumps(worker_variants), main_variant], **CONSOLE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            workers_arrived.wait()
            assert main_arrived.wait(timeout=10.0), "Main thread did not reach server"
            sent_at = time.monotonic()
            interrupt(proc.pid)
            assert proc.stdout is not None
            first_line = proc.stdout.readline().strip()
            elapsed = time.monotonic() - sent_at
            # Hold workers briefly after SIGINT so any signal leak would cancel them.
            release_workers.wait(timeout=0.2)
            release_workers.set()
            release_main.set()
            rest_out, stderr = proc.communicate(timeout=10.0)
        finally:
            release_workers.set()
            release_main.set()
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5.0)

    assert first_line == "MAIN_INTERRUPTED", (
        f"Expected MAIN_INTERRUPTED, got {first_line!r}; rest={rest_out!r}, stderr={stderr!r}"
    )
    assert elapsed < 5.0, f"Main thread KeyboardInterrupt took {elapsed:.3f}s (must be < 5.0s)"
    assert proc.returncode == 0, f"Child failed: rest={rest_out!r}, stderr={stderr!r}"
    worker_line = rest_out.strip()
    assert worker_line.startswith("WORKERS:"), f"Missing worker output: {rest_out!r}"
    worker_payload = json.loads(worker_line.removeprefix("WORKERS:"))
    expected = {v: {"status": "ok", "hgvs": v} for v in worker_variants}
    assert worker_payload == expected, f"Worker threads disrupted by main thread Ctrl-C: {worker_payload}"


@pytest.mark.skipif(
    sys.platform != "linux",
    reason="Python documents multiprocessing fork as unsafe on macOS; fork test runs on Linux only",
)
def test_multiprocessing_fork_opens_its_own_connection() -> None:
    """Concurrency row 3: multiprocessing with fork never reuses the parent's connection."""
    script = """
import faulthandler
import multiprocessing
import os
import sys
import hgvs_sh as hgvs

faulthandler.enable()
url = sys.argv[1]
ctx = multiprocessing.get_context("fork")

def worker(client, use_module, variant, queue):
    try:
        res = hgvs.parse(variant) if use_module else client.parse(variant)
        queue.put(("ok", res.hgvs, os.getpid()))
    except BaseException as exc:
        queue.put(("err", f"{type(exc).__name__}: {exc}", os.getpid()))

with hgvs.Client(url=url) as client:
    assert client.parse("NC_000001.11:g.942934A>T").hgvs == "NC_000001.11:g.942934A>T"
    assert client.parse("NC_000001.11:g.942934A>T").hgvs == "NC_000001.11:g.942934A>T"

    q = ctx.Queue()
    child = ctx.Process(target=worker, args=(client, False, "NP_004324.2:p.(V600E)", q))
    child.start()
    child.join(timeout=15.0)
    assert child.exitcode == 0, f"child exit {child.exitcode}"
    status, payload, child_pid = q.get(timeout=5.0)
    assert status == "ok", f"child failed: {payload}"
    assert child_pid != os.getpid()
    assert payload == "NP_004324.2:p.(Val600Glu)"

    assert client.parse("NC_000001.11:g.942934A>T").hgvs == "NC_000001.11:g.942934A>T"

    hgvs.configure(url=url)
    assert hgvs.parse("NC_000001.11:g.942934A>T").hgvs == "NC_000001.11:g.942934A>T"

    q2 = ctx.Queue()
    child2 = ctx.Process(target=worker, args=(None, True, "NP_004324.2:p.(V600E)", q2))
    child2.start()
    child2.join(timeout=15.0)
    assert child2.exitcode == 0, f"child2 exit {child2.exitcode}"
    status2, payload2, _ = q2.get(timeout=5.0)
    assert status2 == "ok", f"module child failed: {payload2}"
    assert payload2 == "NP_004324.2:p.(Val600Glu)"
"""
    with LoopbackServer() as server:
        proc = subprocess.run(
            [sys.executable, "-c", script, server.url], **CONSOLE,
            capture_output=True,
            text=True,
            timeout=30.0,
            check=False,
        )
        assert proc.returncode == 0, f"fork test failed: stdout={proc.stdout!r}, stderr={proc.stderr!r}"
        assert len(server.calls) == 6
        parent_port_1 = server.calls[0].client_port
        assert server.calls[1].client_port == parent_port_1, "Parent should reuse its keep-alive socket before fork"
        child_port = server.calls[2].client_port
        assert child_port != parent_port_1, f"Forked child reused parent port {parent_port_1}"
        mod_parent_port = server.calls[4].client_port
        mod_child_port = server.calls[5].client_port
        assert mod_child_port != mod_parent_port, f"Forked module child reused parent port {mod_parent_port}"


def test_one_client_used_concurrently_by_several_threads() -> None:
    """Concurrency row 4: One Client shared across threads gives each thread its own answer."""
    import hgvs_sh as hgvs

    thread_count = 8
    barrier = threading.Barrier(thread_count, timeout=10.0)

    def concurrent_handler(call: RecordedCall) -> ScriptedReply:
        # Hold all threads in flight simultaneously before answering.
        barrier.wait()
        return conformance_handler(call)

    results: dict[int, str] = {}
    errors: list[BaseException] = []

    with LoopbackServer(handler=concurrent_handler) as server:
        with hgvs.Client(url=server.url, timeout_ms=15_000) as client:

            def worker(idx: int) -> None:
                variant = f"NC_000001.11:g.{1000 + idx}A>T"
                try:
                    res = client.parse(variant)
                    results[idx] = res.hgvs
                except BaseException as exc:  # noqa: BLE001
                    errors.append(exc)

            threads = [threading.Thread(target=worker, args=(i,)) for i in range(thread_count)]
            for t in threads:
                t.start()
            for t in threads:
                t.join(timeout=15.0)

    assert not errors, f"Threaded client errors: {errors}"
    assert len(results) == thread_count
    for i in range(thread_count):
        assert results[i] == f"NC_000001.11:g.{1000 + i}A>T"


def test_readme_examples_run_against_loopback_server(monkeypatch: pytest.MonkeyPatch) -> None:
    """Proof: Run every Python example of the package's two pages against the loopback server."""
    import hgvs_sh as hgvs

    with LoopbackServer() as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        for page in ("sdk/python/README.md", "docs/python.md"):
            text = (repo_root() / page).read_text(encoding="utf-8")
            blocks = re.findall(r"```python\n(.*?)```", text, flags=re.DOTALL)
            assert blocks, f"No python examples found in {page}"
            for idx, code in enumerate(blocks):
                hgvs.configure(url=server.url)
                namespace: dict[str, Any] = {}
                exec(compile(code, f"{page}#example-{idx}", "exec"), namespace)  # noqa: S102


def test_same_settings_file_produces_identical_requests_across_cli_prompt_and_python(
    tmp_path: Path,
) -> None:
    """Proof: One settings file sends identical requests from the CLI, the prompt, and Python."""
    import hgvs_sh as hgvs

    cli_binary = os.environ.get("HGVS_TEST_BINARY")
    assert cli_binary and Path(cli_binary).is_file(), "HGVS_TEST_BINARY must point to built hgvs CLI"

    with LoopbackServer() as server:
        cfg = tmp_path / "shared.toml"
        cfg.write_text(
            f"""
url = "{server.url}"
assembly = "GRCh38"
batch_size = 2
fields = ["names.protein.hgvs_p"]
max_retries = 1
timeout_ms = 5000
profile = "shared"

[profiles.shared]
assembly = "GRCh37"
parallel = 1
batch_size = 2
fields = ["clinvar.records.variant_id"]
""",
            encoding="utf-8",
        )
        clean_env = {"PATH": os.environ.get("PATH", ""), "HGVS_API_KEY": ""}
        if os.name == "nt":
            clean_env["SystemRoot"] = os.environ["SystemRoot"]
        variants = ["NM_999999999.1:c.4G>A", "NM_999999999.1:c.5A>T", "NM_999999999.1:c.6C>G"]
        genomic = "NC_000001.11:g.2000000C>T"

        # 1. Command line
        before_cli = len(server.calls)
        cli_ann = subprocess.run(
            [cli_binary, "--config", str(cfg), "--json", "annotate", *variants],
            env=clean_env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert cli_ann.returncode == 0, f"CLI annotate failed: {cli_ann.stderr}"
        cli_tx = subprocess.run(
            [cli_binary, "--config", str(cfg), "--json", "transcripts", genomic],
            env=clean_env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert cli_tx.returncode == 0, f"CLI transcripts failed: {cli_tx.stderr}"
        cli_calls = [(c.method, c.path, c.json_body) for c in server.calls[before_cli:]]

        # 2. Interactive prompt
        before_shell = len(server.calls)
        shell_stdin = f"{' '.join(variants)}\ntranscripts {genomic}\n:quit\n"
        shell_proc = subprocess.run(
            [cli_binary, "--config", str(cfg), "shell", "--force-interactive"],
            input=shell_stdin,
            env=clean_env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert shell_proc.returncode == 0, f"Shell failed: {shell_proc.stderr}"
        shell_calls = [(c.method, c.path, c.json_body) for c in server.calls[before_shell:]]

        # 3. Python client
        before_py = len(server.calls)
        with hgvs.Client(config=str(cfg)) as client:
            client.annotate(variants)
            client.transcripts(genomic)
        py_calls = [(c.method, c.path, c.json_body) for c in server.calls[before_py:]]

        expected = [
            (
                "POST",
                "/annotate",
                {
                    "variants": variants[:2],
                    "assembly": "GRCh37",
                    "transcripts": "canonical",
                    "fields": ["clinvar.records.variant_id"],
                },
            ),
            (
                "POST",
                "/annotate",
                {
                    "variants": variants[2:],
                    "assembly": "GRCh37",
                    "transcripts": "canonical",
                    "fields": ["clinvar.records.variant_id"],
                },
            ),
            (
                "POST",
                "/transcripts",
                {
                    "variant": genomic,
                    "assembly": "GRCh37",
                },
            ),
        ]
        assert cli_calls == expected
        assert shell_calls == expected
        assert py_calls == expected


def test_info_per_build_capabilities_and_refusals() -> None:
    """ServiceInfo exposes per-build capabilities and refuses old or inconsistent shapes."""
    import copy
    import pickle

    import hgvs_sh as hgvs

    one_build = load_conformance("info/one-build.json")
    two_equal = load_conformance("info/two-equal-builds.json")
    two_builds = load_conformance("info/two-builds.json")

    old_flat: dict[str, Any] = {
        "version": "0.1.0",
        "assemblies": ["GRCh38", "GRCh37"],
        "sources": ["names", "clinvar"],
        "fields": ["names.protein.hgvs_p", "clinvar.records.variant_id"],
        "releases": {"names": "2026-12-23", "clinvar": "2026_May"},
        "catalogs": ["refseq"],
        "transcript_ranking": True,
        "transports": ["json"],
        "limits": one_build["limits"],
    }
    repeated = copy.deepcopy(two_equal)
    repeated["assemblies"][1]["name"] = "GRCh38"

    empty_list = copy.deepcopy(one_build)
    empty_list["assemblies"] = []

    missing_source = copy.deepcopy(two_builds)
    missing_source["assemblies"][1]["fields"] = ["names.protein.hgvs_p", "clinvar.records.variant_id"]

    replies = [
        ScriptedReply(200, one_build),
        ScriptedReply(200, two_equal),
        ScriptedReply(200, two_builds),
        ScriptedReply(200, old_flat),
        ScriptedReply(200, repeated),
        ScriptedReply(200, empty_list),
        ScriptedReply(200, missing_source),
    ]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            res_one = client.info()
            assert len(res_one.assemblies) == 1
            assert isinstance(res_one.assemblies[0], hgvs.AssemblyInfo)
            assert res_one.assemblies[0].name == "GRCh38"
            assert res_one.assemblies[0].sources == ["names", "clinvar"]
            assert res_one.assemblies[0].transcript_ranking is True
            assert res_one.to_dict() == one_build
            assert pickle.loads(pickle.dumps(res_one)) == res_one

            res_equal = client.info()
            assert [a.name for a in res_equal.assemblies] == ["GRCh38", "GRCh37"]
            assert res_equal.assemblies[0].sources == res_equal.assemblies[1].sources
            assert res_equal.assemblies[0].transcript_ranking is True
            assert res_equal.assemblies[1].transcript_ranking is True
            assert res_equal.to_dict() == two_equal

            res_diff = client.info()
            assert [a.name for a in res_diff.assemblies] == ["GRCh38", "GRCh37"]
            assert res_diff.assemblies[0].sources == ["names", "clinvar"]
            assert res_diff.assemblies[0].transcript_ranking is True
            assert res_diff.assemblies[1].sources == ["names"]
            assert res_diff.assemblies[1].fields == ["names.protein.hgvs_p"]
            assert res_diff.assemblies[1].releases == {"names": "2026-12-23"}
            assert res_diff.assemblies[1].transcript_ranking is False
            assert res_diff.to_dict() == two_builds

            for label in ("old_flat", "repeated_build_name", "empty_list", "missing_source"):
                with pytest.raises(hgvs.TransportError) as exc_info:
                    client.info()
                assert exc_info.value.code == "invalid_response", label


def test_consequence_so_terms_and_transcript_limit() -> None:
    """The service may add these fields. An empty list of terms is not a missing one."""
    import pickle

    import hgvs_sh as hgvs

    single = load_conformance("annotate/consequence.json")
    batch = load_conformance("annotate/consequence-batch.json")
    # Nobody can predict this protein, so the service leaves both fields out.
    without = load_conformance("annotate/protein-refused.json")
    limits = load_conformance("info/max-transcripts.json")
    one_build = load_conformance("info/one-build.json")
    replies = [ScriptedReply(200, body) for body in (single, batch, without, limits, one_build)]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            result = client.annotate(single["input"], fields=["names"])
            assert result.to_dict() == single
            assert result.names is not None
            assert [row.consequence for row in result.names] == [
                "synonymous",
                "synonymous",
                "noncoding",
            ]
            assert result.names[2].so_terms == ["SO:0001619"]

            rows = client.annotate([row["input"] for row in batch["results"]], fields=["names"])
            metadata = {k: v for k, v in batch.items() if k != "results"}
            assert [row.to_dict() for row in rows] == [
                {**metadata, **row} for row in batch["results"]
            ]
            start = rows[2]
            assert isinstance(start, hgvs.AnnotationResult) and start.canonical is not None
            assert start.canonical.consequence == "start_codon"
            assert start.canonical.so_terms == []
            assert pickle.loads(pickle.dumps(start)) == start

            plain = client.annotate(without["input"], fields=["names"])
            assert plain.to_dict() == without
            assert plain.names is not None
            assert (plain.names[0].consequence, plain.names[0].so_terms) == (None, None)

            info = client.info()
            assert info.to_dict() == limits
            assert info.limits.max_transcripts == 100
            assert client.info().limits.max_transcripts is None


def _apply_mutation(root: Any, op: str, path: list[Any], value: Any) -> Any:
    if op == "none":
        return root
    cursor = root
    for seg in path[:-1]:
        cursor = cursor[seg]
    last = path[-1]
    if op == "set":
        cursor[last] = value
    elif op == "delete":
        del cursor[last]
    else:
        raise AssertionError(f"Unsupported mutation op: {op}")
    return root


def test_one_call_annotate_conformance() -> None:
    """Shared annotation records expose canonical and chosen_version."""
    import hgvs_sh as hgvs

    one_gene = load_conformance("annotate/one-gene.json")
    two_genes = load_conformance("annotate/two-genes.json")
    no_canonical = load_conformance("annotate/no-canonical.json")
    all_tx = load_conformance("annotate/all-transcripts.json")
    unplaced = load_conformance("annotate/unplaced-row.json")
    protein_refused = load_conformance("annotate/protein-refused.json")
    no_clinvar = load_conformance("annotate/no-clinvar-match.json")
    names_only = load_conformance("annotate/names-only.json")
    clinvar_only = load_conformance("annotate/clinvar-only.json")
    deep_path = load_conformance("annotate/deep-path.json")
    chosen_ver = load_conformance("annotate/chosen-version.json")
    non_overlap = load_conformance("annotate/non-overlapping-list.json")
    mixed_batch = load_conformance("annotate/mixed-batch.json")

    replies = [
        ScriptedReply(200, one_gene),
        ScriptedReply(200, two_genes),
        ScriptedReply(200, no_canonical),
        ScriptedReply(200, all_tx),
        ScriptedReply(200, unplaced),
        ScriptedReply(200, protein_refused),
        ScriptedReply(200, no_clinvar),
        ScriptedReply(200, names_only),
        ScriptedReply(200, clinvar_only),
        ScriptedReply(200, deep_path),
        ScriptedReply(200, chosen_ver),
        ScriptedReply(200, non_overlap),
        ScriptedReply(200, mixed_batch),
    ]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            r1 = client.annotate("chr7|140753336|A|T")
            assert r1.to_dict() == one_gene
            assert r1.canonical is not None
            assert r1.canonical.transcript == "NM_004333.6"
            assert r1.clinvar is not None and r1.clinvar.records is not None
            assert type(r1.clinvar.records[0].variant_id) is int
            assert r1.clinvar.records[0].variant_id == 13961

            r2 = client.annotate("NC_000001.11:g.1000000A>G")
            assert r2.to_dict() == two_genes
            assert r2.canonical is None  # two genes each have a canonical row

            r3 = client.annotate("NC_000015.10:g.23363682T>C")
            assert r3.to_dict() == no_canonical
            assert r3.canonical is None
            assert r3.names is not None and len(r3.names) == 3
            assert all(row.canonical is False for row in r3.names)
            assert r3.genes_without_canonical == ["GOLGA8S"]

            r4 = client.annotate("NC_000013.11:g.32340301del", transcripts="all")
            assert r4.to_dict() == all_tx
            assert r4.canonical is not None and r4.canonical.transcript == "NM_000059.4"
            assert r4.names is not None and len(r4.names) == 2

            r5 = client.annotate(
                "chr7|140753336|A|T", transcripts=["NM_004333.6", "NM_900000003.1"]
            )
            assert r5.to_dict() == unplaced
            assert r5.names is not None and r5.names[1].hgvs_c is None
            assert r5.names[1].error is not None and r5.names[1].error.code == "placement_failed"

            r_ref = client.annotate("NC_000009.12:g.133257521T>C", fields=["names"])
            assert r_ref.to_dict() == protein_refused
            assert r_ref.canonical is None and r_ref.names is not None
            refused = r_ref.names[0].protein
            assert refused is not None and refused.prediction == "refused"
            assert refused.hgvs_p is None
            assert refused.error is not None and refused.error.code == "other_bases"
            assert "more or fewer bases" in refused.error.message

            r6 = client.annotate("NM_004333.6:c.1860+1G>A")
            assert r6.to_dict() == no_clinvar
            assert r6.clinvar is not None and r6.clinvar.status == "no_match"

            r7 = client.annotate("chr7|140753336|A|T", fields=["names"])
            assert r7.to_dict() == names_only
            assert r7.clinvar is None  # unasked part is None, distinct from no_match

            r8 = client.annotate("chr7|140753336|A|T", fields=["clinvar"])
            assert r8.to_dict() == clinvar_only
            assert r8.names is None and r8.names_available is None and r8.canonical_set is None

            r9 = client.annotate(
                "chr7|140753336|A|T",
                fields=["names.gene", "clinvar.records.classifications.kind"],
            )
            assert r9.to_dict() == deep_path
            assert r9.canonical is not None
            assert r9.canonical.catalog is None and r9.canonical.strand is None

            r10 = client.annotate("NC_000013.11:g.32340301del")
            assert r10.to_dict() == chosen_ver
            assert r10.canonical is not None
            assert r10.canonical.transcript == "NM_000059.3"
            assert r10.canonical.chosen_version == "NM_000059.4"

            r11 = client.annotate(
                "NC_000001.11:g.2577208A>T",
                transcripts=["NR_121638.1", "NM_004333.6"],
                fields=["names"],
            )
            assert r11.to_dict() == non_overlap
            assert r11.names is not None and len(r11.names) == 2
            assert r11.names_available == 1
            assert r11.genes_without_canonical == ["LOC100996583"]

            r12 = client.annotate(["chr7|140753336|A|T", "NC_000001.11:g.942934A>T"])
            assert len(r12) == 2
            assert r12[0].ok is True
            assert isinstance(r12[0], hgvs.AnnotationResult)
            assert r12[0].clinvar is not None and r12[0].clinvar.records is not None
            assert r12[0].clinvar.records[0].classifications is not None
            assert [(c.kind, c.text) for c in r12[0].clinvar.records[0].classifications] == [
                ("germline", "Conflicting classifications of pathogenicity"),
                ("somatic_clinical_impact", "Tier I - Strong"),
                ("oncogenicity", "Oncogenic"),
            ]
            assert r12[1].ok is False and isinstance(r12[1], hgvs.ItemError)
            assert r12[1].error.code == "reference_mismatch"


def test_clinvar_conditions_and_submissions() -> None:
    """Each list comes only when named. An empty list is not a missing one."""
    import pickle

    import hgvs_sh as hgvs

    conditions, submissions = "clinvar.records.conditions", "clinvar.records.submissions"
    single = load_conformance("annotate/clinvar-evidence.json")
    batch = load_conformance("annotate/clinvar-evidence-batch.json")
    plain = load_conformance("annotate/clinvar-only.json")
    replies = [ScriptedReply(200, body) for body in (single, batch, plain)]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            result = client.annotate(single["input"], fields=[conditions, submissions])
            assert result.to_dict() == single
            assert result.clinvar is not None and result.clinvar.records is not None
            record = result.clinvar.records[0]
            assert record.conditions is not None and record.submissions is not None
            assert record.conditions[2].names == ["Giant cell glioblastoma"]
            assert record.submissions[1].classifications[0].text == "Tier II - Potential"
            assert pickle.loads(pickle.dumps(result)) == result

            inputs = [row["input"] for row in batch["results"]]
            rows = client.annotate(inputs, fields=[conditions, submissions])
            metadata = {k: v for k, v in batch.items() if k != "results"}
            assert [row.to_dict() for row in rows] == [
                {**metadata, **row} for row in batch["results"]
            ]
            assert rows[1].clinvar.records[0].submissions == []
            assert rows[1].clinvar.records[1].submissions[0].submitter is None
            assert rows[1].clinvar.records[1].submissions[0].conditions == []
            assert rows[1].clinvar.records[1].submissions[1].conditions is None

            left_out = client.annotate(plain["input"], fields=["clinvar"])
            assert left_out.clinvar is not None and left_out.clinvar.records is not None
            assert left_out.clinvar.records[0].conditions is None
            assert left_out.clinvar.records[0].submissions is None


def test_gnomad_keeps_its_four_answers_apart() -> None:
    """Each count comes only when asked for. A count of zero is not a missing one."""
    import pickle

    import hgvs_sh as hgvs

    single = load_conformance("annotate/gnomad.json")
    batch = load_conformance("annotate/gnomad-batch.json")
    plain = load_conformance("annotate/clinvar-only.json")
    replies = [ScriptedReply(200, body) for body in (single, batch, plain)]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            result = client.annotate(single["input"], fields=["gnomad"])
            assert result.to_dict() == single
            common = result.gnomad
            assert common is not None and common.highest is not None and common.groups is not None
            assert (common.status, common.allele_count, common.homozygotes) == ("seen", 18037, 57)
            assert (common.highest.group, common.highest.frequency) == ("nfe", 0.0149816)
            assert common.hemizygotes is None
            assert common.groups[0].hemizygotes is None
            assert pickle.loads(pickle.dumps(result)) == result

            inputs = [row["input"] for row in batch["results"]]
            rows = client.annotate(inputs, fields=["gnomad"])
            zero, not_seen, not_covered, on_x = [row.gnomad for row in rows]
            assert [answer.status for answer in (zero, not_seen, not_covered, on_x)] == [
                "zero",
                "not_seen",
                "not_covered",
                "seen",
            ]
            assert (zero.allele_count, zero.frequency) == (0, 0.0)
            assert zero.highest is None and zero.warnings == ["AC0"]
            assert not_seen.to_dict() == {"status": "not_seen"}
            assert not_covered.to_dict() == batch["results"][2]["gnomad"]
            assert on_x.to_dict() == batch["results"][3]["gnomad"]
            assert (on_x.homozygotes, on_x.hemizygotes) == (8, 206)

            assert client.annotate(plain["input"], fields=["clinvar"]).gnomad is None


def test_shared_refusals() -> None:
    import hgvs_sh as hgvs

    refusals = load_conformance("annotate/refusals.json")
    assert isinstance(refusals, list) and len(refusals) > 0
    bad_bodies = [
        _apply_mutation(
            load_conformance(
                entry["fixture"] if "/" in entry["fixture"] else f"annotate/{entry['fixture']}"
            ),
            entry["op"],
            entry.get("path", []),
            entry.get("value"),
        )
        for entry in refusals
    ]
    with LoopbackServer(replies=[ScriptedReply(200, body) for body in bad_bodies]) as server:
        with hgvs.Client(url=server.url) as client:
            for entry in refusals:
                operation = entry.get("operation", "annotate").replace("-", "_")
                kwargs = dict(entry["request"])
                if "variants" in kwargs:
                    kwargs["variant"] = kwargs.pop("variants")
                with pytest.raises(hgvs.TransportError) as exc_info:
                    getattr(client, operation)(**kwargs)
                assert exc_info.value.code == "invalid_response", entry["name"]


def _ask(client: Any, entry: dict[str, Any]) -> Any:
    kwargs = dict(entry["request"])
    if "variants" in kwargs:
        kwargs["variant"] = kwargs.pop("variants")
    return getattr(client, entry["operation"].replace("-", "_"))(**kwargs)


def _good_and_changed(entry: dict[str, Any]) -> list[ScriptedReply]:
    good = load_conformance(entry["fixture"])
    changed = _apply_mutation(
        load_conformance(entry["fixture"]), entry.get("op", "set"), entry["path"], entry.get("value")
    )
    return [ScriptedReply(200, good), ScriptedReply(200, changed)]


def _with_the_field(good: Any, entry: dict[str, Any]) -> Any:
    """The good answer as plain data, with the added field where the service put it."""
    first, *rest = entry["path"]
    if not isinstance(good, list):
        return _apply_mutation(good.to_dict(), "set", entry["path"], entry["value"])
    rows = [row.to_dict() for row in good]
    if first == "results":
        _apply_mutation(rows[rest[0]], "set", rest[1:], entry["value"])
        return rows
    if not rest:
        # Each answer of a list has what stands beside the list, in an object of its own.
        return [{**row, "envelope": {first: entry["value"]}} for row in rows]
    return [
        _apply_mutation(row, "set", entry["path"], entry["value"]) if row["status"] == "ok" else row
        for row in rows
    ]


def test_an_added_field_is_in_the_answer_and_changes_nothing_else() -> None:
    import hgvs_sh as hgvs

    table: Any = load_conformance("additions/extra-fields.json")
    assert table
    replies = [reply for entry in table for reply in _good_and_changed(entry)]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            wrong = []
            for entry in table:
                good = _ask(client, entry)
                newer = _ask(client, entry)
                plain = [row.to_dict() for row in newer] if isinstance(newer, list) else newer.to_dict()
                if plain != _with_the_field(good, entry):
                    wrong.append(entry["name"])
            assert not wrong, f"{len(wrong)} wrong: {wrong}"


def test_an_unfamiliar_value_fails_only_its_own_row() -> None:
    import hgvs_sh as hgvs

    table: Any = load_conformance("additions/unknown-values.json")
    assert table
    replies = [reply for entry in table for reply in _good_and_changed(entry)]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            for entry in table:
                name = entry["name"]
                expected = _ask(client, entry)
                if "row" not in entry:
                    with pytest.raises(hgvs.TransportError) as exc_info:
                        _ask(client, entry)
                    assert exc_info.value.code == "invalid_response", name
                    assert exc_info.value.message == entry["message"], name
                    continue
                rows = _ask(client, entry)
                failed = rows[entry["row"]]
                assert isinstance(failed, hgvs.ItemError), name
                assert failed.input == entry["request"]["variants"][entry["row"]], name
                assert failed.error.code == "invalid_response", name
                assert failed.error.message == entry["message"], name
                expected[entry["row"]] = failed
                assert rows == expected, name


def test_unversioned_transcript_refused_before_sending_any_request() -> None:
    import hgvs_sh as hgvs

    with LoopbackServer(replies=[]) as server:
        with hgvs.Client(url=server.url) as client:
            with pytest.raises(hgvs.ConfigError) as exc_info:
                client.annotate("chr7|140753336|A|T", transcripts=["NM_004333"])
            assert exc_info.value.code == "invalid_config"
            assert (
                exc_info.value.message
                == "Give each transcript with its version, such as NM_004333.6."
            )
            assert len(server.calls) == 0



@pytest.mark.parametrize(
    ("operation", "fixture"),
    [
        ("parse", "parse/mixed-batch.json"),
        ("validate", "validate/mixed-batch.json"),
        ("normalize", "normalize/mixed-batch.json"),
        ("transcripts", "transcripts/mixed-batch.json"),
        ("g_to_c", "map/to-transcript-batch.json"),
        ("c_to_g", "map/to-genome-batch.json"),
        ("c_to_p", "map/protein-batch.json"),
    ],
)
def test_batch_success_inherits_metadata_and_error_keeps_input(operation: str, fixture: str) -> None:
    import hgvs_sh as hgvs

    reply = load_conformance(fixture)
    with LoopbackServer(replies=[ScriptedReply(200, reply)]) as server:
        with hgvs.Client(url=server.url) as client:
            rows = reply["results"]
            success, error = getattr(client, operation)([row["input"] for row in rows])
            metadata = {k: v for k, v in reply.items() if k != "results"}
            assert success.to_dict() == {**metadata, **rows[0]}
            assert error.to_dict() == rows[1]


def test_mitochondrial_noncoding_and_mane_partner_names() -> None:
    import hgvs_sh as hgvs

    mitochondrial = load_conformance("normalize/mitochondrial.json")
    noncoding = load_conformance("map/to-transcript-noncoding.json")
    partner = load_conformance("annotate/mane-partner.json")
    clinical = load_conformance("annotate/mane-plus-clinical.json")
    replies = [ScriptedReply(200, body) for body in (mitochondrial, noncoding, partner, clinical)]
    with LoopbackServer(replies=replies) as server:
        with hgvs.Client(url=server.url) as client:
            assert client.normalize(mitochondrial["input"]).to_dict() == mitochondrial
            assert client.g_to_c(
                noncoding["input"], transcript=noncoding["transcript"]
            ).to_dict() == noncoding
            assert client.annotate(
                partner["input"], fields=["names.mane_ensembl"]
            ).to_dict() == partner
            assert client.annotate(
                clinical["input"], transcripts=["NM_001374258.1"]
            ).to_dict() == clinical


def test_parallel_batches_keep_input_order() -> None:
    """Rules 1, 3 and 4 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.

    The parse loopback echoes synthetic labels.
    """
    import hgvs_sh as hgvs

    active = peak = 0
    lock = threading.Lock()

    def handler(call: RecordedCall) -> ScriptedReply:
        nonlocal active, peak
        with lock:
            active += 1
            peak = max(peak, active)
        time.sleep(0.15 if call.json_body["variants"] == ["a"] else 0.05)
        with lock:
            active -= 1
        return conformance_handler(call)

    with LoopbackServer(handler=handler) as server:
        with hgvs.Client(url=server.url, batch_size=1, parallel=2) as client:
            inputs = ["a", "b", "c", "a"]
            assert [row.input for row in client.parse(inputs)] == inputs
            assert peak == 2


def test_long_batches_fill_requests_up_to_the_services_limit() -> None:
    """The same decision, for a list and for a stream read in windows."""
    import hgvs_sh as hgvs

    def handler(call: RecordedCall) -> ScriptedReply:
        if call.path == "/info":
            return ScriptedReply(200, {"limits": {"max_batch_size": 500}})
        return conformance_handler(call)

    inputs = [f"v{n}" for n in range(1100)]
    for run in (
        lambda client: client.annotate(inputs),
        lambda client: client.annotate_iter(iter(inputs)),
    ):
        with LoopbackServer(handler=handler) as server, hgvs.Client(url=server.url) as client:
            assert [row.input for row in run(client)] == inputs
            sizes = [len(c.json_body["variants"]) for c in server.calls if c.path != "/info"]
        assert max(sizes) == 500 and sum(sizes) == 1100
        assert len(server.calls) - len(sizes) == 1


def test_rows_that_had_no_room_are_sent_again() -> None:
    """The same decision. This service answers the first ten rows of each request."""
    import hgvs_sh as hgvs

    def handler(call: RecordedCall) -> ScriptedReply:
        reply = conformance_handler(call)
        if call.path != "/info":
            for row in reply.body["results"][10:]:
                details = {"dimension": "max_reply_bytes", "limit": 8_000_000}
                error = {"code": "limit_exceeded", "message": "No room", "details": details}
                input_ = row["input"]
                row.clear()
                row.update(status="error", input=input_, error=error)
        return reply

    inputs = [f"v{n}" for n in range(60)]
    with LoopbackServer(handler=handler) as server:
        with hgvs.Client(url=server.url) as client:
            assert [row.hgvs for row in client.parse(inputs)] == inputs
        with hgvs.Client(url=server.url, max_retries=0) as client:
            refused = [row.input for row in client.parse(inputs[:25]) if row.status == "error"]
            assert refused == inputs[10:25]


@pytest.mark.parametrize("gap_ms, before_ms", [(10, 1_000), (20, 2_000), (100, 10_000)])
@pytest.mark.parametrize("limit", [25, 1_000])
def test_a_slow_stream_gives_its_answers_within_a_quarter_second_of_before(
    monkeypatch: pytest.MonkeyPatch, gap_ms: int, before_ms: int, limit: int
) -> None:
    """The input alone moves the clock."""
    import hgvs_sh as hgvs

    clock = 0
    arrived: list[int] = []

    def handler(call: RecordedCall) -> ScriptedReply:
        if call.path == "/info":
            return ScriptedReply(200, {"limits": {"max_batch_size": limit}})
        return conformance_handler(call)

    def slowly() -> Iterator[str]:
        nonlocal clock
        for n in range(1_000):
            clock += gap_ms
            arrived.append(clock)
            yield f"v{n}"

    with LoopbackServer(handler=handler) as server, hgvs.Client(url=server.url) as client:
        # The client already knows the limit, so a window could hold many rows.
        client.annotate([f"v{n}" for n in range(200)])
        monkeypatch.setattr("hgvs_sh._client._now", lambda: clock / 1000)
        waits = [clock - arrived[n] for n, _ in enumerate(client.annotate_iter(slowly()))]
    assert len(waits) == 1_000
    assert max(waits) <= min(before_ms, 250 + gap_ms)


def test_plain_http_on_a_private_network_needs_permission(monkeypatch: pytest.MonkeyPatch) -> None:
    import hgvs_sh as hgvs

    variant = "NC_000001.11:g.942934G>T"
    with LoopbackServer() as server:
        # LOCALHOST reaches this computer, but isn't one of the names for it that the client knows.
        url = server.url.replace("127.0.0.1", "LOCALHOST")
        with pytest.raises(hgvs.ConfigError, match="allow_insecure_http"):
            hgvs.Client(url=url)
        with pytest.raises(hgvs.ConfigError):
            hgvs.Client(url=url, allow_insecure_http=True, api_key="secret-key")
        assert not server.calls

        with hgvs.Client(url=url, allow_insecure_http=True) as client:
            assert client.parse(variant).input == variant
        hgvs.configure(url=url, allow_insecure_http=True)
        assert hgvs.parse(variant).input == variant
        hgvs.configure()
        monkeypatch.setenv("HGVS_ALLOW_INSECURE_HTTP", "true")
        with hgvs.Client(url=url) as client:
            assert client.parse(variant).input == variant
        assert len(server.calls) == 3


def test_help_describes_every_operation() -> None:
    import hgvs_sh as hgvs

    for name in ("parse", "validate", "normalize", "search", "transcripts", "g_to_c", "c_to_g", "c_to_p", "annotate"):
        for function in (getattr(hgvs, name), getattr(hgvs.Client, name)):
            assert function.__doc__ and "ItemError" in function.__doc__, function


@pytest.mark.parametrize("missing", [None, float("nan")])
def test_a_missing_entry_is_named_by_its_position(missing: Any) -> None:
    import hgvs_sh as hgvs

    variant = "NC_000001.11:g.942934G>T"
    kind = type(missing).__name__
    with LoopbackServer() as server, hgvs.Client(url=server.url, batch_size=2) as client:
        with pytest.raises(TypeError, match=f"^variant 3 must be str, got {kind}$"):
            client.parse([variant, variant, missing])
        assert not server.calls
        with pytest.raises(TypeError, match=f"^variant 4 must be str, got {kind}$"):
            list(client.annotate_iter([variant, variant, variant, missing]))


def test_an_unsupported_system_gets_a_sentence_that_says_what_to_use_instead() -> None:
    # pip installs a wheel without the compiled part there.
    code = "import sys; sys.modules['hgvs_sh._native'] = None; import hgvs_sh"
    done = subprocess.run([sys.executable, "-c", code], text=True, capture_output=True, check=False)
    assert done.returncode == 1
    assert re.fullmatch(
        r"ImportError: hgvs-sh doesn't support this system \(.+\)\. Use macOS 11 or later, or Linux with glibc 2\.28 or later, "
        r"on x86-64 or arm64, or Windows on x64\. Use Debian instead of Alpine\.",
        done.stderr.splitlines()[-1],
    )


@pytest.mark.parametrize(
    ("pretend", "kind"),
    [
        ("sys.implementation.name = 'pypy'", "pypy"),
        ("sysconfig.get_config_vars()['Py_GIL_DISABLED'] = 1", "free-threaded CPython"),
    ],
)
def test_an_unsupported_kind_of_python_is_named_instead_of_the_system(pretend: str, kind: str) -> None:
    # pip installs the wheel without the compiled part there too, on any system.
    code = f"import sys, sysconfig; {pretend}; sys.modules['hgvs_sh._native'] = None; import hgvs_sh"
    done = subprocess.run([sys.executable, "-c", code], text=True, capture_output=True, check=False)
    assert done.returncode == 1
    version = f"{sys.version_info.major}.{sys.version_info.minor}"
    assert done.stderr.splitlines()[-1] == (
        f"ImportError: hgvs-sh doesn't support this kind of Python ({kind} {version}). Use the usual CPython, 3.10 to 3.14."
    )


def test_invalid_hgvs_format_env_is_ignored(monkeypatch: pytest.MonkeyPatch) -> None:
    import hgvs_sh as hgvs

    monkeypatch.setenv("HGVS_FORMAT", "xml")
    with LoopbackServer() as server, hgvs.Client(url=server.url) as client:
        assert client.parse("NC_000001.11:g.942934G>T").input == "NC_000001.11:g.942934G>T"


def test_python_guide_passes_strict_type_checks(tmp_path: Path) -> None:
    root = Path(os.environ["HGVS_REPO_ROOT"])
    text = (root / "docs/guides/python.md").read_text(encoding="utf-8")
    blocks = re.findall(r"```python\n(.*?)```", text, flags=re.DOTALL)
    assert blocks, "No python examples found in docs/guides/python.md"
    parts = ["from __future__ import annotations\n"]
    for idx, block in enumerate(blocks):
        indented = "\n".join(f"    {line}" if line else "" for line in block.splitlines())
        parts.append(f"def guide_example_{idx}() -> None:\n{indented}\n")
    check_file = tmp_path / "python_guide_examples.py"
    check_file.write_text("\n".join(parts), encoding="utf-8")

    # The DataFrame example notes it also needs pandas, which this test venv doesn't install.
    mypy_cfg = tmp_path / "mypy.ini"
    mypy_cfg.write_text("[mypy]\n[mypy-pandas]\nignore_missing_imports = True\n", encoding="utf-8")
    typings = tmp_path / "typings"
    typings.mkdir()
    (typings / "pandas.pyi").write_text(
        "class DataFrame:\n"
        "    def __init__(self, data: object = ...) -> None: ...\n"
        "    def to_csv(self, path_or_buf: str, *, index: bool = ...) -> None: ...\n"
        "    def __getitem__(self, key: object) -> DataFrame: ...\n",
        encoding="utf-8",
    )
    pyright_cfg = tmp_path / "pyrightconfig.json"
    pyright_cfg.write_text(
        json.dumps({"include": [check_file.name], "stubPath": "typings", "typeCheckingMode": "strict"}),
        encoding="utf-8",
    )

    bin_dir = Path(sys.executable).parent
    mypy = bin_dir / ("mypy.exe" if os.name == "nt" else "mypy")
    pyright = bin_dir / ("pyright.exe" if os.name == "nt" else "pyright")
    assert mypy.is_file() and pyright.is_file(), f"mypy and pyright must be installed in {bin_dir}"

    mypy_done = subprocess.run(
        [str(mypy), "--strict", "--no-namespace-packages", "--config-file", str(mypy_cfg), str(check_file)],
        cwd=tmp_path,
        text=True,
        capture_output=True,
        check=False,
    )
    assert mypy_done.returncode == 0, f"mypy --strict failed on docs/guides/python.md:\n{mypy_done.stdout}{mypy_done.stderr}"

    pyright_done = subprocess.run(
        [str(pyright), "--pythonpath", sys.executable, "-p", str(pyright_cfg)],
        cwd=tmp_path,
        text=True,
        capture_output=True,
        check=False,
    )
    assert pyright_done.returncode == 0, f"pyright failed on docs/guides/python.md:\n{pyright_done.stdout}{pyright_done.stderr}"


def test_transport_cases_from_shared_table() -> None:
    """Shared wire-level failure, redirect, size limit, and gzip cases from conformance/transport/cases.json."""
    import hgvs_sh as hgvs

    table = load_conformance("transport/cases.json")
    variant: str = table["input"]
    classes = {"transport": hgvs.TransportError, "limit": hgvs.LimitError}

    for case in table["cases"]:
        name: str = case["name"]
        kind: str = case["kind"]
        timeout_ms = int(case.get("timeout_ms", 5000))
        if kind == "no_connection":
            with LoopbackServer() as closed:
                dead_url = closed.url
            with hgvs.Client(url=dead_url, max_retries=0, timeout_ms=timeout_ms) as client:
                with pytest.raises(hgvs.HgvsError) as exc_info:
                    client.parse(variant)
            calls = []
        else:
            release = threading.Event()
            if kind == "timeout":
                replies = [ScriptedReply(200, "{}", on_request=lambda _, ev=release: ev.wait(5.0))]
            elif kind == "too_large":
                body = b'{"status":"ok"}' + (b" " * int(case["pad_bytes"]))
                replies = [ScriptedReply(200, body, headers={"X-Request-Id": case["request_id_sent"]})]
            elif kind == "raw_http":
                replies = [ScriptedReply(raw_http=case["raw_http"].encode("utf-8"))]
            elif kind == "redirect":
                replies = []  # filled after server starts with server.url
            elif kind == "gzip":
                raw = (repo_root() / "conformance" / case["fixture"]).read_bytes()
                replies = [ScriptedReply(200, gzip.compress(raw), headers={"Content-Encoding": "gzip"})]
            elif kind == "gzip_too_large":
                raw = b'{"status":"ok"}' + (b" " * int(case["pad_bytes"]))
                replies = [
                    ScriptedReply(
                        200,
                        gzip.compress(raw),
                        headers={"Content-Encoding": "gzip", "X-Request-Id": case["request_id_sent"]},
                    )
                ]
            else:
                raise AssertionError(f"Unknown transport case kind: {kind}")

            with LoopbackServer(replies=replies) as server:
                if kind == "redirect":
                    server._replies = [
                        ScriptedReply(
                            int(case["status_sent"]),
                            b"",
                            headers={
                                "Location": f"{server.url}/other",
                                "X-Request-Id": case["request_id_sent"],
                            },
                        )
                    ]
                try:
                    with hgvs.Client(url=server.url, max_retries=0, timeout_ms=timeout_ms) as client:
                        if "fixture" in case:
                            expected = load_conformance(case["fixture"])
                            got = client.parse(variant)
                            assert got.to_dict() == expected, name
                            assert got.accession == expected["accession"], name
                            assert got.hgvs == expected["hgvs"], name
                            continue
                        with pytest.raises(hgvs.HgvsError) as exc_info:
                            client.parse(variant)
                finally:
                    release.set()
                calls = server.calls

        exc = exc_info.value
        assert type(exc) is classes[case["error"]], f"{name}: got {type(exc).__name__}"
        assert exc.code == case["code"], name
        assert exc.status == case["status"], name
        assert exc.request_id == case["request_id"], name
        if kind in ("raw_http", "redirect"):
            assert len(calls) == 1, f"{name} must not retry or follow"


def test_typed_examples_execute() -> None:
    """sdk/python/examples/typed_examples.py actually runs against loopback, not just type-checks."""
    import importlib.util
    import hgvs_sh as hgvs

    path = repo_root() / "sdk/python/examples/typed_examples.py"
    spec = importlib.util.spec_from_file_location("_hgvs_typed_examples", path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    try:
        with LoopbackServer() as server:
            mod.exercise_module_level(server.url)
            mod.exercise_client(server.url)
            paths = [c.path for c in server.calls]
            assert paths == [
                "/info",
                "/parse",
                "/parse",
                "/validate",
                "/normalize",
                "/search",
                "/search",
                "/transcripts",
                "/map/g-to-c",
                "/map/c-to-g",
                "/map/c-to-p",
                "/annotate",
                "/annotate",
                "/parse",
            ], f"unexpected call sequence: {paths}"
    finally:
        hgvs.configure()


def test_repr_and_errors_never_leak_key(tmp_path: Path) -> None:
    import hgvs_sh as hgvs

    key = "invented-key-for-this-test"
    half_a = "SecretP"
    half_b = "Pass7c3d"
    pw = "SecretPass7c3d"
    hostile_urls = [
        f"https://user:{key}@example.com/api?token={key}#frag={key}",
        f"https://user:{pw}?rest@host",
        f"https://user:{pw}#rest@host",
        f"https://user:{half_a}/{half_b}@host",
        f"https://user:{pw}",
        f"user:{pw}@host",
        f"https://example.com/{pw}@host",
    ]
    secrets = (key, pw, half_a, half_b, "user:")
    with pytest.raises(hgvs.ConfigError) as key_exc:
        hgvs.Client(api_key=key)
    for text in (repr(key_exc.value), str(key_exc.value)):
        assert key not in text, f"key leaked in {text!r}"

    for idx, bad_url in enumerate(hostile_urls):
        with pytest.raises(hgvs.ConfigError) as url_exc:
            hgvs.Client(url=bad_url)
        assert url_exc.value.code == "invalid_url", bad_url
        cfg = tmp_path / f"bad-{idx}.toml"
        cfg.write_text(f'url = "{bad_url}"\n', encoding="utf-8")
        with pytest.raises(hgvs.ConfigError) as cfg_exc:
            hgvs.Client(config=str(cfg))
        assert cfg_exc.value.code == "invalid_url", bad_url
        for exc in (url_exc.value, cfg_exc.value):
            for text in (repr(exc), str(exc)):
                assert bad_url not in text, f"url echoed in {text!r}"
                for secret in secrets:
                    assert secret not in text, f"{secret!r} leaked in {text!r}"

    with LoopbackServer() as server:
        with hgvs.Client(url=server.url) as client:
            for text in (repr(client), str(client), repr(client._native)):
                for secret in secrets:
                    assert secret not in text, f"{secret!r} leaked in {text!r}"
