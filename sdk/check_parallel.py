"""Rules 1-7 of docs/decisions/how-does-a-batch-keep-several-requests-going.md,
through the installed command and the SDK loopback.

Replay existing conformance successes alongside synthetic refusals. Rules 4
and 5 require the same row identities and order regardless of arrival order.
"""
import json
import os
import queue
import subprocess
import sys
import threading
import time
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path[:0] = [str(Path(__file__).resolve().parents[1] / place) for place in ("sdk", "sdk/python/tests")]
from checks import Checks
from check_connect import GROUP, check_connect, interrupt as send_interrupt
from server import LoopbackServer, ScriptedReply, load_conformance

OPERATIONS = {
    "annotate": "annotate/mixed-batch",
    "parse": "parse/mixed-batch",
    "validate": "validate/mixed-batch",
    "normalize": "normalize/mixed-batch",
    "transcripts": "transcripts/mixed-batch",
    "g-to-c": "map/to-transcript-batch",
    "c-to-g": "map/to-genome-batch",
    "c-to-p": "map/protein-batch",
}


class Service:
    def __init__(self, op="parse", mode="order", parallel=1, batches=(), knows_rows=False):
        self.envelope = load_conformance(OPERATIONS[op] + ".json")
        self.ok = self.envelope["results"][0]
        self.mode = mode
        # Whether it answers the rows of a VCF, which come with their genome build. It refuses other
        # variants, and `hgvs vcf` asks about a refused row once more, without the build.
        self.knows_rows = knows_rows
        self.lock = threading.Condition()
        self.parallel = parallel
        self.batches = {v: i for i, v in enumerate(batches, 1)}
        self.stalled = None
        self.active = self.peak = 0
        self.arrivals = []
        self.finished = []
        self.first_wave = threading.Barrier(4, timeout=10)
        self.fourth = threading.Event()
        self.release = threading.Event()

    def __call__(self, call):
        variants = call.json_body["variants"]
        first = variants[0]
        with self.lock:
            self.active += 1
            self.peak = max(self.peak, self.active)
            self.arrivals.append((first, time.monotonic()))
            attempt = len(self.arrivals)
            if self.batches:
                # Hold k until the window fills, draining the final batches.
                self.lock.notify_all()
                # Workers may connect out of order. The client drains in input order.
                k = self.batches[first]
                target = min(k + self.parallel - 1, len(self.batches))
                if not self.lock.wait_for(lambda: len(self.arrivals) >= target or self.stalled, 15):
                    self.stalled = f"request {k} needed {target} arrivals, saw {len(self.arrivals)}"
                    self.lock.notify_all()
        reply = ScriptedReply(body=dict(self.envelope, results=[
            dict(self.ok, input=v) if v == self.ok["input"] or self.knows_rows and v.endswith("|GRCh38") else
            {"input": v, "status": "error", "error": {"code": "invalid_input", "message": "test"}}
            for v in variants
        ]))
        if self.mode == "order":
            # Measure all four slots independently of host scheduling jitter.
            if attempt <= 4:
                self.first_wave.wait()
                if first == "a":
                    assert self.release.wait(10)
            time.sleep(0.05)
        elif self.mode == "vcf":
            time.sleep(0.005)
        elif self.mode == "speed":
            time.sleep(0.05)
        elif self.mode in ("interrupt", "fail"):
            if first == "d":
                self.fourth.set()
            if first == "c":
                assert self.fourth.wait(15)
                if self.mode == "interrupt":
                    self.release.wait(30)
                else:
                    time.sleep(0.05)
                reply = ScriptedReply(500, {"error": {"code": "internal_error", "message": "failed"}})
            elif first in ("a", "b"):
                time.sleep(0.2)
        elif self.mode == "retry":
            if first == "b" and attempt <= 2:
                reply = ScriptedReply(self.status, headers={"Retry-After": "1"})
            elif first == "a":
                time.sleep(0.2)
        with self.lock:
            self.active -= 1
            self.finished.append(first)
            if self.mode == "order":
                self.release.set()
        return reply

    def invoke(self, args, **kwargs):
        proc = subprocess.run(args, timeout=60, **kwargs)
        assert not self.stalled, self.stalled
        proc.check_returncode()
        if self.batches:
            assert len(self.arrivals) == len(self.batches), len(self.arrivals)
            assert self.peak == self.parallel, self.peak
        return proc


