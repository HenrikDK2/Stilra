"""Use private peers because real NetworkManager manages host links and needs privileges."""

import subprocess
from contextlib import closing

from jeepney import DBusAddress, HeaderFields, MessageType, new_method_call, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from polkit_cases import call_from, response
from shell_cases import CENTER, changed


NM = "org.freedesktop.NetworkManager"
KEYRING = "org.freedesktop.secrets"
AGENT = NM + ".SecretAgent"
PROFILE_PATH = "/org/freedesktop/NetworkManager/Settings/1"
SESSION = "/org/freedesktop/secrets/session/test"
ITEM = "/org/freedesktop/secrets/collection/default/item"


def settings(uuid, password=None):
    vpn = {"data": ("a{ss}", {"password-flags": "1"})}

    if password is not None:
        vpn["secrets"] = ("a{ss}", {"password": password})

    return {"connection": {"uuid": ("s", uuid), "id": ("s", "Journey VPN")}, "vpn": vpn}


def send(connection, agent, method, signature, body):
    serial = next(connection.outgoing_serial)
    connection.send(new_method_call(agent, method, signature, body), serial=serial)

    return serial


def get(connection, agent, uuid, flags):
    return send(
        connection,
        agent,
        "GetSecrets",
        "a{sa{sv}}osasu",
        (settings(uuid), PROFILE_PATH, "vpn", ["password"], flags),
    )


def expect_secret(connection, serial, secret):
    expected = {"vpn": {"secrets": ("a{ss}", {"password": secret})}}
    assert response(connection, serial).body == (expected,)


def open_session(connection):
    request = call_from(connection, "OpenSession")
    assert request.body == ("plain", ("s", ""))
    connection.send(new_method_return(request, "vo", (("s", ""), SESSION)))


def search(connection, uuid, items):
    open_session(connection)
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
    env = environment | {"DBUS_SESSION_BUS_ADDRESS": address}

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
    register = call_from(connection, "Register")
    assert register.body == ("org.stilra.NetworkAgent",)
    connection.send(new_method_return(register))
    owner = register.header.fields[HeaderFields.sender]
    agent = DBusAddress("/org/freedesktop/NetworkManager/SecretAgent", owner, AGENT)

    desktop.step("return stored VPN secret without user interaction")
    serial = get(connection, agent, "stored", 0)
    search(connection, "stored", [ITEM])
    attrs = call_from(connection, "Get")
    assert attrs.header.fields[HeaderFields.path] == ITEM
    connection.send(new_method_return(attrs, "v", (("a{ss}", {"setting-key": "password"}),)))
    secret = call_from(connection, "GetSecret")
    assert secret.body == (SESSION,)
    value = (SESSION, b"", b"stored-secret", "text/plain")
    connection.send(new_method_return(secret, "(oayays)", (value,)))
    expect_secret(connection, serial, "stored-secret")

    desktop.step("enter and store missing VPN secret in shell dialog")
    serial = get(connection, agent, "missing", 1)
    search(connection, "missing", [])
    changed(desktop, CENTER, baseline)
    desktop.text("typed-secret")
    desktop.key("Return")
    store(connection, "missing", "typed-secret")
    expect_secret(connection, serial, "typed-secret")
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
    register = call_from(connection, "Register")
    assert register.header.fields[HeaderFields.sender] == agent.bus_name
    connection.send(new_method_return(register))
