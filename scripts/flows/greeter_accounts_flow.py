"""Account selection, restriction and per-greeter sign-in preferences."""

import os

from flow_session import scratch
from greeter_flow import (
    DOWN,
    ENTER,
    PROMPT,
    SECRET,
    SUCCESS,
    TAB,
    danger,
    frame_matching,
    greeter,
    keys,
    reference,
    reply,
    request,
)
from input_devices import BTN_LEFT, EV_KEY, EV_REL, REL_X, REL_Y

FIXTURES = "alice bob carol"
STILRA = (["'sh'", "'-c'", "'printf signed-in'"], "wm")
OTHER = (["'/other'", "'two words'", "''\\''quoted'"], "Other:Test")


def click(mouse, x, y):
    mouse.send(1000, (EV_REL, REL_X, -10000), (EV_REL, REL_Y, -10000))
    mouse.send(2000, (EV_REL, REL_X, x), (EV_REL, REL_Y, y))
    mouse.send(3000, (EV_KEY, BTN_LEFT, 1), (EV_KEY, BTN_LEFT, 0))


def picker_frame(frame):
    unit = min(frame.height, 1800)
    left = (frame.width - unit * 408 // 1000) // 2
    top = (frame.height - unit * 338 // 1000) // 2
    title = frame.crop(
        left + unit * 19 // 1000, top + unit * 19 // 1000, unit // 8, unit * 32 // 1000
    )

    return max(title.data) > 180


def complete(s, peer, stream, user, session):
    request(stream, "create_session", username=user)
    reply(peer, PROMPT)
    request(stream, "post_auth_message_response", response="secret")
    reply(peer, SUCCESS)
    command, desktop = session
    request(
        stream,
        "start_session",
        cmd=command,
        env=["XDG_SESSION_TYPE=wayland", f"XDG_CURRENT_DESKTOP={desktop}"],
    )
    reply(peer, SUCCESS)
    assert s.wm.wait(timeout=2) == 0


def multi_user():
    with scratch() as state:
        with greeter(state=state, users=FIXTURES, pointer=True, wallpaper=True) as (
            s,
            keyboard,
            server,
            frames,
            mouse,
        ):
            width, height = (
                int(value) for value in os.getenv("STILRA_GREETER_SIZE", "800x600").split("x")
            )
            unit = min(height, 1800)
            top = (height - unit * 338 // 1000) // 2
            switch = height - unit * 40 // 1000
            click(mouse, width // 2, switch)
            reference("STILRA_GREETER_ACCOUNTS_SCREENSHOT", frame_matching(frames, picker_frame))
            bob = top + sum(unit * part // 1000 for part in (19, 32, 11, 39, 12, 43, 21))
            click(mouse, width // 2, bob)
            frame_matching(frames, lambda frame: not picker_frame(frame))
            keys(keyboard, 30, ENTER)

            with server.accept()[0] as peer, peer.makefile("rb") as stream:
                request(stream, "create_session", username="bob")
                reply(peer, PROMPT)
                request(stream, "post_auth_message_response", response="a")
                reply(
                    peer,
                    {"type": "error", "error_type": "auth_error", "description": "Wrong password"},
                )
                request(stream, "cancel_session")
                reply(peer, SUCCESS)
                frame_matching(frames, danger)

                keys(keyboard, TAB, TAB, ENTER, DOWN, ENTER)
                keys(keyboard, TAB, TAB, TAB, ENTER, DOWN, ENTER, *SECRET, ENTER)
                complete(s, peer, stream, "carol", OTHER)

        assert (state / "stilra/greeter").read_text() == "carol\ncarol\t!greeter-test\n"

        with greeter(state=state, users=FIXTURES) as (s, keyboard, server, _, _):
            keys(keyboard, *SECRET, ENTER)

            with server.accept()[0] as peer, peer.makefile("rb") as stream:
                complete(s, peer, stream, "carol", OTHER)


def restricted_users():
    with scratch() as state:
        prefs = state / "stilra/greeter"
        prefs.parent.mkdir()
        prefs.write_text("carol\nalice\tstilra\ncarol\t!greeter-test\n")

        with greeter(state=state, users="alice bob") as (s, keyboard, server, _, _):
            # The remembered account is absent from the restricted list, so
            # filtering for it leaves only Other user. Enter a manual name.
            keys(
                keyboard, TAB, TAB, ENTER, 46, 30, 19, ENTER, 32, 30, 47, 18, ENTER, *SECRET, ENTER
            )

            with server.accept()[0] as peer, peer.makefile("rb") as stream:
                complete(s, peer, stream, "dave", STILRA)

        assert prefs.read_text() == "dave\nalice\tstilra\ncarol\t!greeter-test\ndave\tstilra\n"
        assert prefs.stat().st_mode & 0o777 == 0o600

        with greeter(state=state, users="") as (s, keyboard, server, _, _):
            keys(keyboard, ENTER, 30, 38, 23, 46, 18, ENTER, *SECRET, ENTER)

            with server.accept()[0] as peer, peer.makefile("rb") as stream:
                complete(s, peer, stream, "alice", STILRA)


FLOWS = {
    "greeter-multi-user": multi_user,
    "greeter-restricted-users": restricted_users,
}
