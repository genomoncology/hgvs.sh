"""The guide's ten jobs and the file questions shared with the other packages."""

import _thread
import csv
import gzip
import json
import os
from pathlib import Path
import signal

import pytest
import hgvs_sh as hgvs
from server import FILES, SERVICE, LoopbackServer, ScriptedReply, replies, repo_root, saved, table_server


@pytest.fixture(autouse=True)
def ctrl_c():
    """A job in the background starts with Ctrl+C ignored, so turn it on for each test."""
    before = signal.signal(signal.SIGINT, signal.default_int_handler)
    yield
    signal.signal(signal.SIGINT, before)


CASES = json.loads((FILES / "questions.json").read_bytes())


@pytest.fixture
def service(monkeypatch):
    with LoopbackServer(handler=replies(FILES / "states.json")) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        monkeypatch.setenv("HGVS_MAX_RETRIES", "0")
        yield server


def test_failed_lookup_leaves_the_other_counts(monkeypatch):
    with LoopbackServer(handler=replies(FILES / "states.json", damaged=True)) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        with hgvs.open_vcf(FILES / "states.vcf") as vcf:
            assert vcf.count(filter="gene = TP53") == 1
            assert vcf.progress().failed == 1
            menu = vcf.choices("gene")
            assert menu.failed == 1
            assert [(v.value, v.count) for v in menu.values] == [("TP53", 1)]
            assert vcf.choices("position").failed is None
            bars = vcf.effect_bars()
            assert bars.failed == 1
            assert any(bar.id == "missense" and bar.count == 1 for bar in bars.bars)


def test_count_and_filter_without_sending(service, tmp_path):
    q = CASES["counts"]
    path = tmp_path / "case.vcf.gz"
    path.write_bytes(gzip.compress((FILES / q["file"]).read_bytes()))
    with hgvs.open_vcf(path) as vcf:
        for question in q["questions"]:
            assert vcf.count(filter=question["filter"]) == question["count"]
    with pytest.raises(ValueError, match="closed"):
        vcf.count()
    assert not service.calls


@pytest.mark.parametrize("library", ["polars", "pandas"])
def test_frames(service, library):
    lib = __import__(library)
    case = CASES["frame"]
    with hgvs.open_vcf(FILES / case["file"]) as vcf:
        frame = getattr(vcf, "to_" + library)
        rare = frame(filter=case["filter"])
        assert list(rare["position"]) == case["positions"]
        df = frame(columns=list(case["values"]))
        empty = frame(filter="position < 1", columns=["position", "quality", "pass"])
    for table in [df, empty]:
        assert str(table["position"].dtype) in ("Int64", "UInt64")
        assert str(table["pass"].dtype).lower() == "boolean"
        assert str(table["quality"].dtype) == "Float64"
    assert len(empty) == 0

    def values(column):
        if library == "polars":
            return column.to_list()
        return [None if lib.isna(v) else v for v in column]

    for name, expected in case["values"].items():
        assert hgvs.VCF_COLUMNS[name][1]
        assert values(df[name]) == expected
    for name, states in case["states"].items():
        assert values(df[name + "_state"]) == states


def test_allele_warnings_in_rows_and_json_lines(service):
    case = CASES["frame"]
    with hgvs.open_vcf(FILES / case["file"]) as vcf:
        rows = vcf.rows(columns=["gene", "consequence", "warnings"])
    assert [r["warnings"] for r in rows] == case["values"]["warnings"]
    assert [r["warnings_state"] for r in rows] == case["states"]["warnings"]
    assert rows[0]["gene"] == "TP53" and rows[0]["consequence"] == "missense"
    with hgvs.stream_vcf(FILES / case["file"]) as stream:
        assert [row.alts[0].warnings for row in stream] == case["values"]["warnings"]


def test_two_hits_share_pc(monkeypatch):
    with LoopbackServer(handler=replies(FILES / "pc.json")) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        with hgvs.open_vcf(FILES / "pc.vcf") as v:
            rows = v.rows(filter="two_hits", columns=["row"])
            assert [[p["gene"] for p in row["partners"]] for row in rows] == [["PC"], ["PC"]]
        with hgvs.stream_vcf(FILES / "pc.vcf", filter="two_hits") as stream:
            assert [[p.gene for p in row.alts[0].partners] for row in stream] == [["PC"], ["PC"]]


def test_two_hits_distinguishes_no_and_unknown(monkeypatch):
    q = CASES["twoHits"]
    path = FILES / q["file"]
    with LoopbackServer(handler=replies(FILES / q["replies"])) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        with hgvs.open_vcf(path) as v:
            assert v.choices("two_hits").omitted == v.family_counts().two_hits_omitted == q["omitted"]
            assert not server.calls
            rows = v.rows(filter="two_hits", columns=["row"])
            assert [row["partners"] for row in rows] == q["partners"]
            menu = v.choices("two_hits")
            assert {item.value: item.count for item in menu.values} == {"yes": q["yes"], "no": q["no"]}
            assert menu.missing == q["unknown"]
            for frame in (v.to_polars, v.to_pandas):
                assert frame(filter="two_hits", columns=["row"])["partners"].to_list() == q["partners"]
            counts = v.family_counts(within="pass and two_hits")
            assert counts.whole.filter and all(part.filter == "" for part in counts.parts)
            assert all(question.filter == "" for question in counts.questions)
            ask = counts.questions[3]
            assert (ask.id, ask.count, ask.unknown) == ("two_hits", q["yes"], q["unknown"])
        with hgvs.stream_vcf(path, filter="pass and two_hits") as stream:
            assert [[p.raw for p in row.alts[0].partners] for row in stream] == q["partners"]


