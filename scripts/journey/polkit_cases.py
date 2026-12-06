"""Drive the real auth dialog using an unprivileged authority and helper."""

import os
import subprocess
from contextlib import ExitStack, closing

from jeepney import DBusAddress, HeaderFields, MessageType, new_method_call, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from shell_cases import CENTER, changed, wallpaper_pixel
from visuals import field_caret


AUTHORITY = "org.freedesktop.PolicyKit1"
LOGIN = "org.freedesktop.login1"
AGENT = AUTHORITY + ".AuthenticationAgent"
PATH = "/org/stilra/PolicyKit1/AuthenticationAgent"


def call_from(connection, member):
    while True:
        message = connection.receive(timeout=10)

        if (
            message.header.message_type == MessageType.method_call
            and message.header.fields.get(HeaderFields.member) == member
        ):
            return message


def challenge(desktop, connection, agent, cookie, baseline):
    request = new_method_call(
        agent,
        "BeginAuthentication",
        "sssa{ss}sa(sa{sv})",
        (
            "org.stilra.journey.authorize",
            "Authorize the journey action",
            "",
            {},
            cookie,
            [("unix-user", {"uid": ("u", os.getuid())})],
        ),
    )
    serial = next(connection.outgoing_serial)
    connection.send(request, serial=serial)
    prompt = changed(desktop, CENTER, baseline)

    for outside in ((0, 0, 400, 50), (0, 330, 400, 30)):
        assert prompt.crop(*outside).max_difference(baseline.crop(*outside)) <= 2, outside

    return serial


def response(connection, serial):
    while True:
        message = connection.receive(timeout=10)

        if message.header.fields.get(HeaderFields.reply_serial) == serial:
            return message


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
                wallpaper_pixel(desktop)
                baseline = desktop.until_frame(lambda _: True).crop(*CENTER)
                serial = challenge(desktop, connection, destination, "cancel", baseline)
                desktop.key("Escape")
                cancelled = response(connection, serial)
                assert (
                    cancelled.header.fields[HeaderFields.error_name]
                    == AUTHORITY + ".Error.Cancelled"
                )
                desktop.golden(CENTER, baseline, tolerance=2)

                desktop.step("authenticate the polkit action")
                serial = challenge(desktop, connection, destination, "authorize", baseline)
                empty = field_caret(
                    desktop.region(CENTER, lambda frame: field_caret(frame) is not None)
                )
                desktop.until_frame(
                    lambda frame: (
                        (caret := field_caret(frame.crop(*CENTER))) is not None and caret > empty
                    ),
                    trigger=lambda: desktop.key("s"),
                )
                desktop.text("ecret")
                desktop.key("Return")
                assert response(connection, serial).header.message_type == MessageType.method_return
                desktop.golden(CENTER, baseline, tolerance=2)
            finally:
                agent.stdin.close()

                if agent.poll() is None:
                    unregister = call_from(connection, "UnregisterAuthenticationAgent")
                    connection.send(new_method_return(unregister))

                assert agent.wait(timeout=10) == 0

        from network_secrets import run as network_secrets

        network_secrets(desktop, address, env, baseline)
