"""Portal stream cursor modes: embedded into the pixels, or sent as metadata events."""

from capture_cursor_flow import SPRITE_H, SPRITE_W, expected, move
from capture_flow import background
from share_portal import portal_session

EMBEDDED = 2
METADATA = 4


def cursor_events(events):
    return [token for token in events if token.startswith(("cursor:", "cursor-image:"))]


def share_cursor_embedded():
    """Embedded: sprite blended at the hotspot; pointer-only motion fills a cursor-only frame."""
    with portal_session() as (s, portal):
        background(s, 40)
        bound = portal.bound.split()
        assert int([word for word in bound if word.startswith("cursor=")][0][7:]) == 7, bound

        move(s, 100, 50)
        portal.ok("source out output WM-1")
        portal.negotiate(f"session main out {EMBEDDED} 0 0 0")
        portal.cmd("pool main 2")
        portal.ok("arm main 0")
        frame, pixels = portal.frame("main")
        base = s.pixels()
        assert base == bytes([40]) * (320 * 240 * 3), "the on-screen frame never holds the cursor"
        assert pixels == expected(base, (100, 50))

        portal.ok("arm main 1")
        move(s, 200, 100)
        frame, pixels = portal.frame("main")
        assert pixels == expected(base, (200, 100))

        # Slot 0 last showed the sprite at (100, 50): it also missed the (200, 100) move.
        portal.ok("arm main 0")
        move(s, 250, 150)
        frame, pixels = portal.frame("main")
        assert frame["rects"] == "100,50,10,20;200,100,10,20;250,150,10,20", frame
        assert pixels == expected(base, (250, 150))
        assert not cursor_events(portal.poll())
        s.finish()


def share_cursor_metadata():
    """Metadata: no sprite in the pixels; image once, position per move, no video frame."""
    with portal_session() as (s, portal):
        background(s, 40)
        move(s, 100, 50)
        portal.ok("source out output WM-1")
        portal.negotiate(f"session main out {METADATA} 0 0 0")
        portal.cmd("pool main 2")
        portal.ok("arm main 0")
        frame, pixels = portal.frame("main")
        assert pixels == bytes([40]) * (320 * 240 * 3), "metadata streams carry no sprite"

        events = cursor_events(portal.poll())
        image = f"cursor-image:main:{SPRITE_W}x{SPRITE_H}:0,0:1"
        assert events == [image, "cursor:main:100,50,1"], events

        # Motion alone sends the position, not the image, and no video frame.
        move(s, 200, 100)
        portal.ok("arm main 1")
        assert cursor_events(portal.poll()) == ["cursor:main:200,100,1"]
        s.finish()