def test_stream_loop_and_pipe(service, tmp_path):
    path = tmp_path / "genome.vcf.gz"
    path.write_bytes(gzip.compress((FILES / "states.vcf").read_bytes()))
    case = CASES["stream"]
    with hgvs.stream_vcf(path, lookup=False) as rows:
        found = [[r.row, r.chrom, r.pos, r.ref, r.alts[0].alt] for r in rows]
    assert found == case["rows"]
    import subprocess
    import sys
    program = """import hgvs_sh as hgvs, sys
with hgvs.stream_vcf("-", lookup=False, filter=sys.argv[1]) as rows:
    print([row.pos for row in rows])
"""
    run = subprocess.run([sys.executable, "-c", program, case["filter"]], input=path.read_bytes(),
                         capture_output=True, check=True)
    assert json.loads(run.stdout) == case["positions"]
    assert not service.calls


def test_annotate_and_save(service, tmp_path):
    source = tmp_path / "in.vcf.gz"
    source.write_bytes(gzip.compress((FILES / "states.vcf").read_bytes()))
    path = tmp_path / "out.vcf.gz"
    case = CASES["stream"]
    hgvs.stream_vcf(source, filter=case["filter"]).save(path)
    text = gzip.decompress(path.read_bytes()).decode()
    records = [row for row in text.splitlines() if not row.startswith("#")]
    assert len(records) == 1
    assert records[0].split("\t")[:7] == case["saved"]
    assert case["gene"] in records[0]
    with hgvs.open_vcf(path, lookup=False) as vcf:
        assert vcf.count() == 1


def test_family_ped_and_tumor_roles(monkeypatch):
    folder = FILES / "family-boy"
    with LoopbackServer(handler=replies(folder / "replies.json")) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        with hgvs.open_vcf(folder / "variants.vcf", ped=folder / "family.ped") as vcf:
            de_novo = vcf.to_polars(filter="new_in_child and well_read")
            assert de_novo["position"].to_list()[:1] == [100]
            all_counts = vcf.family_counts()
            assert all_counts.whole.count == 24
            assert not server.calls
            rare = vcf.family_counts(within="rare")
            cases = json.loads((folder / "cases.json").read_bytes())["cases"]
            assert rare.raw == next(c["expected"] for c in cases if c.get("within") == "rare")
    folder = FILES / "tumor-normal"
    with LoopbackServer(handler=replies(folder / "replies.json")) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        with hgvs.open_vcf(folder / "variants.vcf", tumor="T1", normal="N1") as vcf:
            assert vcf.tumor_normal_counts().whole.count == 11
            assert not server.calls
            hits = vcf.to_polars(filter="pass and tumor.allele_fraction >= 0.05 and normal.alt_reads = 0 and clinvar_tumor != missing")
            assert hits.is_empty()


def test_shared_diagrams(monkeypatch):
    methods = dict(family="family_counts", tumor_normal="tumor_normal_counts",
                   effects="effect_bars", shares="share_bars")
    for path in sorted(FILES.glob("*/cases.json")):
        suite = json.loads(path.read_bytes())
        handler = replies(path.parent / suite.get("replies", "../states.json"))
        with LoopbackServer(handler=handler) as server:
            monkeypatch.setenv("HGVS_URL", server.url)
            for case in suite["cases"]:
                options = suite | case
                args = dict(options.get("roles", {}), sample=options.get("sample"), assembly=options.get("assembly"))
                if options.get("ped"):
                    args["ped"] = path.parent / options["ped"]
                with hgvs.open_vcf(path.parent / suite["file"], **args) as vcf:
                    ask = getattr(vcf, methods[case["kind"]])
                    kwargs = {"within": case.get("within")}
                    if "who" in case:
                        kwargs["who"] = case["who"]
                    if "expectedError" in case:
                        with pytest.raises(hgvs.HgvsError) as error:
                            ask(**kwargs)
                        assert error.value.code == case["expectedError"]["code"]
                    else:
                        assert ask(**kwargs).raw == case["expected"], case["name"]


def test_all_file_menus_and_chart_filters(monkeypatch):
    for case in CASES["menus"]:
        folder = FILES / case["folder"]
        ped = folder / "family.ped" if case.get("ped") else None
        with hgvs.open_vcf(folder / "variants.vcf", ped=ped, sample=case.get("sample"), lookup=False) as file:
            for group, fields in CASES["fields"].items():
                if group == "lookup":
                    continue
                for field in fields:
                    if code := case.get(group + "Error"):
                        with pytest.raises(hgvs.UsageError) as error:
                            file.choices(field)
                        assert error.value.code == code
                        continue
                    choices = file.choices(field)
                    assert choices.more == 0
                    assert file.count(filter=f"{field} = missing") == choices.missing
                    for value in choices.values:
                        line = {"yes": field, "no": f"not {field}"}.get(value.value, f"{field} = {json.dumps(value.value)}")
                        assert file.count(filter=line) == value.count, (case, line)
    for case in CASES["charts"]:
        folder = FILES / case["folder"]
        ped = folder / "family.ped"
        with LoopbackServer(handler=replies(folder / "replies.json")) as server:
            monkeypatch.setenv("HGVS_URL", server.url)
            with hgvs.open_vcf(folder / "variants.vcf", ped=ped if ped.exists() else None) as file:
                methods = [file.share_bars, file.effect_bars]
                if "circle" in case:
                    methods.append(getattr(file, case["circle"] + "_counts"))
                for question in CASES["within"]:
                    for method in methods:
                        d = method(within=question["filter"])
                        if "positions" in question:
                            total = d.whole or d.total
                            positions = file.to_polars(filter=total.filter, columns=["position"])
                            assert positions["position"].to_list() == question["positions"]
                        for item in [d.whole, d.total, d.none, d.unsettled, d.passed_tumor_only, d.unknown,
                                     d.not_counted, *(d.parts or []), *(d.bars or [])]:
                            if item is not None:
                                assert file.count(filter=item.filter) == item.count, item.filter


