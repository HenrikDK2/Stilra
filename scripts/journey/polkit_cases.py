"""Drive the real auth dialog using an unprivileged authority and helper."""

import os
import subprocess
from contextlib import ExitStack, closing

from jeepney import DBusAddress, HeaderFields, MessageType, new_method_call, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from captures import capture
from pointer_feedback import allow_cursor_capture, assert_cursor, check_button_feedback
from shell_cases import CENTER, changed, wallpaper_pixel
from visuals import config_edit, deadline, field_caret


AUTHORITY = "org.freedesktop.PolicyKit1"
LOGIN = "org.freedesktop.login1"
AGENT = AUTHORITY + ".AuthenticationAgent"
PATH = "/org/stilra/PolicyKit1/AuthenticationAgent"
SELECTION = bytes((43, 82, 125))
# The whole 432 logical px card (Modal::WIDTH) at 1.15: the field starts left of CENTER.
CARD = (700, 340, 520, 360)


def selection_theme(config):
    setting = f"    accent-soft = #{SELECTION.hex()}\n"

    if "theme {" not in config:
        return config + "theme {\n" + setting + "}\n"

    return config.replace("theme {\n", "theme {\n" + setting, 1)


def call_from(connection, member):
    while True:
        message = connection.receive(timeout=10)

        if (
            message.header.message_type == MessageType.method_call
            and message.header.fields.get(HeaderFields.member) == member
        ):
            return message


def request_challenge(connection, agent, cookie):
    request = new_method_call(
        agent,
        "BeginAuthentication",
        "sssa{ss}sa(sa{sv})",
        (
            "org.stilra.journey.authorize",
            "Authorize the journey action",
            "",
            {"command_line": "/run/current-system/sw/bin/true"},
            cookie,
            [("unix-user", {"uid": ("u", os.getuid())})],
        ),
    )
    serial = next(connection.outgoing_serial)
    connection.send(request, serial=serial)

    return serial


def challenge(desktop, connection, agent, cookie, baseline):
    serial = request_challenge(connection, agent, cookie)
    changed(desktop, CENTER, baseline.crop(*CENTER))
    prompt = desktop.until_frame(lambda _: True)
    capture(prompt, f"dialog-polkit-{cookie}", crop=(600, 240, 720, 560))

    for outside in ((760, 336, 400, 12), (760, 736, 400, 12)):
        assert prompt.crop(*outside).max_difference(baseline.crop(*outside)) <= 2, outside

    return serial


