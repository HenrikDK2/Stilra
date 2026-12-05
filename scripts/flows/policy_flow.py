"""Direct-capture policy flows: refusal, consent answers, saved answers, list gating."""

import os
import shutil
import stat
import subprocess as sp
import tempfile
import time
from pathlib import Path

from capture_window_flow import SharedWindow
from flow_session import HELPER, line, session
from share_portal import portal_session

EXE = os.path.realpath(HELPER)
ASK = {"WM_TEST_SHARE_DIRECT": "ask"}
OUTPUT = f"consent:{EXE}::0:WM-1"
TOPLEVELS = f"consent:{EXE}::1:"


class Client:
    """A policy client: stdin commands, one stderr line per observation."""

    def __init__(self, s, mode, helper=HELPER, **options):
        self.process = s.process([helper, mode], stdin=sp.PIPE, stderr=sp.PIPE, **options)

    def send(self, text):
        self.process.stdin.write(f"{text}\n".encode())
        self.process.stdin.flush()

    def expect(self, pattern):
        return line(self.process.stderr, pattern.encode())

    def exit(self):
        self.send("x")
        assert self.process.wait() == 0


def consents(portal):
    return [token for token in portal.poll() if token.startswith("consent")]


def capture_rows(trace):
    return [row for row in trace if row[0].startswith("capture-")]


def assert_held(rows):
    """No frame is delivered before the first consent answer."""
    names = [row[0] for row in rows]
    assert names.index("capture-consent") < names.index("capture-frame"), rows


def request_frame(client, portal, number=0):
    """Open a session, request its frame, and return the consent dialogs now open."""
    client.send("s")
    client.expect(f"session {number} ready")
    client.send(f"f {number}")
    client.expect(f"frame {number} requested")

    return consents(portal)


def deliver(client, number=0):
    client.send("s")
    client.expect(f"session {number} ready")
    client.send(f"f {number}")
    client.expect(f"frame {number} ready")


def policy_deny():
    """`direct = deny`: sessions stop at creation, the list is not advertised."""
    with session(env={"WM_TEST_SHARE_DIRECT": "deny"}) as s:
        ext = Client(s, "policy-ext")
        ext.send("s")
        ext.expect("session 0 stopped")
        ext.exit()

        wlr = Client(s, "policy-wlr")
        wlr.send("c")
        wlr.expect("wlr failed")
        wlr.exit()

        Client(s, "policy-list").expect("list absent")
        trace = s.finish()

    assert capture_rows(trace) == [
        ["capture-stop", "id=1", "reason=denied"],
        ["capture-stop", "id=2", "reason=denied"],
    ], trace


def share_direct_config(default, rule=None):
    """A config with `screenshare.direct` and, optionally, a `share-direct` rule for the helper."""
    text = f"screenshare {{\n    direct = {default}\n}}\n"

    if rule:
        text += f"app {os.path.basename(EXE)} {{\n    share-direct = {rule}\n}}\n"

    return text


def policy_rule():
    """`share-direct` beats `screenshare.direct`; a reload applies both."""
    with session(config=share_direct_config("deny", rule="allow")) as s:
        ext = Client(s, "policy-ext")
        deliver(ext)

        for number in range(1, 16):
            ext.send("s")
            ext.expect(f"^session {number} ready$")

        ext.send("s")
        ext.expect("^session 16 stopped$")
        ext.send("d 0")
        ext.expect("^session 0 destroyed$")
        deliver(ext, number=17)
        ext.exit()

        (s.path / "config/stilra/config").write_text(share_direct_config("allow", rule="deny"))
        line(s.wm.stderr, b"^config ok$")
        ext = Client(s, "policy-ext")
        ext.send("s")
        ext.expect("session 0 stopped")
        ext.exit()

        (s.path / "config/stilra/config").write_text(share_direct_config("deny"))
        line(s.wm.stderr, b"^config ok$")
        ext = Client(s, "policy-ext")
        ext.send("s")
        ext.expect("session 0 stopped")
        ext.exit()
        s.finish()


