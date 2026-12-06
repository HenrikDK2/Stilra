"""Use private peers because real NetworkManager manages host links and needs privileges."""

import os
import subprocess
from contextlib import closing

from jeepney import DBusAddress, HeaderFields, MessageType, new_method_call, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from polkit_cases import call_from, response
from shell_cases import CENTER, changed
from visuals import assert_frost, frost_backdrop


NM = "org.freedesktop.NetworkManager"
KEYRING = "org.freedesktop.secrets"
AGENT = NM + ".SecretAgent"
PROFILE_PATH = "/org/freedesktop/NetworkManager/Settings/1"
SESSION = "/org/freedesktop/secrets/session/test"
ITEM = "/org/freedesktop/secrets/collection/default/item"


def prompt_frame(desktop, before, previous_label=None, *, frost=False):
    # 384x160 logical at 1.15 scale, centered on the 1920x1080 output.
    label = (760, 500, 300, 22)
    idle_label = before.crop(*label)
    frame = desktop.until_frame(
        lambda shot: (
            shot.crop(*label).max_difference(idle_label) > 20
            and (previous_label is None or shot.crop(*label).max_difference(previous_label) > 20)
        )
    )

    for outside in (
        (736, 340, 448, 106),
        (736, 635, 448, 405),
        (700, 446, 36, 189),
        (1184, 446, 36, 189),
    ):
        assert frame.crop(*outside).max_difference(before.crop(*outside)) <= 2, outside

    if frost:
        assert_frost(frame, before, (1100, 568, 64, 8))

    return frame.crop(*label)


def settings(uuid, password=None, openvpn=False):
    vpn = {"data": ("a{ss}", {"password-flags": "1"})}

    if openvpn:
        vpn["service-type"] = ("s", NM + ".openvpn")
        vpn["data"][1]["connection-type"] = "password"
        vpn["data"][1]["challenge-response-flags"] = "2"

    if password is not None:
        vpn["secrets"] = ("a{ss}", {"password": password})

    return {"connection": {"uuid": ("s", uuid), "id": ("s", "Journey VPN")}, "vpn": vpn}


def send(connection, agent, method, signature, body):
    serial = next(connection.outgoing_serial)
    connection.send(new_method_call(agent, method, signature, body), serial=serial)

    return serial


def get(connection, agent, uuid, flags, hints=("password",), openvpn=False):
    return send(
        connection,
        agent,
        "GetSecrets",
        "a{sa{sv}}osasu",
        (settings(uuid, openvpn=openvpn), PROFILE_PATH, "vpn", list(hints), flags),
    )


def expect_secret(connection, serial, secret):
    expected = {"vpn": {"secrets": ("a{ss}", {"password": secret})}}
    assert response(connection, serial).body == (expected,)


def stored_password(connection, serial):
    search(connection, "stored", [ITEM], serial)
    attrs = call_from(connection, "Get")
    assert attrs.header.fields[HeaderFields.path] == ITEM
    connection.send(new_method_return(attrs, "v", (("a{ss}", {"setting-key": "password"}),)))
    secret = call_from(connection, "GetSecret")
    assert secret.body == (SESSION,)
    value = (SESSION, b"", b"stored-secret", "text/plain")
    connection.send(new_method_return(secret, "(oayays)", (value,)))


def open_session(connection, serial=None):
    while True:
        request = connection.receive(timeout=10)
        fields = request.header.fields
        assert serial is None or fields.get(HeaderFields.reply_serial) != serial, request.body

        if fields.get(HeaderFields.member) == "OpenSession":
            break

    assert request.body == ("plain", ("s", ""))
    connection.send(new_method_return(request, "vo", (("s", ""), SESSION)))


def search(connection, uuid, items, serial=None):
    open_session(connection, serial)
    request = call_from(connection, "SearchItems")
    assert request.body == ({"connection-uuid": uuid, "setting-name": "vpn"},)
    connection.send(new_method_return(request, "aoao", (items, [])))


def store(connection, uuid, secret):
    open_session(connection)
    unlock = call_from(connection, "Unlock")
    assert unlock.body == (["/org/freedesktop/secrets/aliases/default"],)
    connection.send(new_method_return(unlock, "aoo", (unlock.body[0], "/")))
    request = call_from(connection, "CreateItem")
    attrs, value, replace = request.body
    _, attrs = attrs["org.freedesktop.Secret.Item.Attributes"]
    assert {name: attrs[name] for name in ("connection-uuid", "setting-name", "setting-key")} == {
        "connection-uuid": uuid,
        "setting-name": "vpn",
        "setting-key": "password",
    }
    assert value == (SESSION, b"", secret.encode(), "text/plain")
    assert replace
    connection.send(new_method_return(request, "oo", (ITEM, "/")))


