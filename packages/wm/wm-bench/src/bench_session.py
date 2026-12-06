"""Private session lifecycle, input pacing and procfs sampling."""

from contextlib import contextmanager, ExitStack
from contextvars import ContextVar
import hashlib
import os
from pathlib import Path
import select
import shlex
import signal
import socket
import subprocess as sp
import tempfile
import random
import sys
import time

from bench_proc import cpu_time as cpu_time
from bench_proc import PhaseTimes
from bench_proc import descendants as descendants
from bench_proc import fields as fields
from bench_proc import sample as sample
from bench_proc import snapshot as snapshot
from bench_proc import sum_counters as sum_counters
from bench_proc import window as window

CLOCK = time.monotonic_ns
SIZE = os.environ.get("WM_BENCH_SIZE", "800x600")
WORKERS = 2
TIMEOUT = 4
WARMUP = 4

WM_SOCKET_NAME = "wm-bench"
# Variables that would make the compositor or its clients leave the private session.
INHERITED_VARIABLES_TO_DROP = (
    "WAYLAND_SOCKET",
    "DISPLAY",
    "SWAYSOCK",
    "TERM",
    "WM_TERMINAL",
    "WAYLAND_DEBUG",
    "STILRA_LOG_DIR",
)
XDG_DIRECTORY_VARIABLES = (
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
)
CORPUS_LINES = 256
CORPUS_WORDS = "build cache target frame output dispatch layout client image compose duration"
DEFAULT_CORPUS_SEED = 17
WALLPAPER_SEED = "29"
MIN_TRACE_EVENTS = 1 << 18
TRACE_EVENTS_PER_ITERATION = 64
LOG_TAIL_CHARS = 2000
resource_observer = ContextVar("resource_observer", default=None)
WALLPAPER_CACHE = "WM_BENCH_WALLPAPER_CACHE"


def wallpaper_image(binary, directory, size):
    """Reuse an immutable PPM within a run. Every session still loads its own client."""
    cache = os.environ.get(WALLPAPER_CACHE)

    if not cache:
        image = directory / "desktop.ppm"
        sp.run([binary, "wallpaper", size, WALLPAPER_SEED, image], check=True)
        return image

    identity = binary.stat()
    inputs = (binary.resolve(), identity.st_dev, identity.st_ino, identity.st_mtime_ns, size)
    key = hashlib.sha256(repr((inputs, WALLPAPER_SEED)).encode()).hexdigest()
    cache_dir = Path(cache)
    cache_dir.mkdir(exist_ok=True)
    image = cache_dir / f"{key}.ppm"

    if not image.exists():
        with tempfile.TemporaryDirectory(dir=cache_dir) as scratch:
            generated = Path(scratch) / "desktop.ppm"
            sp.run([binary, "wallpaper", size, WALLPAPER_SEED, generated], check=True)
            generated.replace(image)

    return image