def assert_rounded_card(frame, baseline):
    def changes(x, y):
        return any(
            abs(a - b) > 2 for a, b in zip(frame.pixel(x, y), baseline.pixel(x, y), strict=True)
        )

    x, y, width, height = 680, 300, 560, 480
    horizontal = [col for col in range(x, x + width) if changes(col, y + height // 2)]
    vertical = [row for row in range(y, y + height) if changes(x + width // 2, row)]
    assert horizontal and vertical, "Polkit card has no visible edges"

    for col in (horizontal[0], horizontal[-1]):
        for row in (vertical[0], vertical[-1]):
            assert not changes(col, row), (col, row)

    dock = (16, 149, 51, 104)
    assert frame.crop(*dock).max_difference(baseline.crop(*dock)) <= 2


def response(connection, serial):
    while True:
        message = connection.receive(timeout=10)

        if message.header.fields.get(HeaderFields.reply_serial) == serial:
            return message


def complete_footer(frame, resting, baseline):
    # Sample inside the rounded buttons near both ends of their 32 logical px (Modal::ACTIONS).
    # The outer samples must still show card, with wallpaper below the card.
    top = 641 if resting else 664

    def contrast(first, second):
        return max(abs(a - b) for a, b in zip(first, second, strict=True))

    if contrast(frame.pixel(777, top + 4), frame.pixel(777, top - 4)) > 2:
        return False

    for x in (960, 1105):
        above = frame.pixel(x, top - 4)
        below = frame.pixel(x, top + 44)

        if contrast(above, below) > 2:
            return False

        if any(contrast(frame.pixel(x, y), above) < 6 for y in (top + 4, top + 32)):
            return False

    bottom = top + 66
    margin = (768, bottom, 384, 4)

    return frame.crop(*margin).max_difference(baseline.crop(*margin)) <= 2


def ssh_askpass(desktop, baseline):
    desktop.step("answer detached SSH credential and confirmation requests")

    for prompt, hint, keys, answer in (
        ("Enter passphrase for key 'fixture':", "", ["Return"], b"fixture\n"),
        ("fixture@host's password:", "", ["Return"], b"fixture\n"),
        ("Are you sure you want to continue connecting (yes/no)?", "", ["Tab", "Return"], b"yes\n"),
        ("Allow key use?", "confirm", ["Return"], b""),
        ("Password:", "", ["Escape"], b""),
    ):
        with subprocess.Popen(
            ["stilra-ssh-askpass", prompt],
            env=desktop.env | {"SSH_ASKPASS_PROMPT": hint},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            start_new_session=True,
        ) as process:
            try:
                changed(desktop, CENTER, baseline)
                capture(desktop, f"dialog-askpass-{len(prompt)}", crop=(600, 240, 720, 560))

                if answer.startswith(b"fixture") or keys == ["Escape"]:
                    desktop.text("fixture")

                for key in keys:
                    desktop.key(key)

                assert process.communicate(timeout=10)[0] == answer
                assert (process.returncode == 0) == bool(answer)
            finally:
                if process.poll() is None:
                    process.kill()

            desktop.golden(CENTER, baseline, tolerance=2)


def polkit(desktop):
    address = f"unix:path={desktop.home}/polkit-system-bus"
    helper = desktop.home / "polkit-helper"
    helper.write_text(
        "#!/bin/sh\n"
        "read -r cookie\n"
        "printf 'PAM_PROMPT_ECHO_OFF Password:\\n'\n"
        "read -r password\n"
        'if [ "$cookie" = authorize ] && [ "$password" = secret ]; then\n'
        "  printf 'SUCCESS\\n'\n"
        "else\n  printf 'FAILURE\\n'\nfi\n"
    )
    helper.chmod(0o700)
    env = desktop.env | {"DBUS_SYSTEM_BUS_ADDRESS": address, "STILRA_POLKIT_HELPER": str(helper)}
    desktop.step("register agent with the private polkit authority")
    from host import child

    with ExitStack() as stack:
        if not desktop.shot:
            stack.enter_context(
                config_edit(desktop, lambda config: allow_cursor_capture(selection_theme(config)))
            )

        bus = child(
            stack,
            [
                "dbus-daemon",
                f"--config-file={desktop.home}/bus.conf",
                "--nofork",
                "--print-address=1",
                "--address=" + address,
            ],
            env,
        )
        assert bus.stdout.readline().decode().startswith(address + ",")
        connection = stack.enter_context(closing(open_dbus_connection(address)))

        for name in (LOGIN, AUTHORITY):
            assert connection.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

        from network_secrets import run as network_secrets

        if not desktop.shot:
            wallpaper_pixel(desktop)

        idle_frame = desktop.until_frame(lambda _: True)
        baseline = idle_frame.crop(*CENTER)

        if not desktop.shot:
            ssh_askpass(desktop, baseline)

        if desktop.shot and desktop.shot.surface == "nm-secret":
            network_secrets(desktop, address, env, baseline)
            return

        with subprocess.Popen(
            ["stilra-polkit", "--watch-parent"], env=env, stdin=subprocess.PIPE
        ) as agent:
            try:
                session = call_from(connection, "GetSessionByPID")
                connection.send(new_method_return(session, "o", ("/session",)))
                identity = call_from(connection, "Get")
                assert identity.body == (LOGIN + ".Session", "Id")
                connection.send(new_method_return(identity, "v", (("s", "journey"),)))
                register = call_from(connection, "RegisterAuthenticationAgent")
                assert register.body[0] == ("unix-session", {"session-id": ("s", "journey")})
                assert register.body[-1] == PATH
                connection.send(new_method_return(register))
                destination = DBusAddress(PATH, register.header.fields[HeaderFields.sender], AGENT)

                desktop.step("cancel the polkit action")

                if desktop.shot:
                    frame = desktop.shot.changed(
                        desktop,
                        idle_frame,
                        CENTER,
                        lambda: request_challenge(connection, destination, "cancel"),
                    )
                    desktop.shot.save(frame, (650, 310, 620, 460))
                    return

                serial = challenge(desktop, connection, destination, "cancel", idle_frame)

                with deadline("Both polkit buttons must fit"):
                    frame = desktop.until_frame(
                        lambda frame: complete_footer(frame, True, idle_frame)
                    )

                assert_rounded_card(frame, idle_frame)

                check_button_feedback(desktop, (960, 657), (760, 550))
                desktop.pointer("move 1105 657")
                assert_cursor(desktop, 1105, 657, "default")
                desktop.pointer("move 960 657", "button left down", "button left up")
                cancelled = response(connection, serial)
                assert (
                    cancelled.header.fields[HeaderFields.error_name]
                    == AUTHORITY + ".Error.Cancelled"
                )
                desktop.golden(CENTER, baseline, tolerance=2)

                desktop.step("authenticate the polkit action")
                serial = challenge(desktop, connection, destination, "authorize", idle_frame)
                desktop.step("show both full polkit buttons at 1.15 scale")

                with deadline("Both polkit buttons must fit at 1.15 scale"):
                    desktop.until_frame(lambda frame: complete_footer(frame, True, idle_frame))

                detail_edge = (780, 710, 360, 12)
                idle = idle_frame.crop(*detail_edge)
                desktop.golden(detail_edge, idle, tolerance=2)
                check_button_feedback(desktop, (845, 607), (760, 550))
                desktop.pointer("move 845 607", "button left down", "button left up")
                changed(desktop, detail_edge, idle)

                with deadline("Both polkit buttons must fit when details expand"):
                    desktop.until_frame(lambda frame: complete_footer(frame, False, idle_frame))

                desktop.pointer("move 960 545")
                assert_cursor(desktop, 960, 545, "text")
                desktop.key("Tab")

                with deadline("The polkit password caret must move after typing"):
                    empty = field_caret(
                        desktop.region(CARD, lambda frame: field_caret(frame) is not None)
                    )
                    desktop.until_frame(
                        lambda frame: (
                            (caret := field_caret(frame.crop(*CARD))) is not None and caret > empty
                        ),
                        trigger=lambda: desktop.key("s"),
                    )

                desktop.text("wrong reply")

                with deadline("the polkit selection did not appear"):
                    desktop.until_frame(
                        lambda frame: SELECTION * 24 in frame.crop(*CARD).data,
                        trigger=lambda: desktop.key("Shift+Home"),
                    )

                desktop.text("secret")
                check_button_feedback(desktop, (1105, 689), (760, 550))
                desktop.pointer("move 1105 689", "button left down", "button left up")
                assert response(connection, serial).header.message_type == MessageType.method_return
                desktop.golden(CENTER, baseline, tolerance=2)
            finally:
                agent.stdin.close()

                if agent.poll() is None:
                    unregister = call_from(connection, "UnregisterAuthenticationAgent")
                    connection.send(new_method_return(unregister))

                assert agent.wait(timeout=10) == 0

        network_secrets(desktop, address, env, baseline)

        if not desktop.shot:
            from keyring_prompt import run as keyring_prompt

            keyring_prompt(desktop, address, env, baseline)
