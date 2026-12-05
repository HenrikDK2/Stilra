"""Account selection, restriction and per-greeter sign-in preferences."""

from flow_session import scratch
from greeter_flow import (
    DOWN,
    ENTER,
    PROMPT,
    RIGHT,
    SECRET,
    SUCCESS,
    TAB,
    greeter,
    keys,
    reply,
    request,
)
from greeter_frames import danger, focused, frame_matching, submit_arrow
from input_devices import BTN_LEFT, EV_KEY, EV_REL, REL_X, REL_Y

FIXTURES = "alice bob carol"
LEFT = 105
STILRA = (["'sh'", "'-c'", "'printf signed-in'"], "wm")
OTHER = (["'/other'", "'two words'", "''\\''quoted'"], "Other:Test")


def click(mouse, x, y):
    mouse.send(1000, (EV_REL, REL_X, -10000), (EV_REL, REL_Y, -10000))
    mouse.send(2000, (EV_REL, REL_X, x), (EV_REL, REL_Y, y))
    mouse.send(3000, (EV_KEY, BTN_LEFT, 1), (EV_KEY, BTN_LEFT, 0))


def portrait(frame):
    unit = min(frame.height, 1800)
    top = (frame.height - unit * 338 // 1000) // 2
    side = unit // 10

    return frame.crop((frame.width - side) // 2, top + unit * 24 // 1000, side, side)


def empty_answer(frame):
    return not submit_arrow(frame) and focused(frame, answer=True)


def click_next(mouse, frame):
    unit = min(frame.height, 1800)
    pitch = min(unit * 145 // 1000, frame.width // 5)
    top = (frame.height - unit * 338 // 1000) // 2
    click(mouse, frame.width // 2 + pitch, top + unit * 24 // 1000 + unit // 20)


def transition(frames, original):
    frame_matching(frames, lambda frame: empty_answer(frame) and portrait(frame) != original)
    frame_matching(frames, lambda frame: empty_answer(frame) and portrait(frame) == original)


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
        with greeter(state=state, users=FIXTURES, pointer=True) as (
            s,
            keyboard,
            server,
            frames,
            mouse,
        ):
            keys(keyboard, 30)
            filled = frame_matching(frames, submit_arrow)
            click_next(mouse, filled)
            frame_matching(frames, empty_answer)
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

                keys(keyboard, RIGHT)
                frame_matching(frames, empty_answer)
                keys(keyboard, TAB, TAB, TAB, ENTER, DOWN, ENTER, *SECRET, ENTER)
                complete(s, peer, stream, "carol", OTHER)

        assert (state / "stilra/greeter").read_text() == "carol\ncarol\t!greeter-test\n"

        with greeter(state=state, users=FIXTURES) as (s, keyboard, server, _, _):
            keys(keyboard, *SECRET, ENTER)

            with server.accept()[0] as peer, peer.makefile("rb") as stream:
                complete(s, peer, stream, "carol", OTHER)


def animated():
    with greeter(users=FIXTURES, pointer=True, motion="yes") as (
        s,
        keyboard,
        server,
        frames,
        mouse,
    ):
        keys(keyboard, 30)
        filled = frame_matching(frames, submit_arrow)
        original = portrait(filled)
        click_next(mouse, filled)
        transition(frames, original)

        keys(keyboard, 30)
        frame_matching(frames, submit_arrow)
        keys(keyboard, RIGHT)
        transition(frames, original)
        keys(keyboard, *SECRET, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            complete(s, peer, stream, "carol", STILRA)


def no_animation():
    with scratch() as state:
        prefs = state / "stilra/greeter"
        prefs.parent.mkdir()
        prefs.write_text("bob\n")

        with greeter(state=state, users=FIXTURES, motion="no") as (s, keyboard, server, frames, _):
            keys(keyboard, 30)
            filled = frame_matching(frames, submit_arrow)
            keys(keyboard, LEFT)
            settled = frame_matching(frames, empty_answer)
            assert portrait(settled) == portrait(filled)
            keys(keyboard, *SECRET, ENTER)

            with server.accept()[0] as peer, peer.makefile("rb") as stream:
                complete(s, peer, stream, "alice", STILRA)


def restricted_users():
    with scratch() as state:
        prefs = state / "stilra/greeter"
        prefs.parent.mkdir()
        prefs.write_text("carol\nalice\tstilra\ncarol\t!greeter-test\n")

        with greeter(state=state, users="alice bob erin frank gina hugo") as (
            s,
            keyboard,
            server,
            _,
            _,
        ):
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
    "greeter-account-animation": animated,
    "greeter-no-animation": no_animation,
    "greeter-restricted-users": restricted_users,
}