def stats(values):
    """Nearest-rank summary of nanosecond samples; None fields when empty."""
    ordered = sorted(values)

    def rank(percentile):
        if not ordered:
            return None

        return ordered[(len(ordered) * percentile + 99) // 100 - 1]

    return dict(
        n=len(ordered),
        min=ordered[0] if ordered else None,
        p50=rank(50),
        p95=rank(95),
        p99=rank(99),
        max=ordered[-1] if ordered else None,
    )


def stop(proc):
    """Kill the process group of a bench child and reap it."""
    if proc.poll() is not None:
        return

    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass

    proc.wait()


def receive(proc, expected=None, timeout=TIMEOUT, *, prefix=False):
    """Read stdout until a line matches the expected text or prefix."""
    deadline = time.monotonic() + timeout

    while True:
        remaining = max(0, deadline - time.monotonic())

        if not select.select([proc.stdout], [], [], remaining)[0]:
            raise TimeoutError(f"waiting for {expected or 'send timestamp'} from {proc.args}")

        line = proc.stdout.readline()

        if not line:
            raise RuntimeError(f"{proc.args} closed output")

        value = line.decode().strip()

        if expected is None or (value.startswith(expected) if prefix else value == expected):
            return value


def private_environment(path):
    """Environment of a private session: no inherited display, private XDG dirs."""
    env = os.environ.copy()

    for name in INHERITED_VARIABLES_TO_DROP:
        env.pop(name, None)

    env.update(
        HOME=str(path),
        WM_BENCH_SIZE=SIZE,
        XDG_RUNTIME_DIR=str(path),
        WAYLAND_DISPLAY=WM_SOCKET_NAME,
        SHELL="/bin/sh",
        # Never start wm-portal: it would claim its name on the user's bus.
        WM_PORTAL="",
        WM_TEST_COMPANIONS="off",
        WM_TEST_SHARE_DIRECT="allow",
        # Latency rows time one input to one frame; animations add frames of their own.
        WM_TEST_ANIMATIONS="off",
        WM_TEST_IDLE="on" if env.get("WM_BENCH_IDLE_STAGES") else "off",
    )

    env.update((name, str(path / name)) for name in XDG_DIRECTORY_VARIABLES)

    return env


def write_terminal_launcher(path, env):
    """Write the terminal wrapper script and the corpus it prints; return the script path."""
    # No shell profiles, blinking prompt, or long-lived terminal grandchildren.
    terminal = path / "terminal"
    corpus = path / "terminal-output"
    rng = random.Random(int(env.get("WM_BENCH_SEED", DEFAULT_CORPUS_SEED)))
    words = CORPUS_WORDS.split()

    with corpus.open("w") as stream:
        for index in range(CORPUS_LINES):
            message = " ".join(rng.choices(words, k=rng.randrange(3, 12)))
            stream.write(f"{index:04d}  {message}  {rng.randrange(1000)} us\n")

    # After the corpus, cat keeps reading the terminal until the window closes.
    command = "cat"

    if env.get("WM_BENCH_LAUNCH") != "synthetic-blank":
        command = f"cat {shlex.quote(str(corpus))} -"

    terminal.write_text(f"#!/bin/sh\nexec foot -o cursor.blink=no {command}\n")
    terminal.chmod(0o700)

    return terminal


class Session:
    """One private headless compositor plus its input stream and bench children.

    Every spawned process is registered on `stack` and killed on exit.
    `startup_ns` is the time from spawn to a connectable socket.
    """

    def __init__(self, path, stack, trace, messages, hdr, wallpaper, timing):
        self.path = path
        self.stack = stack
        self.bench = Path(os.environ["WM_BENCH_EXE"])
        self.env = private_environment(path)
        self.timing = timing
        terminal = write_terminal_launcher(path, self.env)
        self.log = stack.enter_context((path / "log").open("w+"))
        args = self.compositor_arguments(terminal, trace, hdr)
        self.started_ns = CLOCK()
        stderr = sp.STDOUT if messages else self.log
        self.wm = self.process(args, stdout=sp.PIPE, stderr=stderr)
        receive(self.wm, WM_SOCKET_NAME)

        with socket.socket(socket.AF_UNIX) as probe:
            probe.settimeout(TIMEOUT)
            probe.connect(str(path / WM_SOCKET_NAME))

        self.startup_ns = CLOCK() - self.started_ns
        self.mark("client-start")

        if wallpaper and self.env.get("WM_BENCH_WALLPAPER") != "synthetic-none":
            wallpaper = self.start_wallpaper()
        else:
            wallpaper = None

        self.keyboard = self.process([self.bench, "stream"], stdin=sp.PIPE, stdout=sp.PIPE)

        if wallpaper is not None:
            self.wait_layer(wallpaper)

        receive(self.keyboard, "ready")

    def mark(self, name):
        if self.timing is not None:
            self.timing.mark(name)

    def trials(self, count, warmup=WARMUP):
        """Return trial indices with optional phase boundaries for an untouched sample count."""
        if self.timing is None:
            return range(count + warmup)

        def timed_trials():
            if warmup:
                self.mark("warmup")
                yield from range(warmup)

            self.mark("measured")
            yield from range(warmup, count + warmup)

        return timed_trials()

    def compositor_arguments(self, terminal, trace, hdr):
        """Command line of the headless compositor under test."""
        args = [
            self.env.get("WM_BENCH_WM", self.bench.with_name("wm")),
            "--backend",
            "headless",
            "--socket",
            WM_SOCKET_NAME,
            "--size",
            SIZE,
            "--terminal",
            terminal,
        ]

        if renderer := self.env.get("WM_BENCH_RENDERER"):
            args += ["--renderer", renderer]

        if hdr:
            args += ["--hdr", "on"]

        # KMS plane scanout against the fake device: the game path of the KMS backend.
        if fake := self.env.get("WM_BENCH_KMS_FAKE"):
            profile = "clock" if fake == "clock" else "default"
            args += ["--planes", "default", "--kms-fake", profile]

            if profile == "clock":
                args += ["--refresh", "120", "--vrr", "off"]
        elif planes := self.env.get("WM_BENCH_PLANES"):
            args += ["--planes", planes]

        if config := self.env.get("WM_BENCH_CONFIG"):
            args += ["--config", config]

        if trace:
            trace_events = max(MIN_TRACE_EVENTS, trace * TRACE_EVENTS_PER_ITERATION)
            args += ["--trace", self.path / "trace", "--trace-events", str(trace_events)]

        return args

    def start_wallpaper(self):
        image = wallpaper_image(self.bench, self.path, SIZE)

        return self.process(
            ["env", "WAYLAND_DEBUG=client", self.bench.with_name("wallpaper"), "-i", image],
            stderr=sp.PIPE,
        )

    def wait_layer(self, process):
        for message in process.stderr:
            if b"wl_surface" in message and b".enter" in message:
                return

        raise RuntimeError(f"{process.args} exited before entering the output")

    def process(self, args, **kwargs):
        """Spawn a child in its own session; it is killed when the session ends."""
        kwargs.setdefault("stdout", self.log)
        kwargs.setdefault("stderr", self.log)
        kwargs.setdefault("env", self.env)
        child = sp.Popen(args, start_new_session=True, bufsize=0, **kwargs)
        self.stack.callback(stop, child)

        return child

    def send(self, key):
        """Inject a key combo; return the injection timestamp in nanoseconds."""
        self.keyboard.stdin.write((key + "\n").encode())
        return int(receive(self.keyboard))

    def surface(self, animate=False, progress=False, content=None, damage="auto"):
        """Start a bench surface client and wait for its first `enter`."""
        default_content = content or ("video" if animate else "terminal")
        environment = dict(self.env)
        environment.setdefault("WM_BENCH_CONTENT", default_content)
        environment.setdefault("WM_BENCH_DAMAGE", damage)

        if progress:
            mode = "gated"
        elif animate:
            mode = "animate"
        else:
            mode = "still"

        client = self.process(
            [self.bench, "surface", mode],
            env=environment,
            stdout=sp.PIPE,
            stdin=sp.PIPE if progress else sp.DEVNULL,
        )
        receive(client, "enter")

        return client

    def workers(self):
        """Start the busy CPU workers that load the machine."""
        return [self.process([self.bench, "busy"]) for _ in range(WORKERS)]

    def finish(self):
        """Quit the compositor through its keybinding and require a clean exit."""
        if observer := resource_observer.get():
            observer(self.wm.pid, "end")

        self.mark("teardown")
        self.send("Super+Shift+E")

        if self.wm.wait(timeout=TIMEOUT):
            raise RuntimeError("wm exited unsuccessfully")


@contextmanager
def session(trace=False, messages=False, hdr=False, wallpaper=True):
    """Run a private session; echo `content ` log lines and attach the log tail to errors."""
    timing = PhaseTimes() if os.environ.get("WM_BENCH_PHASES") else None

    with (
        ExitStack() as profile,
        tempfile.TemporaryDirectory(prefix="wm-bench-") as directory,
        ExitStack() as stack,
    ):
        try:
            if timing is not None:
                profile.callback(timing.report)
                timing.mark("session-start")

            current = Session(Path(directory), stack, trace, messages, hdr, wallpaper, timing)

            if observer := resource_observer.get():
                observer(current.wm.pid, "start")

            yield current
            current.mark("teardown")
            log_text = (Path(directory) / "log").read_text(errors="replace")

            for line in dict.fromkeys(log_text.splitlines()):
                if line.startswith("content "):
                    print(line, file=sys.stderr)
        except Exception as exc:
            log = Path(directory) / "log"

            if log.exists():
                exc.add_note(log.read_text(errors="replace")[-LOG_TAIL_CHARS:])

            raise
