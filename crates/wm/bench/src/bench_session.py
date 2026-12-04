"""Private session lifecycle, input pacing and procfs sampling."""
from contextlib import contextmanager, ExitStack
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

CLOCK = time.monotonic_ns
SIZE = os.environ.get("WM_BENCH_SIZE","800x600")
WORKERS = 2
TIMEOUT = 4
WARMUP = 4

def stats(values):
    v = sorted(values)

    def rank(p):
        return v[(len(v) * p + 99) // 100 - 1] if v else None

    return dict(
        n=len(v),
        min=v[0] if v else None,
        p50=rank(50),
        p95=rank(95),
        p99=rank(99),
        max=v[-1] if v else None,
    )


def stop(proc):
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    proc.wait()


def receive(proc, expected=None, timeout=TIMEOUT):
    deadline = time.monotonic() + timeout
    while True:
        if not select.select(
            [proc.stdout], [], [], max(0, deadline - time.monotonic())
        )[0]:
            raise TimeoutError(
                f"waiting for {expected or 'send timestamp'} from {proc.args}"
            )
        line = proc.stdout.readline()
        if not line:
            raise RuntimeError(f"{proc.args} closed output")
        value = line.decode().strip()
        if expected is None or value == expected:
            return value


class Session:
    def __init__(self, path, stack, trace, messages, hdr, wallpaper):
        self.path, self.stack = path, stack
        self.bench = Path(os.environ["WM_BENCH_EXE"])
        self.env = os.environ.copy()
        for k in (
            "WAYLAND_SOCKET",
            "DISPLAY",
            "SWAYSOCK",
            "TERM",
            "WM_TERMINAL",
            "WAYLAND_DEBUG",
        ):
            self.env.pop(k, None)
        self.env.update(
            WM_BENCH_SIZE=SIZE,XDG_RUNTIME_DIR=str(path), WAYLAND_DISPLAY="wm-bench", SHELL="/bin/sh"
        )
        for name in (
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
        ):
            self.env[name] = str(path / name)
        # No shell profiles, blinking prompt, or long-lived terminal grandchildren.
        terminal = path / "terminal"
        corpus = path / "terminal-output"
        rng = random.Random(int(self.env.get("WM_BENCH_SEED", 17)))
        words = "build cache target frame output dispatch layout client image compose duration".split()
        with corpus.open("w") as stream:
            for index in range(256):
                message = " ".join(rng.choices(words, k=rng.randrange(3, 12)))
                stream.write(f"{index:04d}  {message}  {rng.randrange(1000)} us\n")

        # After the corpus, cat keeps reading the terminal until the window closes.
        command = "cat"
        if self.env.get("WM_BENCH_LAUNCH") != "synthetic-blank":
            command = f"cat {shlex.quote(str(corpus))} -"
        terminal.write_text(f"#!/bin/sh\nexec foot -o cursor.blink=no {command}\n")
        terminal.chmod(0o700)
        self.log = stack.enter_context((path / "log").open("w+"))
        args = [
            self.env.get("WM_BENCH_WM", self.bench.with_name("wm")),
            "--backend",
            "headless",
            "--socket",
            "wm-bench",
            "--size",
            SIZE,
            "--terminal",
            terminal,
        ]
        if renderer := self.env.get("WM_BENCH_RENDERER"):
            args += ["--renderer", renderer]
        if hdr:
            args += ["--hdr", "on"]
        if config := self.env.get("WM_BENCH_CONFIG"):
            args += ["--config", config]
        if trace:
            args += ["--trace", path / "trace","--trace-events",str(max(1<<18,trace*64))]
        start = CLOCK()
        self.wm = self.process(args, stdout=sp.PIPE, stderr=sp.STDOUT if messages else self.log)
        receive(self.wm, "wm-bench")
        with socket.socket(socket.AF_UNIX) as probe:
            probe.settimeout(TIMEOUT)
            probe.connect(str(path / "wm-bench"))
        self.startup_ns = CLOCK() - start
        if wallpaper and self.env.get("WM_BENCH_WALLPAPER") != "synthetic-none":
            image = path / "desktop.ppm"
            sp.run([self.bench, "wallpaper", SIZE, "29", image], check=True)
            wall = self.process(["env", "WAYLAND_DEBUG=client", self.bench.with_name("wallpaper"),
                                 "-i", image], stderr=sp.PIPE)
            for message in wall.stderr:
                if b"wl_buffer" in message and b"release" in message:
                    break
            else:
                raise RuntimeError("wallpaper exited before first release")
        self.keyboard = self.process(
            [self.bench, "stream"], stdin=sp.PIPE, stdout=sp.PIPE
        )
        receive(self.keyboard, "ready")

    def process(self, args, **kw):
        kw.setdefault("stdout", self.log)
        kw.setdefault("stderr", self.log)
        kw.setdefault("env", self.env)
        p = sp.Popen(args, start_new_session=True, bufsize=0, **kw)
        self.stack.callback(stop, p)
        return p

    def send(self, key):
        self.keyboard.stdin.write((key + "\n").encode())
        return int(receive(self.keyboard))

    def surface(self, animate=False, progress=False, content=None, damage="auto"):
        default_content = content or ("video" if animate else "terminal")
        environment = dict(self.env)
        environment.setdefault("WM_BENCH_CONTENT", default_content)
        environment.setdefault("WM_BENCH_DAMAGE", damage)
        p = self.process(
            [
                self.bench,
                "surface",
                "gated" if progress else ("animate" if animate else "still"),
            ],
            env=environment,
            stdout=sp.PIPE,
            stdin=sp.PIPE if progress else sp.DEVNULL,
        )
        receive(p, "enter")
        return p

    def workers(self):
        return [self.process([self.bench, "busy"]) for _ in range(WORKERS)]

    def finish(self):
        self.send("Super+Shift+E")
        if self.wm.wait(timeout=TIMEOUT):
            raise RuntimeError("wm exited unsuccessfully")


@contextmanager
def session(trace=False, messages=False, hdr=False, wallpaper=True):
    with (
        tempfile.TemporaryDirectory(prefix="wm-bench-") as directory,
        ExitStack() as stack,
    ):
        try:
            current = Session(Path(directory), stack, trace, messages, hdr, wallpaper)
            yield current
            for line in dict.fromkeys((Path(directory) / "log").read_text(errors="replace").splitlines()):
                if line.startswith("content "):
                    print(line, file=sys.stderr)
        except Exception as exc:
            log = Path(directory) / "log"
            if log.exists():
                exc.add_note(log.read_text(errors="replace")[-2000:])
            raise


def cpu_time(pid):
    """Total scheduler runtime of the compositor threads, in nanoseconds."""
    return sum(int(stat.read_text().split()[0])
               for stat in Path(f"/proc/{pid}/task").glob("*/schedstat"))


def fields(path):
    return {
        k: int(v.split()[0])
        for k, v in (
            line.split(":", 1) for line in path.read_text().splitlines() if ":" in line
        )
        if v.strip() and v.split()[0].isdigit()
    }


def sample(pid):
    proc = Path("/proc") / str(pid)
    stat = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    memory = fields(proc / "smaps_rollup")
    try:
        io = fields(proc / "io")
    except OSError:
        io = {}
    switches = [fields(t / "status") for t in (proc / "task").iterdir()]
    return dict(
        cpu_ticks=int(stat[11]) + int(stat[12]),
        rss_kib=memory["Rss"],
        pss_kib=memory["Pss"],
        voluntary=sum(s["voluntary_ctxt_switches"] for s in switches),
        involuntary=sum(s["nonvoluntary_ctxt_switches"] for s in switches),
        read_bytes=io.get("read_bytes"),
        write_bytes=io.get("write_bytes"),
    )


def descendants(pid):
    for task in (Path("/proc") / str(pid) / "task").iterdir():
        for child in map(int, (task / "children").read_text().split()):
            yield child
            yield from descendants(child)


def snapshot(groups):
    values = {}
    for name, pids in groups.items():
        rows = [sample(p) for p in pids]
        values[name] = {
            k: sum(r[k] for r in rows) if all(r[k] is not None for r in rows) else None
            for k in rows[0]
        }
    return values


def window(groups, wait):
    before = snapshot(groups)
    start = CLOCK()
    wait()
    after = snapshot(groups)
    for name, row in after.items():
        for k in row:
            if k not in ("rss_kib", "pss_kib"):
                row[k] = (
                    row[k] - before[name][k]
                    if None not in (row[k], before[name][k])
                    else None
                )
    return dict(elapsed_ns=CLOCK() - start, groups=after)