def test_shared_choices_and_filters(monkeypatch):
    people = CASES["people"]
    with hgvs.open_vcf(FILES / people["folder"] / "variants.vcf", sample=people["sample"], lookup=False) as file:
        for case in people["questions"]:
            frame = file.to_polars(columns=["row", "alt"], filter=case["filter"])
            assert frame.rows() == list(map(tuple, case["expected"]))
        for case in people["choices"]:
            result = file.choices(case["field"])
            if "counts" in case:
                assert {c.value: c.count for c in result.values} == case["counts"]
            elif "range" in case:
                assert [result.range.from_, result.range.to] == case["range"]
            else:
                assert result.missing == case["missing"]
    for case in CASES["filters"] + [CASES["empty"]]:
        folder = FILES / case["folder"]
        with LoopbackServer(handler=replies(folder / "replies.json", case.get("requestTranscripts"))) as server:
            monkeypatch.setenv("HGVS_URL", server.url)
            ped = folder / "family.ped" if case.get("ped") else None
            with hgvs.open_vcf(folder / "variants.vcf", ped=ped, lookup=case.get("lookup", False)) as file:
                frame = file.to_polars(filter=case["filter"], columns=["row", "alt"])
                assert frame.rows() == list(map(tuple, case["expected"])), case["filter"]
    with hgvs.open_vcf(FILES / "single-sample/variants.vcf", lookup=False) as file:
        for case in CASES["errors"]:
            with pytest.raises(hgvs.HgvsError) as error:
                file.count(filter=case["filter"])
            assert error.value.code == case["code"]


def test_notes(service, tmp_path):
    note, failure = CASES["note"], CASES["failedSave"]
    out = tmp_path / "noted.vcf.gz"
    with hgvs.open_vcf(FILES / note["folder"] / "variants.vcf", lookup=False) as vcf:
        vcf.set_note(note["row"], note["alt"], note["text"])
        assert vcf.note_counts().unsaved == 1
        with pytest.raises(hgvs.HgvsError) as err:
            vcf.save(tmp_path / failure["directory"] / out.name)
        assert err.value.code == failure["code"]
        assert vcf.note_counts().unsaved == failure["unsaved"]
        vcf.save(out)
        assert vcf.note_counts().unsaved == failure["afterRetry"]
    with hgvs.open_vcf(out) as vcf:
        assert [(n.row, n.alt, n.note, n.saved) for n in vcf.notes()] == [(note["row"], note["alt"], note["text"], True)]
    assert not service.calls


def test_notes_on_an_annotated_copy_stay_local(service, tmp_path):
    q = CASES["annotatedNote"]
    header, first, _, last, _ = (FILES / q["file"]).read_bytes().rsplit(b"\n", 4)
    source, out = tmp_path / "case.vcf.gz", tmp_path / "noted.vcf.gz"
    source.write_bytes(gzip.compress(header + b"\n" + (first + b"\n") * q["repeatFirst"] + last + b"\n"))
    with hgvs.open_vcf(source) as vcf:
        vcf.set_note(q["row"], q["alt"], q["text"])
        assert vcf.note_counts().unsaved == 1
        vcf.save(out)
    with hgvs.open_vcf(out) as again:
        note, = again.notes()
        assert (note.row, note.alt, note.note) == (q["row"], q["alt"], q["text"])
    requests = [call.json_body for call in service.calls if call.path == "/annotate"]
    assert requests and q["text"] not in json.dumps(requests)
    assert q["gene"].encode() in gzip.decompress(out.read_bytes())


@pytest.mark.parametrize("ext", CASES["tables"]["formats"])
def test_shared_tables(monkeypatch, tmp_path, ext):
    case = CASES["tables"]
    source, out = FILES / f"variants.{ext}", tmp_path / f"checked.{ext}"
    if "HGVS_TEST_SHARE" in os.environ:
        folder = Path(os.environ["HGVS_TEST_SHARE"])
        shared = folder / source.name
        shared.write_bytes(source.read_bytes())
        source, out = shared, folder / out.name
    with LoopbackServer(handler=table_server()) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        with hgvs.open_table(source) as table:
            plan = table.plan()
            assert plan.to_send.names == case["names"]
            assert not server.calls
            table.annotate()
            assert table.summary().check == 1
            assert [row.status for row in table.rows()] == [case["status"]]
            if "HGVS_TEST_SHARE" in os.environ:
                with pytest.raises(hgvs.HgvsError, match="overwrite"):
                    table.save(source)
            table.save(out)
        result = saved(out)
        assert [result[key] for key in case["header"]] == case["row"]
        keys = case["added"]
        assert set(result) == set(case["header"] + keys)
        assert [str(result[k] if result[k] is not None else "") for k in keys[:-1]] == case["expected"]
        assert result[keys[-1]].startswith(case["releasePrefix"])
        assert len(server.calls) == len(SERVICE["tables"])
        before = len(server.calls)
        with hgvs.open_table(source, lookup=False) as table:
            assert table.plan().to_send.names == plan.to_send.names
            with pytest.raises(hgvs.UsageError) as err:
                table.annotate()
            assert err.value.code == case["disabled"]
        assert len(server.calls) == before