def command(server, op, size, parallel):
    return [sys.argv[1], "--url", server.url, "--json", op, "--batch-size", str(size),
            *(["--parallel", str(parallel)] if parallel else [])]


def run(service, variants, parallel=None, size=1, op="parse"):
    with LoopbackServer(handler=service) as server:
        start = time.monotonic()
        proc = service.invoke(command(server, op, size, parallel) + variants, capture_output=True)
        elapsed = time.monotonic() - start
    rows = [json.loads(line) for line in proc.stdout.splitlines()]
    assert [row["input"] for row in rows] == variants, op
    assert [row["status"] for row in rows] == [
        "ok" if variant == service.ok["input"] else "error" for variant in variants
    ], op
    return elapsed


def interrupted(mode):
    service = Service(mode=mode)
    with LoopbackServer(handler=service) as server:
        args = command(server, "parse", 1, 4) + list("abcdef")
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **GROUP) as child:
            try:
                assert service.fourth.wait(15)
                assert [json.loads(child.stdout.readline())["input"] for _ in range(2)] == ["a", "b"]
                if mode == "interrupt":
                    send_interrupt(child.pid)
                out, err = child.communicate(timeout=15)
                assert child.returncode == (130 if mode == "interrupt" else 4), err
                assert not out and json.loads(err)["first_unfinished"] == 3, (out, err)
                if mode == "fail":
                    assert len(server.calls) == 4
            finally:
                service.release.set()


def vcf():
    service = Service("annotate", "vcf")
    with LoopbackServer(handler=service) as server:
        args = command(server, "vcf", 25, 64) + ["--assembly", "GRCh38", "-"]
        rows = b"1\t123\t.\tA\tT\t.\tPASS\t.\n" * 100_000
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as child:
            child.communicate(HEADER + rows, timeout=180)
            assert child.returncode == 0
            if os.name == "nt":
                import ctypes
                from ctypes import wintypes
                # PROCESS_MEMORY_COUNTERS starts with two DWORDs and PeakWorkingSetSize.
                counters = (ctypes.c_size_t * 9)()
                assert ctypes.windll.psapi.GetProcessMemoryInfo(
                    wintypes.HANDLE(int(child._handle)), counters, ctypes.sizeof(counters))
                mib = counters[1] / 1024**2
        # The first question about each row has its build, and the second one hasn't.
        questions = {True: [], False: []}
        for call in server.calls:
            variants = call.json_body["variants"]
            with_build = variants[0].endswith("|GRCh38")
            assert all(v.endswith("|GRCh38") == with_build for v in variants), variants
            questions[with_build].append(len(variants))
        for with_build, sizes in questions.items():
            assert sum(sizes) == 100_000, (with_build, sum(sizes))
            # A writer that stalls may split a request, but never needs fewer.
            assert len(sizes) >= 4000 and max(sizes) == 25, (with_build, len(sizes), max(sizes))
        assert 1 < service.peak <= 64, service.peak
    if os.name != "nt":
        import resource
        peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        mib = peak / (1024**2 if sys.platform == "darwin" else 1024)
    print(f"Peak child RSS {mib:.1f} MiB")
    assert mib < 128


# Rule 3: a pipe is read ahead like a file, with a long INFO field and a large list batch.
HEADER = b"##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n"
CASES = [
    ("vcf", 25, HEADER, b"1\t%d\t.\tA\tT\t.\tPASS\tX=" + b"y" * 700 + b"\n", "chr1|%d|A|T|GRCh38",
     ["--assembly", "GRCh38"]),
    ("parse", 500, b"", b"NC_000007.14:g.%dA>T\n", "NC_000007.14:g.%dA>T", []),
]


