"""Portal GlobalShortcuts and compositor screen sharing keybindings."""

from capture_flow import background
from share_flow import captures
from share_portal import portal_session


def share_actions():
    """Share key actions send private mode and stop to the portal."""
    with portal_session() as (s, portal):
        background(s, 40)
        portal.ok("ready")
        portal.ok("source out output WM-1")
        portal.negotiate("session plain out 1 0 0 0")

        portal.ok("source sw switchable out")
        portal.negotiate("session sw sw 1 0 160 120")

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


def picker_print_unbound():
    """Former picker shortcuts never request a picker."""
    with portal_session() as (s, portal):
        portal.ok("ready")
        s.send("Print", "Shift+Print", "Super+Shift+s", "Super+Shift+p")
        events = portal.poll()
        assert "private:1" in events, events
        assert not any(event.startswith("picker:") for event in events), events
        s.finish()


def share_shortcuts():
    """Bound combos reach the portal; wm binds, duplicates and bad triggers are rejected."""
    with portal_session() as (s, portal):
        portal.ok("ready")

        portal.ok("shortcut sess a ctrl+alt+a")
        portal.ok("shortcut sess wm super+shift+x")
        portal.ok("shortcut sess twin ctrl+alt+a")
        portal.ok("shortcut sess bad ctrl+alt+nonsense")
        events = portal.poll()
        assert "shortcut-status:sess:a:1" in events, events
        assert "shortcut-status:sess:wm:0" in events, events
        assert "shortcut-status:sess:twin:0" in events, events
        assert "shortcut-status:sess:bad:0" in events, events

        # Press and release both arrive, release after the modifiers changed.
        s.send("Ctrl+Alt+a")
        events = portal.poll()
        assert [token for token in events if token.startswith("shortcut:")] == [
            "shortcut:sess:a:1",
            "shortcut:sess:a:0",
        ], events

        # NUM: the combo fires only while Num Lock is on.
        portal.ok("shortcut sess num num+ctrl+n")
        assert "shortcut-status:sess:num:1" in portal.poll()
        s.send("Ctrl+n")
        assert not [token for token in portal.poll() if token.startswith("shortcut:")]
        s.send("NumLock", "Ctrl+n")
        assert not [token for token in portal.poll() if token.startswith("shortcut:")]
        s.send("Num+Ctrl+n")
        events = portal.poll()
        assert "shortcut:sess:num:1" in events, events

        # A compositor binding still wins.
        s.send("Super+Shift+x")
        events = portal.poll()
        assert not [token for token in events if token.startswith("shortcut:")], events

        # An unbound session no longer receives its combo.
        portal.ok("unshortcuts sess")
        s.send("Ctrl+Alt+a")
        assert not [token for token in portal.poll() if token.startswith("shortcut:")]

        trace = s.finish()

    assert ["shortcut", "a:1"] in trace and ["shortcut", "a:0"] in trace, trace