def test_invalid_row_and_atomic_failure(tmp_path):
    source, out = tmp_path / "big.vcf", tmp_path / "previous.vcf"
    q = CASES["broken"]
    header, first, _, last, _ = (FILES / q["file"]).read_bytes().rsplit(b"\n", 4)
    source.write_bytes(header + b"\n" + (first + b"\n") * q["repeatFirst"] + q["insert"].encode() + b"\n" + last + b"\n")
    out.write_text(q["destination"])
    with pytest.raises(hgvs.InvalidVcfError) as err:
        hgvs.stream_vcf(source, lookup=False).save(out)
    assert (err.value.code, err.value.first_unfinished) == (q["code"], q["firstUnfinished"])
    assert out.read_text() == q["destination"]
    assert set(tmp_path.iterdir()) == {source, out}
    with hgvs.open_vcf(source, lookup=False) as file:
        assert file.unreadable.count == q["unreadable"]
        assert file.count(filter=q["after"]) == q["count"]


def test_missing_frequency_needs_a_source():
    q = CASES["noGnomad"]
    with LoopbackServer(handler=lambda call: ScriptedReply(q["status"], q["reply"])) as server:
        with hgvs.open_vcf(FILES / q["file"], client=hgvs.Client(url=server.url)) as vcf:
            with pytest.raises(hgvs.TransportError, match=q["reply"]["error"]["code"]):
                vcf.count(filter=q["filter"])


def test_service_fails_then_same_question_retries(monkeypatch, tmp_path):
    q = CASES["outage"]
    down = True
    monkeypatch.setenv("HGVS_BATCH_SIZE", str(q["batchSize"]))
    monkeypatch.setenv("HGVS_PARALLEL", str(q["parallel"]))
    answer = replies(FILES / "states.json")

    def serve(call):
        if down and call.path == "/annotate" and q["request"] in call.json_body["variants"][0]:
            return ScriptedReply(q["status"], q["reply"])
        return answer(call)

    with LoopbackServer(handler=serve) as server:
        monkeypatch.setenv("HGVS_URL", server.url)
        monkeypatch.setenv("HGVS_MAX_RETRIES", str(q["retries"]))
        source = FILES / q["file"]
        with hgvs.open_vcf(source) as file:
            with pytest.raises(hgvs.TransportError) as exc:
                file.count(filter=q["filter"])
            assert exc.value.first_unfinished == q["firstUnfinished"]
            assert (file.progress().held is not None) == q["held"]
            with pytest.raises(hgvs.TransportError) as exc:
                hgvs.stream_vcf(source).save(tmp_path / "out.vcf")
            assert exc.value.first_unfinished == q["firstUnfinished"]
            assert not list(tmp_path.iterdir())
            with hgvs.stream_vcf(source) as rows:
                assert next(rows).pos == q["firstPosition"]
                with pytest.raises(hgvs.TransportError) as exc:
                    next(rows)
                assert exc.value.first_unfinished == q["firstUnfinished"]
            down = False
            assert file.count(filter=q["filter"]) == q["retryCount"]
            assert (file.progress().held is not None) == q["retryHeld"]


def test_gc_and_shutdown_warn_only_for_unsaved_notes(tmp_path):
    import gc
    import subprocess
    import sys
    import weakref
    path = FILES / "states.vcf"
    file = hgvs.open_vcf(path, lookup=False)
    ref = weakref.ref(file)
    file.set_note(1, "T", "Review")
    with pytest.warns(ResourceWarning, match="unsaved"):
        del file
        gc.collect()
    assert ref() is None
    program = """import hgvs_sh as hgvs, sys
file = hgvs.open_vcf(sys.argv[1], lookup=False)
file.set_note(1, "T", "Review")
if len(sys.argv) > 2:
    file.save(sys.argv[2])
"""
    for args in ([], [tmp_path / "saved.vcf"]):
        out = subprocess.run([sys.executable, "-Walways", "-c", program, path, *args],
                             check=True, capture_output=True, timeout=15)
        assert (b"unsaved" in out.stderr) == (not args), out.stderr
        assert b"Review" not in out.stderr


def test_foreign_thread_and_fork_cannot_touch_cursor():
    from concurrent.futures import ThreadPoolExecutor
    with hgvs.open_vcf(FILES / "states.vcf", lookup=False) as file:
        with ThreadPoolExecutor(1) as pool:
            for action in (file.count, file.close):
                with pytest.raises(RuntimeError, match="thread"):
                    pool.submit(action).result(timeout=15)
        if hasattr(os, "fork"):
            pid = os.fork()
            if not pid:
                try:
                    file.count()
                except RuntimeError as error:
                    os._exit(0 if "process" in str(error) else 2)
                os._exit(1)
            assert os.waitpid(pid, 0)[1] == 0
        assert file.count() == 3


