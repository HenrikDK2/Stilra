"""Private headless session and event-driven flow helpers."""

import os
import re
import signal
import subprocess as sp
import sys
import tempfile
from collections import deque
from contextlib import contextmanager, ExitStack
from pathlib import Path

from frame_pixels import Frame
from session_io import dump_frame, log_lines, phase

BIN = Path(sys.argv[1]).resolve()
HELPER = BIN / "examples/flow-client"


def line(stream, pattern):
    tail = deque(maxlen=48)
    name = {
        b"entered": "client_startup",
        b"frame done": "first_frame",
        b"panel-frame-ready": "first_frame",
    }.get(pattern)

    try:
        with phase(name):
            for raw in stream:
                tail.append(raw)

                if re.search(pattern, raw):
                    return raw
    except TimeoutError as error:
        error.add_note(f"waiting for {pattern!r}\n" + b"".join(tail).decode(errors="replace"))
        raise

    raise AssertionError(f"EOF waiting for {pattern!r}\n" + b"".join(tail).decode(errors="replace"))


def lines_with_log(stream, diagnostic, *events):
    """Wait for ordered trace events and one independently buffered log record."""
    for event in events:
        if diagnostic is not None:
            observed = line(stream, b"(?:" + event + b")|(?:" + diagnostic + b")")

            if not re.search(diagnostic, observed):
                continue

            diagnostic = None

        line(stream, event)

    if diagnostic is not None:
        line(stream, diagnostic)


