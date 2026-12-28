"""Report all independent failures and fail the suite at the end."""
from contextlib import contextmanager
import subprocess
import sys
import traceback


class Checks:
    def __init__(self):
        self.count = 0
        self.failed = []

    @contextmanager
    def case(self, name):
        self.count += 1
        try:
            yield
        except (Exception, SystemExit) as error:
            self.failed.append(name)
            print(f"FAILED {name}", file=sys.stderr)
            if isinstance(error, subprocess.CalledProcessError) and error.stderr:
                print(error.stderr, file=sys.stderr)
            traceback.print_exc()

    def run(self, name, fn, *args, **kwargs):
        with self.case(name):
            fn(*args, **kwargs)

    def finish(self):
        if not self.count:
            sys.exit("No checks ran")
        if self.failed:
            sys.exit(f"{len(self.failed)} of {self.count} checks failed: {', '.join(self.failed)}")
        print(f"All {self.count} checks passed.")