@pytest.mark.parametrize("opener", [hgvs.stream_vcf, hgvs.open_vcf])
def test_interrupt_discards_staged_file_and_releases_interpreter(tmp_path, opener):
    import signal
    import threading
    import time
    q = CASES["interrupt"]
    source, out = tmp_path / "large.vcf", tmp_path / "kept.vcf"
    header, first, *_ = (FILES / q["file"]).read_bytes().rsplit(b"\n", 4)
    source.write_bytes(header + b"\n" + (first + b"\n") * q["repeatFirst"])
    out.write_text(q["destination"])
    sent = []
    done = threading.Event()

    def interrupt():
        while not done.wait(0.001):
            if list(tmp_path.glob("*.tmp")):
                sent.append(time.monotonic())
                _thread.interrupt_main() if os.name == "nt" else os.kill(os.getpid(), signal.SIGINT)
                return

    with opener(source, lookup=False) as rows:
        if isinstance(rows, hgvs.Vcf):
            rows.set_note(q["row"], q["alt"], q["note"])
        worker = threading.Thread(target=interrupt)
        worker.start()
        try:
            with pytest.raises(KeyboardInterrupt):
                rows.save(out)
            elapsed = time.monotonic() - sent[0]
        finally:
            done.set()
            worker.join()
        print(f"SIGINT to KeyboardInterrupt {elapsed * 1000:.2f} ms")
        assert elapsed * 1000 < q["milliseconds"]
        assert out.read_text() == q["destination"]
        assert set(tmp_path.iterdir()) == {source, out}
        if isinstance(rows, hgvs.Vcf):
            assert rows.note_counts().unsaved == q["unsaved"]
            assert rows.count() == q["repeatFirst"]
            rows.save(out)
            with hgvs.open_vcf(out, lookup=False) as saved:
                assert saved.notes()[0].note == q["note"]


def test_interrupt_and_retry_table(tmp_path):
    import signal
    import time
    q = CASES["tableInterrupt"]
    answer = table_server()
    stall = True

    def serve(call):
        if stall and call.path == q["stall"]:
            _thread.interrupt_main() if os.name == "nt" else os.kill(os.getpid(), signal.SIGINT)
            time.sleep(0.15)
        return answer(call)

    with LoopbackServer(handler=serve) as server:
        client = hgvs.Client(url=server.url)
        with hgvs.open_table(FILES / q["file"], client=client) as table:
            with pytest.raises(KeyboardInterrupt):
                table.annotate()
            stall = False
            assert table.plan().to_send.names == CASES["tables"]["names"]
            table.annotate()
            out = tmp_path / "retry.csv"
            table.save(out)
            assert saved(out)["hgvs_status"] == CASES["tables"]["status"]


