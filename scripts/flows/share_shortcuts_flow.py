"""Portal GlobalShortcuts over wm_share_v1 v2, with the test portal."""

from share_portal import portal_session


def share_shortcuts():
    """Bound combos reach the portal; wm binds, duplicates and bad triggers are rejected."""
    with portal_session() as (s, portal):
        portal.ok("ready")

        portal.ok("shortcut sess a ctrl+alt+a")
        portal.ok("shortcut sess wm print")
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

        # The wm key bind of Print still wins: it opens the picker.
        s.send("Print")
        events = portal.poll()
        assert "picker:1:-" in events, events
        assert not [token for token in events if token.startswith("shortcut:")], events

        # An unbound session no longer receives its combo.
        portal.ok("unshortcuts sess")
        s.send("Ctrl+Alt+a")
        assert not [token for token in portal.poll() if token.startswith("shortcut:")]

        trace = s.finish()

    assert ["shortcut", "a:1"] in trace and ["shortcut", "a:0"] in trace, trace