def pipes(checks):
    positions = range(140000000, 140000064)

    def check(op, size, header, template, variant, flags):
        operation = "annotate" if op == "vcf" else op
        batches = [variant % pos for pos in positions]
        service = Service(operation, "speed", parallel=4, batches=batches, knows_rows=True)
        with LoopbackServer(handler=service) as server:
            args = command(server, op, size, 4) + flags + ["-"]
            data = header + b"".join((template % pos) * size for pos in positions)
            service.invoke(args, input=data, stdout=subprocess.DEVNULL)

        with LoopbackServer(handler=Service(operation, "speed", knows_rows=True)) as server:
            row = template % positions[0]
            # Stop midway through the next line until the first answers arrive.
            args = command(server, op, size, None) + flags + ["-"]
            with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
                try:
                    proc.stdin.write(header + row * size + row[:3])
                    proc.stdin.flush()
                    first_bytes = queue.Queue()
                    reader = threading.Thread(target=lambda: first_bytes.put(os.read(proc.stdout.fileno(), 8192)))
                    reader.start()
                    first = first_bytes.get(timeout=15)
                    reader.join()
                    assert first, op
                    rest, _ = proc.communicate(row[3:], timeout=15)
                    assert proc.returncode == 0 and len((first + rest).splitlines()) == size + 1
                finally:
                    if proc.poll() is None:
                        proc.kill()

    for op, size, header, template, variant, flags in CASES:
        checks.run(f"pipe {op} {size}", check, op, size, header, template, variant, flags)


def speed():
    batches = [f"x{i}" for i in range(32)]
    times = []
    for parallel in (1, 8):
        service = Service(mode="speed", parallel=parallel, batches=batches)
        times.append(run(service, [v for v in batches for _ in range(25)], parallel, 25))
    print(f"800 inputs at 50 ms each batch, serial {times[0]:.3f}s, eight {times[1]:.3f}s")


def limits(checks):
    """20,000 variants through services that take different amounts, and one that doesn't say."""
    genomic = load_conformance("parse/genomic.json")
    variants = [f"v{n}" for n in range(20_000)]

    def check(limit, parallel):
        size = min(limit or 25, 1_000)  # The client puts at most 1,000 in one request.
        lock = threading.Condition()
        unanswered, released, sizes, questions, most = set(), set(), [], 0, 0
        printed = threading.Event()

        def service(call):
            nonlocal questions, most
            if call.path == "/info":
                with lock:
                    questions += 1
                # Answer last, when no lookup is left to wait for. All requests must still open at once.
                assert printed.wait(20), limit
                return ScriptedReply(body={"limits": {"max_batch_size": limit} if limit else {}})
            sent = call.json_body["variants"]
            with lock:
                sizes.append(len(sent))
                # The first three wait for nobody. Hold each later one until all that may be open are.
                if sum(sizes) > 75 and sent[0] not in ("v0", "v25", "v50"):
                    unanswered.add(sent[0])
                    most = max(most, len(unanswered))
                    if len(unanswered) == parallel or sum(sizes) == len(variants):
                        released.update(unanswered)
                        lock.notify_all()
                    assert lock.wait_for(lambda: sent[0] in released, 30), (limit, sent[0])
                    unanswered.discard(sent[0])
            return ScriptedReply(body={"results": [dict(genomic, input=v, hgvs=v) for v in sent]})

        with LoopbackServer(handler=service) as server, TemporaryDirectory() as tmp:
            path = Path(tmp) / "variants.txt"
            path.write_text("\n".join(variants))
            args = [sys.argv[1], "--url", server.url, "--json", "parse", "-f", str(path)]
            with subprocess.Popen(args, stdout=subprocess.PIPE) as child:
                try:
                    out = [child.stdout.readline() for _ in range(75)]
                    printed.set()
                    out += child.stdout.readlines()
                    assert child.wait(15) == 0, (limit, child.returncode, out[-1])
                finally:
                    child.kill()
        assert [json.loads(line)["input"] for line in out] == variants, limit
        assert max(sizes) == max(size, 25) and sum(sizes) == len(variants), (limit, sizes)
        assert questions == 1, (limit, questions)
        assert most == parallel, (limit, most)
        print(f"Service limit {limit}: {len(sizes)} requests, up to {most} at once")

    for limit, parallel in ((25, 4), (100, 4), (500, 2), (1_000, 2), (10_000, 2), (None, 4)):
        checks.run(f"limit {limit}", check, limit, parallel)


