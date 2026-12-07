"""Focus, drag and activation teardown with a real VPN dialog and terminal."""

from contextlib import ExitStack

from jeepney import HeaderFields, new_method_return

from drag_cadence import held_drag
from network_secrets import AGENT, activations, get, search
from polkit_cases import response
from screenshot import click
from visuals import config_edit, deadline, focus_outline, focused_bounds, outline
from window_tiling import FOOT, FOOT_MAP, client


def movable_vpn(desktop, connection, agent):
    desktop.step("focus, move and cancel a VPN prompt while Foot is open")

    with config_edit(desktop, focus_outline), ExitStack() as stack:
        client(stack, desktop, [*FOOT, "cat"], FOOT_MAP)
        foot = outline(desktop, "Foot did not take focus")
        serial = get(connection, agent, "missing", 1)

        with deadline("VPN prompt did not request stored secrets"):
            search(connection, "missing", [])

        prompt = outline(desktop, "VPN prompt did not take focus", lambda box: box != foot)
        left, top, right, bottom = prompt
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

        click(desktop, moved[2] - 160, bottom - 46)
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