def policy_no_portal():
    """`ask` without a ready portal denies; the list stays empty."""
    with session(env=ASK) as s:
        s.client(60)
        ext = Client(s, "policy-ext")
        ext.send("s")
        ext.expect("session 0 stopped")
        ext.exit()

        listing = Client(s, "policy-list")
        listing.expect("list bound 0")
        listing.send("r")
        listing.expect("list 0")
        listing.exit()
        trace = s.finish()

    assert capture_rows(trace) == [["capture-stop", "id=1", "reason=denied"]], trace


def policy_allow():
    """`allow`: no dialog; frames and the list work at once."""
    with portal_session(env={"WM_TEST_SHARE_DIRECT": "allow"}) as (s, portal):
        portal.ok("ready")
        s.client(60)
        ext = Client(s, "policy-ext")
        deliver(ext)
        assert not consents(portal)

        listing = Client(s, "policy-list")
        listing.expect("list bound")
        listing.send("w")
        listing.expect("list listed 1")
        assert not consents(portal)
        s.finish()


def policy_once():
    """`once` allows the held session; the next session asks again; deny sticks."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-ext")
        assert request_frame(client, portal) == [OUTPUT]
        portal.ok("consent once")
        client.expect("frame 0 ready")

        assert request_frame(client, portal, 1) == [OUTPUT]
        portal.ok("consent deny")
        client.expect("session 1 stopped")
        client.expect("frame 1 failed")

        # The denial holds for the connection: no second dialog.
        client.send("s")
        client.expect("session 2 stopped")
        assert not consents(portal)
        client.exit()
        trace = s.finish()

    rows = capture_rows(trace)
    assert ["capture-consent", "id=1", f"exe={EXE}", "answer=once"] in rows, rows
    assert ["capture-consent", "id=2", f"exe={EXE}", "answer=deny"] in rows, rows
    assert ["capture-stop", "id=2", "reason=denied"] in rows, rows
    assert ["capture-stop", "id=3", "reason=denied"] in rows, rows
    assert [row[1] for row in rows if row[0] == "capture-frame"] == ["id=1"], rows
    assert_held(rows)


def policy_session():
    """`session` allows the connection's later sessions, not another connection."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-ext")
        assert request_frame(client, portal) == [OUTPUT]
        portal.ok("consent session")
        client.expect("frame 0 ready")

        deliver(client, 1)
        assert not consents(portal)
        client.exit()

        other = Client(s, "policy-ext")
        assert request_frame(other, portal) == [OUTPUT]
        portal.ok("consent deny")
        other.expect("frame 0 failed")
        trace = s.finish()

    answers = [row[3] for row in capture_rows(trace) if row[0] == "capture-consent"]
    assert answers == ["answer=session", "answer=deny"], trace


def policy_always():
    """`always` saves the exe path, mode 0600; a later connection needs no dialog."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-ext")
        assert request_frame(client, portal) == [OUTPUT]
        portal.ok("consent always")
        client.expect("frame 0 ready")

        saved = s.path / "state/stilra/share-direct"
        assert saved.read_text() == f"{EXE}\n"
        assert stat.S_IMODE(saved.stat().st_mode) == 0o600
        client.exit()

        deliver(Client(s, "policy-ext"))
        assert not consents(portal)
        s.finish()


def policy_saved():
    """A saved exe path is allowed after a restart; another executable still asks."""
    with tempfile.TemporaryDirectory(prefix="wm-state-") as state:
        saved = Path(state) / "stilra/share-direct"
        saved.parent.mkdir()
        saved.write_text(f"{EXE}\n")
        other = Path(state) / "other-client"
        shutil.copy(HELPER, other)

        with portal_session(env={**ASK, "XDG_STATE_HOME": state}) as (s, portal):
            portal.ok("ready")
            deliver(Client(s, "policy-ext"))
            assert not consents(portal)

            client = Client(s, "policy-ext", other)
            assert request_frame(client, portal) == [f"consent:{other}::0:WM-1"]
            portal.ok("consent deny")
            client.expect("frame 0 failed")
            s.finish()


def policy_wlr():
    """wlr-screencopy asks once per manager session; deny fails the frame and sticks."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-wlr")
        client.send("c")
        client.expect("wlr requested")
        assert consents(portal) == [OUTPUT]
        portal.ok("consent once")
        client.expect("wlr ready")

        client.send("c")
        client.expect("wlr ready")
        assert not consents(portal)
        client.exit()

        other = Client(s, "policy-wlr")
        other.send("c")
        other.expect("wlr requested")
        assert consents(portal) == [OUTPUT]
        portal.ok("consent deny")
        other.expect("wlr failed")

        other.send("c")
        other.expect("wlr failed")
        assert not consents(portal)
        trace = s.finish()

    assert_held(capture_rows(trace))


