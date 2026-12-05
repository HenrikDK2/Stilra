"""Screen sharing flows over the private wm_share_v1 protocol, with the test portal."""

import subprocess as sp

from capture_flow import background
from flow_session import HELPER, line
from share_portal import fields, portal_session

FULL = "0,0,320,240"
WIDTH = 320


def crop(pixels, x, y, width, height):
    """A rectangle cut out of a 320-wide RGB frame."""
    rows = (pixels[((y + row) * WIDTH + x) * 3 :][: width * 3] for row in range(height))

    return b"".join(rows)


def halve(pixels, width=WIDTH, height=240):
    """2x2 box average of an RGB frame."""
    out = bytearray()

    for y in range(0, height, 2):
        for x in range(0, width, 2):
            for channel in range(3):
                top = (y * width + x) * 3 + channel
                bottom = top + width * 3
                corners = pixels[top] + pixels[top + 3] + pixels[bottom] + pixels[bottom + 3]
                out.append((corners + 2) // 4)

    return bytes(out)


def frames_listed(events):
    return [token for token in events if token.startswith(("ready:", "failed:"))]


def captures(trace):
    return [row for row in trace if row[0].startswith("capture-")]


def share_pool():
    """Negotiation, pool allocation, full first damage, per-slot damage, idle."""
    with portal_session() as (s, portal):
        patch = background(s, 40)
        bound = portal.bound.split()
        assert bound[:2] == ["portal", "bound"], bound
        bound = fields(bound)
        assert int(bound["cursor"]) & 1, bound
        # Memfd always; dmabuf (2) too where /dev/udmabuf is usable.
        assert int(bound["memory"]) & 1, bound
        assert bound["private"] == "0", bound
        assert bound["config"] == "0,0,0,0,0,1,1", bound

        portal.ok("source out output WM-1")
        offer = portal.negotiate("session main out 1 0 0 0")
        assert offer["serial"] == "1", offer
        assert offer["stream"] == "320x240" and offer["max"] == "320x240", offer
        assert offer["formats"] == "XR24", offer

        pool = portal.cmd("pool main 2").split()
        assert pool[:3] == ["pool", "main", "320x240"], pool
        assert fields(pool)["stride"] == "1280", pool
        assert fields(pool)["fds"] == "2", pool

        portal.ok("arm main 0")
        frame, pixels = portal.frame("main")
        assert frame["crop"] == FULL and frame["rects"] == FULL, frame
        assert pixels == s.pixels()

        # A slot never written is fully damaged, but fills only on new damage.
        portal.ok("arm main 1")
        assert not frames_listed(portal.poll())
        patch(32, 16, 64, 48, 200)
        frame, pixels = portal.frame("main")
        assert frame["rects"] == FULL, frame
        assert pixels == s.pixels()

        # Damage accumulates per slot: slot 0 has not seen the patch yet.
        portal.ok("arm main 0")
        assert not frames_listed(portal.poll())
        patch(40, 20, 8, 8, 100)
        frame, pixels = portal.frame("main")
        assert frame["rects"] == "32,16,64,48", frame
        assert pixels == s.pixels()

        # Static content: arming slot 1 produces nothing.
        portal.ok("arm main 1")
        assert not frames_listed(portal.poll())
        trace = s.finish()

    events = captures(trace)
    sessions = [row for row in events if row[0] == "capture-session"]
    assert any("src=output:WM-1" in row and "via=portal" in row for row in sessions), events
    assert any(row[2:] == ["fmt=XR24", "max=320x240", "mod=shm"] for row in events), events
    assert any(row[0] == "capture-idle" for row in events), events


def share_hdr(*extra, env=None):
    """The portal protocol offers packed PQ and delivers the composed HDR frame."""
    from color_tuning_flow import PATCH, show_patch

    with portal_session("--hdr", "on", *extra, env=env) as (s, portal):
        show_patch(s, "255 40 170")
        portal.ok("source output output WM-1")
        offer = portal.negotiate("session pq output 1 0 0 0")
        assert offer["formats"] == "XR24,XR30", offer

        assert portal.cmd("pool pq 2 1 320 240 1 XR30").startswith("pool pq 320x240")
        portal.ok("arm pq 0")
        frame, pixels = portal.frame("pq")
        assert frame["crop"] == FULL and frame["rects"] == FULL, frame

        x, y = PATCH
        start = (y * 320 + x) * 6
        rgb = tuple(int.from_bytes(pixels[i : i + 2], "big") for i in range(start, start + 6, 2))
        assert rgb == s.frame().pixel(x, y) and max(rgb) > 255, rgb

        offer = portal.negotiate("session embedded output 2 0 0 0")
        assert offer["formats"] == "XR24", offer
        s.finish()


def share_region():
    """A region stream is the cut-out of the output; damage is region-local."""
    with portal_session() as (s, portal):
        patch = background(s, 40)
        patch(24, 8, 48, 32, 160)
        portal.ok("source r region WM-1 32 16 128 96 0")
        offer = portal.negotiate("session r r 1 0 0 0")
        assert offer["stream"] == "128x96", offer
        assert portal.cmd("pool r 2").startswith("pool r 128x96 ")

        portal.ok("arm r 0")
        frame, pixels = portal.frame("r")
        assert frame["crop"] == "0,0,128,96", frame
        assert pixels == crop(s.pixels(), 32, 16, 128, 96)

        portal.ok("arm r 0")
        patch(40, 20, 8, 8, 220)
        frame, pixels = portal.frame("r")
        assert frame["rects"] == "8,4,8,8", frame
        assert pixels == crop(s.pixels(), 32, 16, 128, 96)

        # Damage outside the region produces no frame.
        portal.ok("arm r 0")
        patch(200, 150, 16, 16, 90)
        assert not frames_listed(portal.poll())
        trace = s.finish()

    sessions = [row for row in captures(trace) if row[0] == "capture-session"]
    region = [row for row in sessions if "src=region:32,16,128,96" in row]
    assert any("via=portal" in row for row in region), sessions


def share_switch():
    """A switchable session scales into its stream size; retarget keeps size, no renegotiation."""
    with portal_session() as (s, portal):
        patch = background(s, 40)
        patch(32, 16, 64, 48, 200)
        portal.ok("source out output WM-1")
        portal.ok("source sw switchable out")
        offer = portal.negotiate("session sw sw 1 0 160 120")
        assert offer["stream"] == "160x120" and offer["max"] == "160x120", offer
        assert portal.cmd("pool sw 2").startswith("pool sw 160x120 ")

        portal.ok("arm sw 0")
        frame, pixels = portal.frame("sw")
        assert frame["crop"] == "0,0,160,120", frame
        assert pixels == halve(s.pixels())

        portal.ok("source reg region WM-1 32 16 128 96 0")
        portal.ok("retarget sw reg")
        events = portal.poll()
        assert not [token for token in events if token.startswith(("done:", "state:"))], events

        # Retarget fully damages the next frame at the kept size.
        portal.ok("arm sw 0")
        frame, pixels = portal.frame("sw")
        assert frame["rects"] == "0,0,160,120", frame
        assert frame["crop"] == "0,0,160,120", frame

        # The 128x96 region is never upscaled: centered, black bars around it.
        region = crop(s.pixels(), 32, 16, 128, 96)
        bar = bytes(3 * 16)
        rows = [bytes(160 * 3)] * 12
        rows += [bar + region[y * 384 : (y + 1) * 384] + bar for y in range(96)]
        rows += [bytes(160 * 3)] * 12
        assert pixels == b"".join(rows)
        s.finish()


def share_sources():
    """Ultrawide halves, stills, refresh, and stale captures of a replaced pool."""
    with portal_session("--outputs", "2", config="output WM-2 {\n enabled = no\n}\n") as (s, portal):
        patch = background(s, 40)
        patch(200, 40, 32, 32, 180)
        portal.ok("source out output WM-1")

        portal.ok("source left ultrawide WM-1 1")
        offer = portal.negotiate("session left left 1 0 0 0")
        assert offer["stream"] == "160x240", offer
        portal.cmd("pool left 2")
        portal.ok("arm left 0")
        frame, pixels = portal.frame("left")
        assert pixels == crop(s.pixels(), 0, 0, 160, 240)

        # Damage in the right half does not reach the left half.
        portal.ok("arm left 1")
        assert not frames_listed(portal.poll())
        patch(20, 20, 8, 8, 90)
        assert portal.frame("left")[0]["rects"] == "0,0,160,240"
        portal.ok("arm left 0")
        patch(200, 40, 32, 32, 60)
        assert not frames_listed(portal.poll())

        # Refresh fully damages every slot.
        portal.ok("refresh left")
        assert portal.frame("left")[0]["rects"] == "0,0,160,240"

        # A pending capture of a replaced pool fails as stale.
        portal.ok("arm left 0")
        assert not frames_listed(portal.poll())
        portal.cmd("pool left 3")
        assert portal.cmd("wait left") == "failed left slot=0 reason=0"

        portal.ok("source still still out")
        offer = portal.negotiate("session still still 1 0 0 0")
        assert offer["stream"] == "320x240", offer
        portal.cmd("pool still 2")
        portal.ok("arm still 0")
        assert portal.frame("still")[1] == s.pixels()

        config = s.path / "config/stilra/config"
        config.write_text("")
        line(s.wm.stderr, b"config ok$")
        portal.ok("source second output WM-2")
        portal.negotiate("session second second 1 0 0 0")
        portal.cmd("pool second 2")
        portal.ok("arm second 0")
        _, live = portal.frame("second")
        portal.poll()

        config.write_text("output WM-2 {\n enabled = no\n}\n")
        line(s.wm.stderr, b"config ok$")
        portal.ok("arm second 0")
        _, closed = portal.frame("second")
        assert closed != live
        assert "state:second:3" in portal.poll()

        config.write_text("")
        line(s.wm.stderr, b"config ok$")
        portal.ok("arm second 0")
        assert portal.frame("second")[1] == live
        events = portal.poll()
        assert "state:second:0" in events
        assert not any(token.startswith(("done:second", "stopped:second")) for token in events)
        trace = s.finish()

    sessions = [row for row in captures(trace) if row[0] == "capture-session"]
    assert len(sessions) == 2 and "src=region:0,0,160,240" in sessions[0], sessions


def share_thumbnail():
    """A thumbnail fits the source into its maximum, ends with the picker, never traces."""
    with portal_session() as (s, portal):
        background(s, 70)
        picker = portal.cmd("picker").split()
        assert picker[0] == "picker", picker
        assert fields(picker)["outputs"].startswith("WM-1:0,0,320,240:120:"), picker

        portal.ok("source out output WM-1")
        portal.ok("source thumb thumbnail out 160 100")
        offer = portal.negotiate("session thumb thumb 1 0 0 0")
        assert offer["stream"] == "133x100", offer
        assert portal.cmd("pool thumb 2").startswith("pool thumb 133x100 ")

        portal.ok("arm thumb 0")
        frame, pixels = portal.frame("thumb")
        assert frame["crop"] == "0,0,133,100", frame
        assert pixels == bytes([70]) * (133 * 100 * 3)

        portal.ok("unpicker")
        assert "stopped:thumb:0" in portal.poll()
        trace = s.finish()

    assert not [row for row in trace if row[0] == "capture-session"], captures(trace)


def share_pacing():
    """Frames only for armed slots with damage; pause streams one card frame."""
    with portal_session() as (s, portal):
        patch = background(s, 40)
        portal.ok("source out output WM-1")
        portal.negotiate("session p out 1 0 0 0")
        portal.cmd("pool p 2")

        # Armed with damage pending: filled at once.
        portal.ok("arm p 0")
        assert portal.frame("p")[0]["rects"] == FULL

        # No damage since: nothing until the next damaging compose.
        portal.ok("arm p 0")
        assert not frames_listed(portal.poll())
        patch(8, 8, 16, 16, 120)
        assert portal.frame("p")[0]["rects"] == "8,8,16,16"

        # Slot 1 missed that frame, but the consumer saw it through slot 0: arming
        # it copies nothing until new damage arrives, then it gets the full frame.
        portal.ok("arm p 1")
        assert not frames_listed(portal.poll())
        patch(8, 8, 16, 16, 121)
        assert portal.frame("p")[0]["rects"] == FULL
        portal.ok("arm p 0")
        assert not frames_listed(portal.poll())
        patch(8, 8, 16, 16, 122)
        assert portal.frame("p")[0]["rects"] == "8,8,16,16"

        portal.ok("pause p 1")
        assert "state:p:1" in portal.poll()
        portal.ok("arm p 0")
        assert portal.frame("p")[0]["rects"] == FULL

        # Paused: the card was the one frame.
        portal.ok("arm p 0")
        assert not frames_listed(portal.poll())
        portal.ok("pause p 0")
        events = portal.poll()
        assert "state:p:0" in events, events
        assert portal.frame("p")[0]["rects"] == FULL
        trace = s.finish()

    events = captures(trace)
    assert any(row[0] == "capture-idle" for row in events), events

    # One copy per real frame: first, three patches, pause card, resume card.
    copies = [row for row in events if row[0] == "capture-frame"]
    assert len(copies) == 6, copies


def share_actions():
    """Share key actions reach the portal: picker requests, private mode, stop."""
    with portal_session() as (s, portal):
        background(s, 40)
        portal.ok("ready")
        portal.ok("source out output WM-1")
        portal.negotiate("session plain out 1 0 0 0")

        # No switchable session yet: the switch picker names none.
        s.send("Super+Shift+s")
        assert "picker:0:-" in portal.poll()

        portal.ok("source sw switchable out")
        portal.negotiate("session sw sw 1 0 160 120")
        s.send("Super+Shift+s")
        assert "picker:0:sw" in portal.poll()
        s.send("Print")
        assert "picker:1:-" in portal.poll()

        s.send("Super+Shift+p")
        events = portal.poll()
        assert "private:1" in events, events
        assert "state:sw:2" in events and "state:plain:2" in events, events

        s.send("Super+Shift+x")
        events = portal.poll()
        assert "stopped:sw:1" in events and "stopped:plain:1" in events, events
        trace = s.finish()

    stops = [row for row in captures(trace) if row[0] == "capture-stop"]
    assert stops and all("reason=user" in row for row in stops), stops


def share_launch():
    """Portal environment, private global, scope requests, respawn after exit."""
    with portal_session(env={"WM_TEST_TIME_SCALE": "1000"}, config="") as (s, portal):
        assert portal.env == {
            "XDG_SESSION_TYPE": "wayland",
            "XDG_CURRENT_DESKTOP": "wm",
            "NIXOS_OZONE_WL": "1",
            "ELECTRON_OZONE_PLATFORM_HINT": "auto",
            "WAYLAND_DISPLAY": "wm-test",
        }, portal.env

        # Only the portal connection sees wm_share_v1.
        client = s.process([HELPER, "share-globals"], stderr=sp.PIPE)
        line(client.stderr, rb"globals share=0 launcher=1")
        assert client.wait() == 0

        # A start command spawned before the portal is ready waits for ready, then
        # gets an app scope with its label escaped like a systemd unit name.
        config = s.path / "config/stilra/config"
        config.write_text(f'app foo-bar {{\n start = "{HELPER}" 31 --app-id foo\n}}\n')
        pid = line(s.wm.stderr, rb"^app \d+ foo$").split()[1].decode()
        assert not [token for token in portal.poll() if token.startswith("scope:")]
        portal.ok("ready")
        assert f"scope:{pid}:foo\\x2dbar" in portal.poll()

        # A portal that exits is respawned after the scaled 1 s backoff.
        portal.exit()
        portal.connect()
        assert portal.env["XDG_CURRENT_DESKTOP"] == "wm", portal.env
        assert portal.bound.startswith("portal bound "), portal.bound
        s.finish()