def test_interrupt_large_table_reply(tmp_path):
    import subprocess
    import sys
    import time
    q = CASES["tableInterrupt"]
    source = tmp_path / "many.csv"
    source.write_text("Gene,cDNA,Note\n" + "KRAS,c.34G>A,note\n" * q["readRows"])
    # An independent sender can interrupt even if conversion holds the GIL.
    code = """
import os, signal, sys, time
print("ready", flush=True)
input()
time.sleep(float(sys.argv[1]))
start = time.monotonic()
if os.name == "nt":
    import ctypes
    api = ctypes.windll.kernel32
    assert api.SetConsoleCtrlHandler(None, True)
    start = time.monotonic()
    assert api.GenerateConsoleCtrlEvent(0, 0)
else:
    os.kill(os.getppid(), signal.SIGINT)
print(start)
"""
    # Python's garbage collector or a busy machine can hold one interrupt back. A slow conversion is slow each time.
    times = []
    with hgvs.open_table(source, lookup=False) as table:
        for delay in (0.297, 0.351, 0.324):
            with subprocess.Popen([sys.executable, "-c", code, str(delay)],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as sender:
                assert sender.stdout.readline().strip() == "ready"
                print(file=sender.stdin, flush=True)
                try:
                    while sender.poll() is None:
                        table.rows()
                    pytest.fail("Sender exited before interrupting the reader")
                except KeyboardInterrupt:
                    caught = time.monotonic()
                    elapsed = caught - float(sender.stdout.readline())
                    print(f"table SIGINT {elapsed * 1000:.2f} ms")
                    times.append(elapsed * 1000)
    assert min(times) < q["milliseconds"], times


def test_wheel_without_frame_libraries(tmp_path):
    import shutil
    import subprocess
    import sys
    code = """import hgvs_sh as h, sys
from pathlib import Path
files = Path(sys.argv[1])
with h.open_vcf(files / "states.vcf", lookup=False) as vcf:
    assert vcf.count() == 3
    assert vcf.rows(columns=["position"], order="position desc")[0] == {"position": 100000003}
    for name in ["polars", "pandas"]:
        try:
            getattr(vcf, "to_" + name)()
        except ImportError as error:
            assert "pip install " + name in str(error)
        else:
            raise AssertionError(name)
with h.stream_vcf(files / "states.vcf", lookup=False) as rows:
    assert next(rows).pos == 100000001
with h.open_table(files / "variants.xlsx", lookup=False) as table:
    assert table.plan().to_send.names == ["KRAS c.34G>A"]
"""
    # Polars and pandas can lie beside the installed package, so take the package alone.
    shutil.copytree(Path(hgvs.__file__).resolve().parent, tmp_path / "hgvs_sh")
    env = dict(os.environ, PYTHONPATH=str(tmp_path))
    subprocess.run([sys.executable, "-S", "-c", code, FILES], env=env, check=True)


@pytest.mark.parametrize("source", ["configured", "client", "environment", "offline"])
@pytest.mark.parametrize("kind", ["indexed", "stream", "table"])
def test_file_destination_is_fixed_at_open(monkeypatch, source, kind):
    service_handler = table_server() if kind == "table" else replies(FILES / "states.json")
    with LoopbackServer(handler=service_handler) as first, LoopbackServer(handler=service_handler) as other:
        monkeypatch.setenv("HGVS_URL", first.url if source == "environment" else other.url)
        hgvs.configure()
        try:
            if source != "environment":
                hgvs.configure(url=first.url if source == "configured" else other.url)
            options = {}
            if source in ("client", "offline"):
                options["client"] = hgvs.Client(url=first.url, batch_size=1, parallel=1)
            if source == "offline":
                options["lookup"] = False
            opener = {"indexed": hgvs.open_vcf, "stream": hgvs.stream_vcf, "table": hgvs.open_table}[kind]
            with opener(FILES / ("variants.csv" if kind == "table" else "states.vcf"), **options) as file:
                hgvs.configure(url=other.url)
                monkeypatch.setenv("HGVS_URL", other.url)
                if kind == "stream":
                    assert [row.pos for row in file] == CASES["frame"]["values"]["position"]
                elif source == "offline":
                    with pytest.raises(hgvs.UsageError, match="disabled"):
                        file.annotate() if kind == "table" else file.count(filter="gene = TP53")
                elif kind == "indexed":
                    assert file.count(filter="gene = TP53") == 1
                else:
                    file.annotate()
            assert not other.calls
            if source == "offline":
                assert not first.calls
            else:
                names = [c.json_body["variants"] for c in first.calls if c.path == "/annotate"]
                assert names
                if kind != "table":
                    assert {v.removesuffix("|GRCh38") for batch in names for v in batch} == set(
                        json.loads((FILES / "states.json").read_bytes()))
                    if source == "client":
                        assert all(len(batch) == 1 for batch in names)
        finally:
            hgvs.configure()


@pytest.mark.parametrize("opener", [hgvs.open_vcf, hgvs.stream_vcf, hgvs.open_table])
def test_readers_have_one_owner(opener):
    import copy
    with opener(FILES / ("variants.csv" if opener is hgvs.open_table else "states.vcf"), lookup=False) as reader:
        for clone in [copy.copy, copy.deepcopy]:
            with pytest.raises(TypeError, match="copy"):
                clone(reader)


def test_unsaved_warning_preserves_original_error():
    import warnings
    with warnings.catch_warnings(), pytest.raises(KeyError, match="original"):
        warnings.simplefilter("error", ResourceWarning)
        with hgvs.open_vcf(FILES / "states.vcf", lookup=False) as file:
            file.set_note(1, "T", "Review")
            raise KeyError("original")


def test_fork_cannot_restart_file_workers(tmp_path):
    import subprocess
    import sys
    script = tmp_path / "pool.py"
    script.write_text("""import multiprocessing as mp, sys
from pathlib import Path
import hgvs_sh as h

def read(name):
    path = Path(sys.argv[1]) / ("variants.csv" if name == "open_table" else "states.vcf")
    try:
        with getattr(h, name)(path, lookup=False) as f:
            return f.plan().to_send.names if name == "open_table" else next(f).pos if name == "stream_vcf" else f.count()
    except RuntimeError as e:
        assert "spawn" in str(e) and "forkserver" in str(e), str(e)
        return "refused"

if __name__ == "__main__":
    assert read("open_vcf") == 3
    for mode in mp.get_all_start_methods():
        with mp.get_context(mode).Pool(2) as pool:
            found = pool.map_async(read, ["open_vcf","stream_vcf","open_table"]).get(8)
            assert found == (["refused"]*3 if mode == "fork" else [3,100000001,["KRAS c.34G>A"]]), found
""")
    subprocess.run([sys.executable, script, FILES], check=True, timeout=35)


def test_retry_completed_table_save(tmp_path):
    import signal
    q = CASES["tableInterrupt"]
    source = tmp_path / "many.csv"
    source.write_text("Gene,cDNA\n" + "KRAS,c.34G>A\n" * q["saveRows"])
    out = tmp_path / "checked.csv"
    with LoopbackServer(handler=table_server()) as server:
        with hgvs.open_table(source, client=hgvs.Client(url=server.url)) as table:
            table.annotate()
            if os.name == "nt":
                from threading import Timer
                timer = Timer(0.002, _thread.interrupt_main)
                timer.start()
            else:
                previous = signal.signal(signal.SIGALRM, signal.default_int_handler)
                signal.setitimer(signal.ITIMER_REAL, 0.002)
            try:
                with pytest.raises(KeyboardInterrupt):
                    table.save(out)
            finally:
                if os.name == "nt":
                    timer.cancel()
                    timer.join()
                else:
                    signal.setitimer(signal.ITIMER_REAL, 0)
                    signal.signal(signal.SIGALRM, previous)
            assert not out.exists()
            table.save(out)
            with out.open() as handle:
                assert [row["hgvs_status"] for row in csv.DictReader(handle)] == [CASES["tables"]["status"]] * q["saveRows"]


@pytest.mark.parametrize("method", ["to_polars", "to_pandas", "rows"])
def test_ordered_people(method):
    case = CASES["ordered"]
    for q in [case, case["again"], case]:
        with hgvs.open_vcf(FILES / case["folder"] / "variants.vcf", lookup=False, sample=q["sample"]) as vcf:
            for _ in range(2):
                found = getattr(vcf, method)(columns=q["columns"], order=q["order"], filter=q["filter"])
                if method == "rows":
                    assert found == [dict(zip(q["columns"], row)) for row in q["rows"]]
                else:
                    assert list(found.columns) == q["columns"]
                    assert list(map(list, zip(*(found[k] for k in q["columns"])))) == q["rows"]


@pytest.mark.parametrize("method", ["to_polars", "to_pandas", "rows"])
@pytest.mark.parametrize("q", [CASES["refusals"], CASES["frequency"]])
def test_column_states(method, q):
    with LoopbackServer(handler=replies(FILES / q["replies"], q.get("transcripts"))) as server:
        client = hgvs.Client(url=server.url)
        with hgvs.open_vcf(FILES / q["file"], transcripts=q.get("transcripts"), client=client) as vcf:
            for extra in [[], q["causes"]] if "causes" in q else [[]]:
                found = getattr(vcf, method)(columns=list(q["values"]) + extra, filter=q.get("filter"))
                for key, values in q["values"].items():
                    for name, expected in [(key, values), (key + "_state", q["states"][key])]:
                        if method == "rows":
                            got = [row[name] for row in found]
                        elif method == "to_pandas":
                            import pandas as pd
                            got = [None if pd.isna(x) else x for x in found[name]]
                        else:
                            got = found[name].to_list()
                        assert got == expected, name


def test_shared_errors():
    with hgvs.open_vcf(FILES / "single-sample/variants.vcf", lookup=False) as vcf:
        for case in CASES["invalid"]:
            with pytest.raises(hgvs.HgvsError) as err:
                if case["operation"] == "rows":
                    vcf.rows(columns=case.get("columns"), order=case.get("order"))
                elif case["operation"] == "choices":
                    vcf.choices(case["field"])
                else:
                    vcf.set_note(case["row"], case["alt"], "Review")
            assert err.value.code == case["code"]


def test_table_choices_and_corrections(tmp_path):
    case = CASES["tableChoices"]
    source = tmp_path / "columns.csv"
    source.write_text(case["csv"])
    with LoopbackServer(handler=table_server(case)) as server:
        with hgvs.open_table(source, client=hgvs.Client(url=server.url), assembly=case["assembly"],
                             header_row=case["headerRow"], gene_column=case["gene"],
                             dna_column=case["dna"], class_column=case["class"]) as table:
            row = case["row"]
            assert table.plan().to_send.names == case["names"]
            assert table.correct(row, case["correction"]).names == [case["correction"]]
            assert table.restore(row).names == case["names"]
            assert not server.calls
            table.annotate()
            assert table.rows()[0].own == case["original"]
            assert [(r.reason, r.count) for r in table.reasons()] == list(case["reasons"].items())
            assert [[d.row, d.own, d.clinvar] for d in table.differences()] == case["differences"]
    with hgvs.open_table(FILES / "variants.xlsx", sheet=case["sheet"], lookup=False) as t:
        assert t.plan().to_send.names == case["names"]


def test_public_rust_file_methods_have_a_python_spelling():
    import inspect
    import re
    root = repo_root() / "crates/hgvs-sdk/src/client"
    # Rust constructors, builder methods and public methods, including hidden command hooks.
    common = {
        "open_with_cancel": "Ctrl+C covers opening",
        "read_with_cancel": "Python accepts paths and a stream can read stdin",
        "with_cancel": "KeyboardInterrupt handles cancellation",
    }
    for module, handle, opener, exceptions in [
        ("vcf", hgvs.Vcf, hgvs.open_vcf, {
            "open_named": "command input with a display name",
            "roles": "individual role keywords at open",
            "diagram": "four named diagram methods",
            "diagrams": "command report collecting the four methods",
            "why": "command report explaining a filtered variant",
        }),
        ("vcf_stream", hgvs.VcfStream, hgvs.stream_vcf, {
            "read": "use '-' for stdin", "source": "command input and metadata",
            "header_mut": "command header edits", "cast": "command role resolution",
            "process": "command output callbacks",
        }),
        ("table", hgvs.Table, hgvs.open_table, {
            "read": "tables open by path",
            "plan_for": "client selected at open",
            "annotate_with": "command progress callback",
            "page": "rows reads successive pages",
        }),
    ]:
        source = (root / (module + ".rs")).read_text()
        blocks = re.findall(r"^impl " + handle.__name__ + r" \{(.*?)^\}", source, re.M | re.S)
        methods = set(re.findall(r"^    pub fn (\w+)", "".join(blocks), re.M))
        options = set(inspect.signature(opener).parameters)
        if "with_client" in methods:
            assert "client" in options
            options.add("with_client")
        assert methods - set(dir(handle)) - options - {"open"} == set(common | exceptions)


def test_shared_menu_answers(service):
    checked = set()
    for q in CASES["menuAnswers"]:
        path = FILES / q.get("folder", "") / q["file"]
        with hgvs.open_vcf(path, sample=q.get("sample"), lookup="replies" in q) as vcf:
            for key, want in q["expected"].items():
                checked.add(key)
                found = vcf.choices(key)
                assert found.more == 0
                assert found.missing == q["missing"].get(key, 0), key
                if found.range:
                    assert [found.range.from_, found.range.to] == want, key
                else:
                    assert {item.value: item.count for item in found.values} == want, key
    assert checked == set().union(*CASES["fields"].values())


@pytest.mark.parametrize("file", CASES["changed"]["files"])
def test_repeated_question_detects_replaced_input(tmp_path, file):
    q = CASES["changed"]
    source = tmp_path / file
    source.write_bytes((FILES / file).read_bytes())
    opener = hgvs.open_vcf if source.suffix == ".vcf" else hgvs.open_table
    with opener(source, lookup=False) as reader:
        ask = reader.count if isinstance(reader, hgvs.Vcf) else reader.plan
        ask()
        with source.open("a") as out:
            print(q["append"], file=out)
        with pytest.raises(hgvs.HgvsError) as error:
            ask()
        assert error.value.code == q["code"]


if "HGVS_TEST_SHARE" in os.environ:
    @pytest.mark.parametrize("opener", [hgvs.open_vcf, hgvs.stream_vcf])
    def test_shared_storage(opener):
        folder = Path(os.environ["HGVS_TEST_SHARE"])
        source = folder / (opener.__name__ + ".vcf")
        data = (FILES / "states.vcf").read_bytes()
        source.write_bytes(data)
        alias = Path("C:/").joinpath(*source.parts[1:]) if os.name == "nt" else source
        with opener(source, lookup=False) as reader:
            with pytest.raises(hgvs.HgvsError, match="overwrite"):
                reader.save(alias)
        assert source.read_bytes() == alias.read_bytes() == data
        if opener is hgvs.open_vcf:
            out = folder / "result.vcf"
            with opener(source, lookup=False) as reader:
                reader.save(out)
            with opener(out, lookup=False) as saved_file:
                assert saved_file.count() == 3


def test_save_over_an_open_or_read_only_destination(tmp_path):
    # Windows opens ordinary files without FILE_SHARE_DELETE, as a spreadsheet can.
    if os.name != "nt":
        pytest.skip("Windows sharing modes and the read-only file attribute")
    import stat
    note = CASES["note"]
    out = tmp_path / "révision 日本.vcf"
    old = b"earlier work\r\n"
    out.write_bytes(old)
    with hgvs.open_vcf(FILES / note["folder"] / "variants.vcf", lookup=False) as vcf:
        vcf.set_note(note["row"], note["alt"], note["text"])
        for locked in (True, False):
            handle = out.open("rb") if locked else None
            if not locked:
                out.chmod(stat.S_IREAD)
            try:
                with pytest.raises(hgvs.HgvsError, match="open|read-only"):
                    vcf.save(out)
                assert vcf.note_counts().unsaved == 1
                assert out.read_bytes() == old
                assert list(tmp_path.iterdir()) == [out]
            finally:
                if handle:
                    handle.close()
                out.chmod(stat.S_IWRITE)
        vcf.save(out)
        assert vcf.note_counts().unsaved == 0
    with hgvs.open_vcf(out, lookup=False) as saved:
        assert saved.notes()[0].note == note["text"]


def test_plan_names_address_and_number(tmp_path: Path) -> None:
    path = tmp_path / "numbers.tsv"
    path.write_text("DNA\trs_id\tChr\tPos\tRef\tAlt\nNM_004333.6:c.1799T>A\t\t\t\t\t\n\trs6025\t1\t169549811\tC\tG\n")
    with hgvs.open_table(path, lookup=False) as table:
        plan = table.plan()
        assert [(c.use, c.heading) for c in plan.tables[0].columns] == [
            ("dna", "DNA"), ("rs", "rs_id"), ("place", "Chr"), ("place", "Pos"), ("place", "Ref"), ("place", "Alt")
        ]
        assert plan.to_send.names == ["NM_004333.6:c.1799T>A", "1-169549811-C-G rs6025"]


def test_joined_change_and_separate_number_in_the_checked_rows(tmp_path: Path) -> None:
    path = tmp_path / "changes.tsv"
    path.write_text("Variant\trs_id\tSample\nKRAS c.34G>A\trs6025\tPlate7B\nKRASG12D\t\tCOVID19A\n")
    names = ["KRAS c.34G>A rs6025", "KRASG12D"]

    def answer(call):
        if call.path != "/search":
            return table_server()(call)
        assert call.json_body["variants"] == names
        batch = next(item["response"] for item in SERVICE["tables"] if item["path"] == "/search")
        row, = batch["results"]
        read = dict(row["read_as"], rsid_agrees=False,
                    numbers_beside=[{"number": "rs6025", "listed_for": ["NM_000130.5:c.1601G>A"]}])
        refusal = {"code": "unsupported_syntax", "message": "Write the gene and change separately."}
        return ScriptedReply(200, dict(batch, results=[
            dict(row, input=names[0], read_as=read),
            {"input": names[1], "status": "error", "error": refusal},
        ]))

    with LoopbackServer(handler=answer) as server:
        with hgvs.open_table(path, client=hgvs.Client(url=server.url)) as table:
            assert table.plan().to_send.names == names
            table.annotate()
            conflict, joined = table.rows()
            assert conflict.status == "check"
            assert conflict.note.startswith("ClinVar lists rs6025 for NM_000130.5:c.1601G>A, not for this change.")
            assert joined.own == ["KRASG12D", "", "COVID19A"]
            assert joined.note == "Write the gene and change separately."


def test_plan_names_star_column_and_keeps_pairs_local(tmp_path: Path) -> None:
    path = tmp_path / "stars.tsv"
    path.write_text("Gene\tAllele\nCYP2C9\t*3\nCYP2C9\t*1/*3\n")
    with hgvs.open_table(path, lookup=False) as table:
        assert table.plan().to_send.star_names == 0
    with hgvs.open_table(path, lookup=False, dna_column="Allele") as table:
        plan = table.plan()
        assert [(c.use, c.heading) for c in plan.tables[0].columns] == [
            ("gene", "Gene"),
            ("star", "Allele"),
        ]
        assert plan.to_send.star_names == 1
        assert plan.to_send.names == ["CYP2C9*3"]