def policy_list():
    """Under `ask` the list stays empty until allowed."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        s.client(60)
        listing = Client(s, "policy-list")
        listing.expect("list bound 0")
        assert consents(portal) == [TOPLEVELS]
        portal.ok("consent once")
        listing.send("w")
        listing.expect("list listed 1")

        refused = Client(s, "policy-list")
        refused.expect("list bound 0")
        assert consents(portal) == [TOPLEVELS]
        portal.ok("consent deny")
        refused.send("r")
        refused.expect("list 0")
        s.finish()


def policy_portal_lost():
    """A portal that exits while asking denies the held session."""
    with portal_session(env={**ASK, "WM_TEST_TIME_SCALE": "40"}) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-ext")
        assert request_frame(client, portal) == [OUTPUT]
        start = time.monotonic_ns()
        portal.exit()
        client.expect("session 0 stopped")
        client.expect("frame 0 failed")
        portal.connect()
        first = time.monotonic_ns() - start

        start = time.monotonic_ns()
        portal.exit()
        portal.connect()
        second = time.monotonic_ns() - start

        portal.ok("ready")
        start = time.monotonic_ns()
        portal.exit()
        portal.connect()
        reset = time.monotonic_ns() - start
        trace = s.finish()

    assert 25_000_000 <= first < 50_000_000 <= second, (first, second)
    assert 25_000_000 <= reset < 50_000_000, reset
    assert ["capture-stop", "id=1", "reason=denied"] in capture_rows(trace), trace


def policy_cancelled():
    """A client that leaves while asked cancels its dialog."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        s.client(60)
        listing = Client(s, "policy-list")
        listing.expect("list bound 0")
        assert consents(portal) == [TOPLEVELS]
        listing.exit()

        # The second poll's roundtrip delivers events sent during the first.
        assert "consent-cancelled" in portal.poll() + portal.poll()
        s.finish()


def policy_window():
    """A toplevel source asks as a window after the list; deny stops its session."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        SharedWindow(s, 60)
        out = s.path / "captured"
        args = [HELPER, "capture-window", str(out), "shared"]
        capture = s.process(args, stdin=sp.PIPE, stderr=sp.PIPE)

        # The client binds the toplevel list first: one dialog for it, one for the session.
        portal.ok("await-consent")
        assert consents(portal) == [TOPLEVELS]
        portal.ok("consent once")
        line(capture.stderr, b"capture ready")
        capture.stdin.write(b"f\n")
        capture.stdin.flush()
        line(capture.stderr, b"capture requested")

        asked = consents(portal)
        assert len(asked) == 1 and asked[0].startswith(TOPLEVELS), asked
        portal.ok("consent deny")
        line(capture.stderr, b"capture failed")
        trace = s.finish()

    assert ["capture-stop", "id=1", "reason=denied"] in capture_rows(trace), trace


def policy_cursor():
    """`ask`: a cursor session reports the pointer only once a session is allowed."""

    def until(client, marker):
        rows = []

        while (row := client.process.stderr.readline()) != marker:
            rows.append(row)

        return rows

    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-ext")
        client.send("c")
        client.send("s")
        client.send("f 0")

        # Consent pending: the frame waits and no cursor event reaches the client.
        pending = until(client, b"frame 0 requested\n")
        assert b"session 0 ready\n" in pending, pending
        assert not [row for row in pending if row.startswith(b"cursor")], pending
        assert consents(portal) == [OUTPUT]

        portal.ok("consent once")
        client.send("p")
        allowed = until(client, b"synced\n")
        assert b"frame 0 ready\n" in allowed and b"cursor enter\n" in allowed, allowed
        client.exit()
        s.finish()
