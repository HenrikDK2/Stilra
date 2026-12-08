"""Report which renderer a bench run really used and fail when a requested one did not apply.

`scripts/dev/sandbox` may scrub WM_BENCH_RENDERER, so bench-ab passes the renderer as an
argument and records, for every compositor session it starts, the `--renderer` flag of the
wm command line and the renderer the compositor logged at startup.
"""

import re
import time

import bench_session as bench

RENDERERS = ("software", "vulkan")
LOGGED = re.compile(r"renderer\W[^\n]*?\b(software|vulkan)\b|\b(software|vulkan)\b[^\n]*renderer")
LOG_WAIT_SECONDS = 2.0

# One (flag, logged) pair per observed session; either value is None when absent.
OBSERVED = []


def flag_of(arguments):
    """Return the value of `--renderer` in a wm command line, or None."""
    arguments = [str(argument) for argument in arguments]

    if "--renderer" in arguments and arguments.index("--renderer") + 1 < len(arguments):
        return arguments[arguments.index("--renderer") + 1]

    return None


def logged_renderer(log_path):
    """Return the renderer named by the compositor's startup log, waiting briefly for it."""
    deadline = time.monotonic() + LOG_WAIT_SECONDS

    while True:
        try:
            match = LOGGED.search(log_path.read_text(errors="replace"))
        except OSError:
            match = None

        if match:
            return match.group(1) or match.group(2)

        if time.monotonic() >= deadline:
            return None

        time.sleep(0.1)


def observe():
    """Record the renderer of every Session started from now on."""
    original = bench.Session.__init__

    def init(self, path, *rest):
        original(self, path, *rest)
        OBSERVED.append((flag_of(self.wm.args), logged_renderer(path / "log")))

    bench.Session.__init__ = init


def report(requested):
    """Print the renderer actually used; exit with an error when it differs from requested."""
    flags = {flag for flag, _ in OBSERVED}
    logged = {name for _, name in OBSERVED if name}
    used = ", ".join(sorted(logged | flags - {None})) or "unknown"
    sessions = len(OBSERVED)
    note = "" if logged else " (compositor log named no renderer; command-line flag only)"
    print(f"renderer: requested {requested or 'default'}, used {used} in {sessions} sessions{note}")

    if requested and (flags != {requested} or (logged and logged != {requested})):
        raise SystemExit(
            f"renderer {requested} did not take effect: wm flags {sorted(map(str, flags))}, "
            f"logged {sorted(logged) or 'nothing'}. Pass --renderer {requested} to bench-ab; "
            "the sandbox may drop WM_BENCH_RENDERER."
        )