def run(desktop, address, environment, baseline):
    env = environment | {
        "DBUS_SESSION_BUS_ADDRESS": address,
        "STILRA_OPENVPN_AUTH_DIALOG": os.environ["STILRA_OPENVPN_AUTH_DIALOG"],
    }

    with closing(open_dbus_connection(address)) as connection:
        for name in (NM, KEYRING):
            assert connection.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

        with subprocess.Popen(
            ["stilra-polkit", "--watch-parent", "--network"], env=env, stdin=subprocess.PIPE
        ) as process:
            try:
                exercise(desktop, connection, baseline)
            finally:
                process.stdin.close()
                assert process.wait(timeout=10) == 0


def exercise(desktop, connection, baseline):
    desktop.step("register NetworkManager secret agent")
    register = call_from(connection, "RegisterWithCapabilities")
    assert register.body == ("org.stilra.NetworkAgent", 1)
    connection.send(new_method_return(register))
    owner = register.header.fields[HeaderFields.sender]
    agent = DBusAddress("/org/freedesktop/NetworkManager/SecretAgent", owner, AGENT)

    desktop.step("return stored VPN secret without user interaction")
    serial = get(connection, agent, "stored", 0)
    stored_password(connection, serial)
    expect_secret(connection, serial, "stored-secret")

    desktop.step("reuse OpenVPN password on the interactive secrets pass")
    serial = get(connection, agent, "stored", 1, hints=(), openvpn=True)
    stored_password(connection, serial)
    expect_secret(connection, serial, "stored-secret")
    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("cancel duplicate OpenVPN challenge requests with one Escape")
    hints = ("x-vpn-message:Enter your one-time code", "x-dynamic-challenge:challenge-response")
    first = get(connection, agent, "stored", 1, hints=hints, openvpn=True)
    stored_password(connection, first)
    changed(desktop, CENTER, baseline)
    duplicate = get(connection, agent, "stored", 1, hints=hints, openvpn=True)
    system_only = get(connection, agent, "stored", 0x80000000, hints=hints, openvpn=True)
    assert response(connection, system_only).header.fields[HeaderFields.error_name] == (
        AGENT + ".NoSecrets"
    )
    desktop.key("Escape")

    for serial in (first, duplicate):
        assert response(connection, serial).header.fields[HeaderFields.error_name] == (
            AGENT + ".UserCanceled"
        )

    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("send a fresh challenge response alongside the stored password")

    with frost_backdrop(desktop) as striped:
        serial = get(connection, agent, "stored", 5, hints=hints, openvpn=True)
        stored_password(connection, serial)
        prompt_frame(desktop, striped, frost=True)
        desktop.text("123456")
        desktop.key("Return")
        expected = {"password": "stored-secret", "challenge-response": "123456"}
        assert response(connection, serial).body == ({"vpn": {"secrets": ("a{ss}", expected)}},)

    desktop.golden(CENTER, baseline, tolerance=2)
    before = desktop.until_frame(lambda _: True)

    desktop.step("enter missing VPN fields in card-sized prompts")
    serial = get(connection, agent, "missing", 1, hints=("password", "private-key-password"))
    search(connection, "missing", [])
    label = prompt_frame(desktop, before)
    desktop.text("typed-secret")
    desktop.key("Return")
    prompt_frame(desktop, before, label)
    desktop.text("typed-key")
    desktop.key("Return")
    store(connection, "missing", "typed-secret")
    expected = {"password": "typed-secret", "private-key-password": "typed-key"}
    assert response(connection, serial).body == ({"vpn": {"secrets": ("a{ss}", expected)}},)
    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("save VPN secret requested by NetworkManager")
    profile = settings("missing", "edited-secret")
    serial = send(connection, agent, "SaveSecrets", "a{sa{sv}}o", (profile, PROFILE_PATH))
    store(connection, "missing", "edited-secret")
    assert response(connection, serial).header.message_type == MessageType.method_return

    desktop.step("close VPN prompt on NetworkManager cancellation")
    serial = get(connection, agent, "missing", 3)
    changed(desktop, CENTER, baseline)
    cancel = send(connection, agent, "CancelGetSecrets", "os", (PROFILE_PATH, "vpn"))
    canceled = response(connection, serial)
    assert canceled.header.fields[HeaderFields.error_name] == AGENT + ".AgentCanceled"
    assert response(connection, cancel).header.message_type == MessageType.method_return
    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("register again when NetworkManager restarts")
    assert connection.send_and_get_reply(message_bus.ReleaseName(NM)).body == (1,)
    assert connection.send_and_get_reply(message_bus.RequestName(NM, 4)).body == (1,)
    register = call_from(connection, "RegisterWithCapabilities")
    assert register.header.fields[HeaderFields.sender] == agent.bus_name
    connection.send(new_method_return(register))
