"""Cancel during TCP connect within five seconds.

Rules 7 and 8 of docs/decisions/how-does-a-batch-keep-several-requests-going.md.
"""
import os
import signal
import socket
import subprocess
import sys
import time
from contextlib import ExitStack
from pathlib import Path


def connecting(port):
    """The local ports of the connections to this port that wait for the first answer."""
    if sys.platform == "linux":
        rows = [line.split() for line in Path("/proc/net/tcp").read_text().splitlines()[1:]]
        return {int(row[1].rpartition(":")[2], 16) for row in rows
                if row[2].endswith(f":{port:04X}") and row[3] == "02"}
    rows = [line.split() for line in subprocess.check_output(
        ["netstat", "-anp", "tcp"], text=True).splitlines()]
    return {int(row[-3].rpartition(".")[2]) for row in rows
            if len(row) > 5 and row[-1] == "SYN_SENT" and row[-2].endswith(f".{port}")}


def wait_until(ready, what, limit=15):
    """Look again and again. The limit only ends a hung check."""
    deadline = time.monotonic() + limit
    while not ready():
        assert time.monotonic() < deadline, f"gave up waiting for {what}"
        time.sleep(0.02)


def check_connect(args, *, cwd=None, env=None, node=False, cli=False):
    # Ten connections are more than the listener's queue holds, and nobody accepts any. The client
    # comes after them, so it finds the queue full, however slow the machine is.
    with ExitStack() as stack:
        listener = stack.enter_context(socket.socket())
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        addr = listener.getsockname()
        ours = set()
        for _ in range(10):
            sock = stack.enter_context(socket.socket())
            sock.setblocking(False)
            sock.connect_ex(addr)
            ours.add(sock.getsockname()[1])
        env = dict(os.environ if env is None else env, HGVS_URL=f"http://127.0.0.1:{addr[1]}")
        with subprocess.Popen(args, env=env, cwd=cwd, stdout=subprocess.PIPE,
                              start_new_session=True,
                              preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL)) as child:
            try:
                if not cli:
                    assert child.stdout.readline().strip() == b"ready"
                if not node:
                    wait_until(lambda: connecting(addr[1]) - ours or child.poll() is not None,
                               "the client to start connecting")
                    assert child.poll() is None
                    os.killpg(child.pid, signal.SIGINT)
                out, _ = child.communicate(timeout=5)
                assert child.returncode == (130 if cli else 0), child.returncode
                if not cli:
                    assert out.strip() == b"interrupted", out
            finally:
                if child.poll() is None:
                    os.killpg(child.pid, signal.SIGKILL)