def unanswered_question(checks):
    """A service that never says its limit holds nobody up, and Ctrl-C needn't wait for it."""
    genomic = load_conformance("parse/genomic.json")
    variants = [f"v{n}" for n in range(400)]

    def check(interrupt, options):
        asked, release = threading.Event(), threading.Event()
        sizes = []

        def service(call):
            if call.path == "/info":
                asked.set()
                release.wait(60)
                return ScriptedReply(body={})
            sizes.append(len(call.json_body["variants"]))
            # When Ctrl-C is on its way, answer only the first request.
            if interrupt and call.json_body["variants"][0] != "v0":
                release.wait(60)
            return ScriptedReply(body={"results": [dict(genomic, input=v, hgvs=v) for v in call.json_body["variants"]]})

        with LoopbackServer(handler=service) as server:
            args = [sys.argv[1], "--url", server.url, "--json", "parse", *options, *variants]
            with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **GROUP) as child:
                try:
                    if interrupt:
                        # With one worker /info follows the first batch. Drain it
                        # here so a full pipe cannot hold up the request.
                        first = [child.stdout.readline() for _ in range(25)]
                        assert [json.loads(row)["input"] for row in first] == variants[:25]
                        assert asked.wait(15), options
                        send_interrupt(child.pid)
                    out, err = child.communicate(timeout=30)
                    if interrupt:
                        rows = first + out.splitlines()
                        assert [json.loads(row)["input"] for row in rows] == variants[:len(rows)]
                        assert child.returncode == 130, (options, child.returncode, err)
                        assert json.loads(err)["first_unfinished"] == len(rows) + 1, (options, len(rows), err)
                    else:
                        assert child.returncode == 0, (options, err)
                        assert [json.loads(line)["input"] for line in out.splitlines()] == variants, options
                        assert max(sizes) == 25, (options, sizes)
                finally:
                    release.set()
                    child.kill()

    for interrupt, options in ((False, []), (False, ["--parallel", "1"]), (True, []), (True, ["--parallel", "1"])):
        checks.run(f"unanswered {options} interrupt={interrupt}", check, interrupt, options)


def connections(checks):
    # Rules 7 and 8, default parallel and the serial batch path.
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "rows.vcf"
        path.write_bytes(HEADER + (CASES[0][3] % 123) * 100)
        for args in (["parse", "x"], ["parse", "x", "y"],
                     ["parse", "--parallel", "1", "x", "y"], ["vcf", "--assembly", "GRCh38", str(path)]):
            checks.run(f"connect {args}", check_connect, [sys.argv[1], *args], cli=True)


if __name__ == "__main__":
    checks = Checks()
    connections(checks)
    pipes(checks)

    def operation(op):
        service = Service(op)
        mixed = [v for label in "abcdabcd" for v in (label, service.ok["input"])]
        run(service, mixed, size=2, op=op)
        assert len(service.arrivals) == 8, (op, service.arrivals)
        assert service.peak == 4, (op, service.peak)
        assert service.finished[0] != "a", (op, service.finished)

    def retry(status):
        service = Service(mode="retry")
        service.status = status
        run(service, list("abcd"), 2)
        starts = service.arrivals
        assert len(starts) == 5 and min(t for _, t in starts[2:]) >= dict(starts[:2])["b"] + 1

    for op in OPERATIONS:
        checks.run(op, operation, op)
    for status in (429, 503):
        checks.run(f"retry {status}", retry, status)
    for mode in ("fail", "interrupt"):
        checks.run(mode, interrupted, mode)
    limits(checks)
    unanswered_question(checks)
    checks.run("speed", speed)
    checks.run("vcf", vcf)
    checks.finish()