class Session:
    @phase("wm_startup")
    def __init__(self, path, stack, extra, env, config, wm):
        self.path, self.stack = path, stack
        self.env = dict(
            os.environ,
            XDG_RUNTIME_DIR=str(path),
            WAYLAND_DISPLAY="wm-test",
            SHELL="/bin/sh",
            XDG_CONFIG_HOME=str(path / "config"),
            XDG_STATE_HOME=str(path / "state"),
            XDG_PICTURES_DIR=str(path / "pictures"),
            DBUS_SESSION_BUS_ADDRESS=f"unix:path={path}/session-bus",
            DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={path}/system-bus",
            PULSE_SERVER=f"unix:{path}/pulse",
            WM_PANEL_BACKLIGHT_ROOT=str(path / "backlight"),
            # Flows run without wm-portal unless their env names one.
            WM_PORTAL="",
            # Direct capture clients are allowed unless a flow tests the policy.
            WM_TEST_SHARE_DIRECT="allow",
            # Frames settle at once unless a flow tests animations.
            WM_TEST_ANIMATIONS="off",
            # No idle stages unless a flow tests them.
            WM_TEST_IDLE="off",
            # The panel starts by default; flows opt in with a `panel` setting.
            WM_TEST_COMPANIONS="off",
        )
        self.env.pop("WM_TERMINAL", None)
        self.env.pop("WM_LAUNCHER", None)
        self.env.pop("WAYLAND_DEBUG", None)
        self.env.pop("STILRA_DEFAULT_CONFIG", None)
        self.env.pop("STILRA_LOG_DIR", None)

        for name, value in (env or {}).items():
            # A `None` value unsets the variable.
            if value is None:
                self.env.pop(name, None)
            else:
                self.env[name] = value

        if config is not None:
            config_path = path / "config/stilra/config"
            config_path.parent.mkdir(parents=True)
            config_path.write_text(config)

        for var in ("WAYLAND_SOCKET", "DISPLAY"):
            self.env.pop(var, None)

        selection = "VK_LOADER_DRIVERS_SELECT"
        driver_override = self.env.keys() & {selection, "VK_DRIVER_FILES", "VK_ICD_FILENAMES"}
        wm_env = {"VK_LOADER_LAYERS_DISABLE": (env or {}).get("VK_LOADER_LAYERS_DISABLE", "*")}

        # Skip hardware ICD initialization when a fixture explicitly requests lavapipe.
        if not driver_override:
            if self.env.get("WM_COPY_FLOW_NODE") == "0":
                self.env[selection] = "lvp_icd*"
            elif self.env.get("WM_VK_RENDER_NODE") == "0":
                wm_env[selection] = "lvp_icd*"

        self.wm = self.process(
            [
                wm,
                "--backend",
                "headless",
                "--socket",
                "wm-test",
                "--size",
                "320x240",
                "--dump",
                path / "frame",
                "--trace",
                path / "trace",
                *extra,
            ],
            env=wm_env,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        )
        assert self.wm.stdout.readline() == b"wm-test\n"
        self.fd = os.pidfd_open(self.wm.pid)
        stack.callback(os.close, self.fd)

    def app_log(self, app_id):
        """Yield new lines from a private app log, starting at its beginning."""
        state = self.env.get("STILRA_LOG_DIR") or Path(self.env["XDG_STATE_HOME"]) / "stilra/logs"

        return log_lines(Path(state) / "apps" / f"{app_id}.log", self.stack)

    def process(self, args, env=None, **kw):
        """Run `args` in the session environment plus `env`; it is killed when the session ends.

        A `None` value in `env` unsets the variable.
        """
        merged = dict(self.env, **(env or {}))
        merged = {name: value for name, value in merged.items() if value is not None}

        with phase(None if Path(args[0]).name == "wm" else "client_startup"):
            p = sp.Popen(args, env=merged, start_new_session=True, **kw)

        @phase("teardown")
        def stop():
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

            p.wait()

        self.stack.callback(stop)

        return p

    def send(self, *keys):
        sp.run(
            [BIN / "wm-bench", "key", *keys],
            env=self.env,
            stdout=sp.DEVNULL,
            check=True,
        )

    def frame(self, *samples):
        """Ask wm for a frame dump and return it as a Frame; each `(x, y, color)` is asserted.

        `color` is a gray level or an RGB `bytes`.
        """
        frame = Frame.parse(dump_frame(self.fd, self.path / "frame"))

        for x, y, color in samples:
            expected = (color,) * 3 if isinstance(color, int) else tuple(color)
            assert frame.pixel(x, y) == expected, (x, y, frame.pixel(x, y), expected)

        return frame

    def pixels(self, *samples):
        """Raw RGB bytes of a fresh 320x240 SDR frame; see `frame` for `samples`."""
        frame = self.frame(*samples)
        assert (frame.width, frame.height, frame.maxval) == (320, 240, 255), frame

        return bytes(frame.data)

    def client(self, color, *args):
        p = self.process([HELPER, str(color), *args], stderr=sp.PIPE)
        line(p.stderr, b"entered")

        return p

    @phase("teardown")
    def finish(self, mod="Super"):
        # The stream sends without a roundtrip after the exit key.
        p = self.process([BIN / "wm-bench", "stream"], stdin=sp.PIPE, stdout=sp.PIPE)
        line(p.stdout, b"ready")
        p.stdin.write(f"{mod}+Shift+E\n".encode())
        p.stdin.flush()
        assert self.wm.wait() == 0
        assert not (self.path / "wm-test").exists() and not (self.path / "wm-test.lock").exists()

        with phase("trace"):
            return [s.split()[1:] for s in (self.path / "trace").read_text().splitlines()]


@contextmanager
def app_session(program, *args, ready, config=None, env=None, client_env=None):
    """Start a private wm and client, yielding both after stderr matches ready."""
    with session(config=config, env=env) as display:
        client = display.process(
            [BIN / program, *args], env=client_env, stdout=sp.PIPE, stderr=sp.PIPE
        )
        line(client.stderr, ready)
        yield display, client
        display.finish()


@contextmanager
def scratch(prefix="wm-flow-"):
    """A temporary directory (Path) for files a flow must create before its session starts."""
    with tempfile.TemporaryDirectory(prefix=prefix) as directory:
        yield Path(directory)


@contextmanager
def session(*extra, env=None, config=None, wm=BIN / "wm"):
    with scratch() as directory, ExitStack() as stack:
        current = Session(directory, stack, extra, env, config, wm)

        try:
            yield current
        except TimeoutError as error:
            # Headless wm flushes its in-memory trace on graceful exit.
            if current.wm.poll() is None:
                signal.pidfd_send_signal(current.fd, signal.SIGUSR2)

                try:
                    current.wm.wait(timeout=1)
                except sp.TimeoutExpired:
                    error.add_note("wm did not exit to flush trace")

            trace = current.path / "trace"

            if trace.exists():
                error.add_note("wm trace tail:\n" + "\n".join(trace.read_text().splitlines()[-12:]))

            raise
