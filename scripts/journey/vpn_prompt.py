"""Focus, drag and activation teardown with a real VPN dialog and terminal."""

from contextlib import ExitStack

from jeepney import HeaderFields, new_method_return
from jeepney.bus_messages import message_bus

from drag_cadence import held_drag
from keyring_mock import ITEM, search
from network_secrets import (
    AGENT,
    KEYRING,
    PROFILE_PATH,
    activations,
    expect_secret,
    get,
    prompt_frame,
    settings,
    username_update,
)
from polkit_cases import call_from, response
from pointer_feedback import assert_cursor, check_button_feedback
from screenshot import click
from shell_cases import CENTER, changed
from visuals import OUTLINE, config_edit, deadline, focus_outline, focused_bounds, outline
from window_tiling import FOOT, FOOT_MAP, client


RUNNING_TILE = (16, 149, 51, 49)
EXTRA_TILE = (16, 204, 51, 49)


def movable_vpn(desktop, connection, agent):
    desktop.step("focus, move and cancel a VPN prompt while Foot is open")

    with config_edit(desktop, focus_outline), ExitStack() as stack:
        empty_dock = desktop.until_frame(lambda _: True)
        client(stack, desktop, [*FOOT, "cat"], FOOT_MAP)
        foot = outline(desktop, "Foot did not take focus")

        with deadline("Foot must appear in the dock"):
            before_prompt = desktop.until_frame(
                lambda frame: (
                    frame.crop(*RUNNING_TILE).max_difference(empty_dock.crop(*RUNNING_TILE)) > 30
                )
            )

        serial = get(connection, agent, "missing", 1)

        with deadline("VPN prompt did not request stored secrets"):
            search(connection, "missing", [])

        prompt = outline(desktop, "VPN prompt did not take focus", lambda box: box != foot)
        left, top, right, bottom = prompt
        prompt_frame_before_drag = desktop.until_frame(lambda shot: focused_bounds(shot) == prompt)
        terminal = (foot[0] + 8, foot[1] + 4, 420, 42)
        click(desktop, foot[0] + 40, foot[1] + 40)
        outline(desktop, "click did not refocus Foot", lambda box: box == foot)

        for word in ("focus", "stays"):
            before = desktop.until_frame(lambda _: True).crop(*terminal)

            with deadline("Foot did not keep receiving keyboard input"):
                frame = desktop.until_frame(
                    lambda shot: shot.crop(*terminal).max_difference(before) > 20,
                    trigger=lambda: desktop.text(word),
                )

            assert focused_bounds(frame) == foot

        click(desktop, left + 110, top + 110)
        outline(desktop, "click did not refocus VPN prompt", lambda box: box == prompt)
        start = (left + 110, top + 42)
        desktop.pointer(f"move {start[0]} {start[1]}")

        with ExitStack() as drag:
            held = held_drag(desktop, "left", start, modifier=False)

            with deadline("heading press did not start a move"):
                desktop.until_frame(
                    lambda frame: focused_bounds(frame) == prompt,
                    trigger=lambda: drag.enter_context(held),
                )

            desktop.pointer(f"move {start[0] + 240} {start[1]}")
            moved = outline(
                desktop, "heading drag did not move VPN prompt", lambda box: box[0] > left + 60
            )

        frame = desktop.until_frame(lambda shot: focused_bounds(shot) == moved)
        assert frame.crop(*EXTRA_TILE).max_difference(before_prompt.crop(*EXTRA_TILE)) <= 2, (
            "The system dialog must stay out of the dock"
        )
        accent = tuple(OUTLINE)
        assert prompt_frame_before_drag.pixel((left + right) // 2, top) == accent
        assert prompt_frame_before_drag.pixel(left, (top + bottom) // 2) == accent

        for x in (left, right):
            for y in (top, bottom):
                assert prompt_frame_before_drag.pixel(x, y) == before_prompt.pixel(x, y), (x, y)

        # Cancel: 88 px, then 8 px and the 124 px primary inside the 24 px inset (logical).
        click(desktop, moved[2] - 230, bottom - 46)
        active_path = activations(connection)
        canceled = AGENT + ".UserCanceled"
        assert response(connection, serial).header.fields[HeaderFields.error_name] == canceled

        deactivate = connection.receive(timeout=10)
        assert deactivate.header.fields[HeaderFields.member] == "DeactivateConnection"
        assert deactivate.body == (active_path,)

        # Model NetworkManager asking again before deactivation completes.
        retry = get(connection, agent, "missing", 3)
        rejected = connection.receive(timeout=10)
        assert rejected.header.fields[HeaderFields.reply_serial] == retry
        assert rejected.header.fields[HeaderFields.error_name] == canceled
        connection.send(new_method_return(deactivate))
        outline(desktop, "cancel did not dismiss VPN prompt", lambda box: box == foot)


def vpn_form(desktop, connection, agent, before):
    desktop.step("submit username and password together for OpenVPN")
    serial = get(
        connection,
        agent,
        "missing",
        1,
        hints=("username", "password"),
        openvpn=True,
        username=None,
        save=False,
    )
    search(connection, "missing", [])

    if desktop.shot:
        frame = desktop.shot.changed(desktop, before, CENTER)
        desktop.shot.save(frame, (650, 310, 620, 460))
        return

    prompt_frame(desktop, before, 280)
    desktop.pointer("move 960 518")
    assert_cursor(desktop, 960, 518, "text")
    desktop.pointer("move 1105 651")
    assert_cursor(desktop, 1105, 651, "default")
    check_button_feedback(desktop, (1010, 651), (750, 540))
    connect_area = (1096, 645, 18, 12)
    disabled = desktop.until_frame(lambda _: True).crop(*connect_area)
    desktop.text("typed-user")
    desktop.key("Tab")

    with deadline("VPN Connect must enable after both fields are filled"):
        desktop.until_frame(
            lambda frame: frame.crop(*connect_area).max_difference(disabled) > 3,
            trigger=lambda: desktop.text("typed-secret"),
        )

    check_button_feedback(desktop, (1105, 651), (750, 540), area=connect_area)
    click(desktop, 1105, 651)
    profile = settings("missing", openvpn=True, username=None, save=False)
    active_path = username_update(connection, profile, persist=False)

    # Like libnm, only accept a secrets map. OpenVPN takes the username from
    # the applied profile. The replacement activation gets the updated data.
    expect_secret(connection, serial, "typed-secret")
    deactivate = call_from(connection, "DeactivateConnection")
    assert deactivate.body == (active_path,)
    connection.send(new_method_return(deactivate))
    activate = call_from(connection, "ActivateConnection")
    assert activate.body == (PROFILE_PATH, "/", "/")
    connection.send(new_method_return(activate, "o", (active_path + "2",)))
    username = profile["vpn"]["data"][1]["username"]
    assert username == "typed-user"
    serial = get(connection, agent, "missing", 1, openvpn=True, username=username, save=False)
    search(connection, "missing", [])
    expect_secret(connection, serial, "typed-secret")


def unavailable_keyring(desktop, connection, agent, baseline):
    desktop.step("decline a noninteractive lookup from a locked keyring")
    serial = get(connection, agent, "locked", 0)
    search(connection, "locked", [], serial, locked=[ITEM])
    assert response(connection, serial).header.fields[HeaderFields.error_name] == (
        AGENT + ".NoSecrets"
    )

    desktop.step("connect once when Secret Service is missing")
    assert connection.send_and_get_reply(message_bus.ReleaseName(KEYRING)).body == (1,)
    serial = get(connection, agent, "missing", 1)
    changed(desktop, CENTER, baseline)
    desktop.text("typed-secret")
    desktop.key("Return")
    expect_secret(connection, serial, "typed-secret")
    desktop.golden(CENTER, baseline, tolerance=2)
