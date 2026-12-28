"""Run a program in a real terminal, press keys, and say what is left of the terminal.

The first argument is JSON: cmd, and steps of one key each: send, wait, quiet, size, signal,
stop, hang_up or leave. A hang-up gives the seconds in which the program has to end. Whoever leaves does it as a closed
window does, and prints the number of the program, which has to end by itself.
"""

import atexit, fcntl, json, os, pty, re, select, signal, struct, sys, termios, time

spec = json.loads(sys.argv[1])
master, slave = pty.openpty()


def resize(columns, rows):
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))


def settings():
    # macOS notes here, until the next read, that raw mode ended. That is no setting.
    PENDIN = 0x20000000 if sys.platform == "darwin" else 0
    now = termios.tcgetattr(slave)
    now[3] &= ~PENDIN
    return now


resize(80, 24)
before = settings()
# Take the shell's part, so that the terminal outlives the program. A hang-up then says nothing to
# the program itself.
os.setsid()
fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
for name in ("SIGHUP", "SIGTTOU"):
    signal.signal(getattr(signal, name), signal.SIG_IGN)
pid = os.fork()
if pid == 0:
    os.setpgid(0, 0)
    os.tcsetpgrp(slave, os.getpid())
    for fd in range(3):
        os.dup2(slave, fd)
    os.closerange(3, 256)
    # A check that runs in the background ignores Ctrl-C, and its children would too.
    for name in ("SIGINT", "SIGTERM", "SIGHUP", "SIGTSTP", "SIGTTOU", "SIGCONT"):
        signal.signal(getattr(signal, name), signal.SIG_DFL)
    env = {"PATH": os.environ.get("PATH", ""), "HGVS_API_KEY": "", "TERM": "xterm-256color", **spec.get("env", {})}
    os.execve(spec["cmd"][0], spec["cmd"], env)

seen, new, code = b"", b"", None


def pump(seconds):
    global seen, new
    if master is not None and select.select([master], [], [], seconds)[0]:
        try:
            some = os.read(master, 65536)
        except OSError:
            some = b""
        seen += some
        new += some


def ended():
    global code
    if code is None:
        done, status = os.waitpid(pid, os.WNOHANG)
        if done:
            code = os.waitstatus_to_exitcode(status)
    return code is not None


def leave_nothing():
    if not ended():
        # A shell may stand between, so the whole group goes.
        os.killpg(pid, signal.SIGKILL)
        # On macOS a program ends only once somebody read what it wrote, or nobody can.
        if master is not None:
            os.close(master)
        os.waitpid(pid, 0)


# However this ends, the program ends with it.
atexit.register(leave_nothing)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))


def wait(ready, what, seconds=30):
    end = time.monotonic() + seconds
    while not ready():
        if time.monotonic() > end:
            sys.exit(f"Waited in vain for {what}: {seen[-3000:]!r}")
        pump(0.02)


def text():
    # A jump to another place on the screen separates words, a color doesn't.
    shown = re.sub(rb"\x1b\[[0-9;]*m", b"", new)
    return re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]", b" ", shown).decode("utf-8", "replace")


def stopped():
    done, status = os.waitpid(pid, os.WNOHANG | os.WUNTRACED)
    return done and os.WIFSTOPPED(status)


stops = []
for step in spec["steps"]:
    ((kind, value),) = step.items()
    if kind == "wait":
        wait(lambda: value in text(), repr(value))
        continue
    if kind == "quiet":
        # So many seconds, once the last drawing is over.
        for part in (0.5, value):
            new, end = b"", time.monotonic() + part
            while time.monotonic() < end:
                pump(0.02)
        if new:
            sys.exit(f"Nobody asked for {new!r}")
        continue
    new = b""
    if kind == "send":
        os.write(master, value.encode())
    elif kind == "size":
        # The terminal tells the program itself. Crossterm 0.29 overlooks a key that comes together with
        # that until the next key, so wait for something that only the new size has.
        resize(*value)
    elif kind == "signal":
        os.kill(pid, getattr(signal, value))
    elif kind == "stop":
        # Ctrl-Z for the keyboard, or the same from outside. Then somebody brings it back.
        os.write(master, b"\x1a") if value == "key" else os.kill(pid, signal.SIGTSTP)
        wait(stopped, "a stop")
        pump(0.05)
        stops.append({"same": settings() == before, "said": new.decode("utf-8", "replace")})
        new = b""
        os.kill(pid, signal.SIGCONT)
    elif kind == "hang_up":
        os.close(slave)
        os.close(master)
        master = None
        wait(ended, "the end without a terminal", value)
    elif kind == "leave":
        print(json.dumps({"pid": pid}), flush=True)
        os._exit(0)
wait(ended, "the end")
for _ in range(20):
    pump(0.01)
same = master is not None and settings() == before
print(json.dumps({"code": code, "same": same, "said": seen.decode("utf-8", "replace"), "stops": stops}))
