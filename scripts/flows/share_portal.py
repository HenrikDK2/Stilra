"""Test portal over wm_share_v1: the flow-client `share-portal` mode driven through FIFOs.

wm spawns the command in `WM_PORTAL`; the helper reads one command per line and
answers each with exactly one line. Commands (names are flow-chosen labels):

- `ready`, `source NAME output|region|ultrawide|switchable|thumbnail|still|toplevel ARGS...`
- `session NAME SOURCE CURSOR SIZEMODE SW SH [APP_ID [LABEL]]` -> `negotiated ...` | `stopped ...`
- `pool NAME SLOTS [SERIAL [W H [MEMORY]]]` -> `pool NAME WxH stride= size= slots= fds=`
  | `alloc_failed NAME`
- `arm NAME SLOT`, `wait NAME` -> `ready NAME slot= crop= seq= rects=` (pixels in DIR/NAME.rgb)
  | `failed NAME slot= reason=`
- `wait-ready NAME` returns the same delivery without dumping pixels
- `poll` -> `events TOKEN...`; `retarget`, `pause`, `refresh`, `private`, `stop`, `destroy`
- `shortcut SESSION ID TRIGGER`, `unshortcuts SESSION`: GlobalShortcuts. Events
  `shortcut-status:S:ID:BOUND`, `shortcut:S:ID:PRESSED`.
- `viewer NAME ID LABEL`, `unviewer NAME ID`, `ungrant ID`, `grant ID APPKEY LABEL MODE`:
  panel feed. Events `stop-viewer:NAME:ID`, `revoke:ID`, `stopped:NAME:REASON`.
- `await PREFIX` blocks for one event -> `event TOKEN`
- `picker` -> `picker outputs= toplevels= last_region=`; `unpicker`; `exit` -> `bye`
"""

import os
import tempfile
from contextlib import contextmanager
from pathlib import Path

from flow_session import HELPER, session


def fields(words):
    """`key=value` words as a dict; other words are skipped."""
    return dict(word.split("=", 1) for word in words if "=" in word)


class Portal:
    """The helper process wm spawned, reached through its command and reply FIFOs."""

    def __init__(self, path):
        self.path = path
        self.connect()

    def connect(self):
        """Open the FIFOs of the current helper instance and read its startup lines.

        Opening blocks until wm has spawned the helper; the order (commands, then
        replies) matches the helper's.
        """
        self.commands = open(self.path / "cmd", "w", buffering=1)
        self.replies = open(self.path / "out", "rb")
        environment = self.read().split()
        assert environment[:2] == ["portal", "env"], environment
        self.env = fields(environment[2:])
        self.bound = self.read()

    def read(self):
        raw = self.replies.readline()
        assert raw, "portal helper closed its reply FIFO"

        return raw.decode().rstrip("\n")

    def cmd(self, text):
        self.commands.write(text + "\n")

        return self.read()

    def ok(self, text):
        reply = self.cmd(text)
        assert reply == "ok", (text, reply)

    def poll(self):
        """Every async event since the last poll; undelivered frames stay listed."""
        words = self.cmd("poll").split()
        assert words[0] == "events", words

        return words[1:]

    def negotiate(self, text):
        """Create a session; returns the negotiated fields."""
        words = self.cmd(text).split()
        assert words[0] == "negotiated", words

        return fields(words[2:])

    def frame(self, name, *, pixels=True):
        """Wait for the session's next frame and optionally read the RGB crop."""
        command = "wait" if pixels else "wait-ready"
        words = self.cmd(f"{command} {name}").split()
        assert words[:2] == ["ready", name], words

        return fields(words[2:]), (self.path / f"{name}.rgb").read_bytes() if pixels else None

    def exit(self):
        """Let the helper exit as a crashed portal would; wm respawns it."""
        assert self.cmd("exit") == "bye"

        # EOF on the replies means the helper closed both FIFOs. Reconnecting earlier
        # could pair with its still-open ends instead of the respawned helper's.
        assert self.replies.read() == b"", "portal helper wrote after bye"
        self.close()

    def close(self):
        for stream in (self.commands, self.replies):
            try:
                stream.close()
            except BrokenPipeError:
                pass


@contextmanager
def portal_session(*extra, env=None, config=None):
    """A headless session whose portal is the test helper; yields (session, portal).

    The FIFOs live in their own directory because they must exist before wm starts.
    """
    with tempfile.TemporaryDirectory(prefix="wm-portal-") as directory:
        path = Path(directory)
        os.mkfifo(path / "cmd")
        os.mkfifo(path / "out")
        # The helper stays out of WAYLAND_DEBUG: its lines would interleave with the panel's.
        command = f"env -u WAYLAND_DEBUG {HELPER} share-portal {path}/cmd {path}/out {path}"

        with session(*extra, env={"WM_PORTAL": command, **(env or {})}, config=config) as s:
            portal = Portal(path)

            try:
                yield s, portal
            finally:
                portal.close()
