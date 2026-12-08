"""Use private peers because real NetworkManager manages host links and needs privileges."""

import os
import subprocess
from contextlib import closing

from jeepney import (
    DBusAddress,
    HeaderFields,
    MessageType,
    new_error,
    new_method_call,
    new_method_return,
)
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from polkit_cases import call_from, response
from pointer_feedback import assert_cursor, check_button_feedback
from shell_cases import CENTER, changed
from visuals import assert_frost, deadline, frost_backdrop


NM = "org.freedesktop.NetworkManager"
KEYRING = "org.freedesktop.secrets"
AGENT = NM + ".SecretAgent"
PROFILE_PATH = "/org/freedesktop/NetworkManager/Settings/1"
SESSION = "/org/freedesktop/secrets/session/test"
ITEM = "/org/freedesktop/secrets/collection/default/item"


def prompt_frame(desktop, before, height, *, frost=False):
    # Allow for the compositor border and rounding at 1.15 scale.
    top = 540 - round(height * 1.15 / 2) - 5
    bottom = 1080 - top
    footer = (760, bottom - 45, 400, 18)
    idle = before.crop(*CENTER)
    frame = desktop.until_frame(lambda shot: shot.crop(*CENTER).max_difference(idle) > 20)
    assert frame.crop(*footer).max_difference(before.crop(*footer)) > 20, "Expected the full form"

    for outside in (
        (736, 0, 448, top),
        (736, bottom, 448, 1080 - bottom),
        (700, top, 33, bottom - top),
        (1187, top, 33, bottom - top),
    ):
        assert frame.crop(*outside).max_difference(before.crop(*outside)) <= 2, outside

    if frost:
        assert_frost(frame, before, (1090, top + 56, 64, 8))


def settings(uuid, password=None, openvpn=False, username="stored-account", save=True):
    vpn = {"data": ("a{ss}", {"password-flags": "1" if save else "2"})}

    if openvpn:
        vpn["service-type"] = ("s", NM + ".openvpn")
        vpn["data"][1]["connection-type"] = "password"
        vpn["data"][1]["challenge-response-flags"] = "2"

        if username is not None:
            vpn["data"][1]["username"] = username

    if password is not None:
        vpn["secrets"] = ("a{ss}", {"password": password})

    return {"connection": {"uuid": ("s", uuid), "id": ("s", "Journey VPN")}, "vpn": vpn}


def send(connection, agent, method, signature, body):
    serial = next(connection.outgoing_serial)
    connection.send(new_method_call(agent, method, signature, body), serial=serial)

    return serial


def get(
    connection,
    agent,
    uuid,
    flags,
    hints=("password",),
    *,
    openvpn=False,
    username="stored-account",
    save=True,
):
    profile = settings(uuid, openvpn=openvpn, username=username, save=save)
    return send(
        connection,
        agent,
        "GetSecrets",
        "a{sa{sv}}osasu",
        (profile, PROFILE_PATH, "vpn", list(hints), flags),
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


def search(connection, uuid, items, serial=None, *, locked=()):
    open_session(connection, serial)
    request = call_from(connection, "SearchItems")
    assert request.body == ({"connection-uuid": uuid, "setting-name": "vpn"},)
    connection.send(new_method_return(request, "aoao", (items, list(locked))))


def store(connection, uuid, secret, identity=None):
    """Expect the remembered password, then the profile identity kept beside it."""
    open_session(connection)
    unlock = call_from(connection, "Unlock")
    assert unlock.body == (["/org/freedesktop/secrets/aliases/default"],)
    connection.send(new_method_return(unlock, "aoo", (unlock.body[0], "/")))
    entries = [("password", secret)]

    if identity is not None:
        entries.append(("username", identity))

    for key, text in entries:
        request = call_from(connection, "CreateItem")
        attrs, value, replace = request.body
        _, attrs = attrs["org.freedesktop.Secret.Item.Attributes"]
        assert {
            name: attrs[name] for name in ("connection-uuid", "setting-name", "setting-key")
        } == {"connection-uuid": uuid, "setting-name": "vpn", "setting-key": key}
        assert value == (SESSION, b"", text.encode(), "text/plain")
        assert replace
        connection.send(new_method_return(request, "oo", (ITEM, "/")))


def stored_identity(connection, serial, identity):
    """Serve a keyring holding the remembered password and username."""
    search(connection, "stored", [ITEM, ITEM + "2"], serial)

    for path, key, text in ((ITEM, "password", "stored-secret"), (ITEM + "2", "username", identity)):
        attrs = call_from(connection, "Get")
        assert attrs.header.fields[HeaderFields.path] == path
        connection.send(new_method_return(attrs, "v", (("a{ss}", {"setting-key": key}),)))
        secret = call_from(connection, "GetSecret")
        assert secret.header.fields[HeaderFields.path] == path
        value = (SESSION, b"", text.encode(), "text/plain")
        connection.send(new_method_return(secret, "(oayays)", (value,)))


def activations(connection, *, active=True):
    request = call_from(connection, "GetManagedObjects")
    active_path = "/" + NM.replace(".", "/") + "/ActiveConnection/1"
    props = {
        "Connection": ("o", PROFILE_PATH),
        "SpecificObject": ("o", "/"),
        "State": ("u", 1),
    }
    objects = {active_path: {NM + ".Connection.Active": props}} if active else {}
    connection.send(new_method_return(request, "a{oa{sa{sv}}}", (objects,)))

    return active_path


def username_update(
    connection,
    profile,
    *,
    denied=False,
    persist=True,
    active=True,
    username="typed-user",
    uuid="missing",
):
    properties = call_from(connection, "GetAll")
    assert properties.body == (NM + ".Settings.Connection",)
    flags = 0x41 if persist else 0x42
    props = {"Unsaved": ("b", False), "VersionId": ("t", 7)}
    connection.send(new_method_return(properties, "a{sv}", (props,)))
    get_settings = call_from(connection, "GetSettings")
    connection.send(new_method_return(get_settings, "a{sa{sv}}", (profile,)))
    update = call_from(connection, "Update2")
    save = profile["vpn"]["data"][1]["password-flags"] == "1"
    expected = settings(uuid, openvpn=True, username=username, save=save)
    assert update.body == (expected, flags, {"version-id": ("t", 7)})

    if denied:
        connection.send(new_error(update, NM + ".Settings.PermissionDenied", "s", ("Denied",)))
        return None

    profile["vpn"] = expected["vpn"]
    connection.send(new_method_return(update, "a{sv}", ({},)))

    return activations(connection, active=active)


def denied_identity(desktop, connection, agent, before):
    desktop.step("keep the VPN form open when profile authorization is denied")
    serial = get(connection, agent, "missing", 1, openvpn=True)
    search(connection, "missing", [])
    prompt_frame(desktop, before, 308)
    desktop.key("Ctrl+a")
    desktop.text("typed-user")
    desktop.key("Tab")
    desktop.text("typed-secret")
    desktop.key("Return")
    username_update(connection, settings("missing", openvpn=True), denied=True)

    def red_hint(region):
        return any(
            red > 170 and red - green > 50 and red - blue > 50
            for y in range(region.height)
            for red, green, blue in (region.pixel(x, y) for x in range(region.width))
        )

    desktop.region((780, 626, 350, 28), red_hint)
    desktop.step("remember the edited VPN username and password after approval")
    desktop.key("Return")
    username_update(connection, settings("missing", openvpn=True), active=False)
    store(connection, "missing", "typed-secret", "typed-user")
    expect_secret(connection, serial, "typed-secret")


def run(desktop, address, environment, baseline):
    env = environment | {
        "DBUS_SESSION_BUS_ADDRESS": address,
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
    from vpn_prompt import movable_vpn, unavailable_keyring, vpn_form

    desktop.step("register NetworkManager secret agent")
    register = call_from(connection, "RegisterWithCapabilities")
    assert register.body == ("org.stilra.NetworkAgent", 1)
    connection.send(new_method_return(register))
    owner = register.header.fields[HeaderFields.sender]
    agent = DBusAddress("/org/freedesktop/NetworkManager/SecretAgent", owner, AGENT)

    if not desktop.shot:
        movable_vpn(desktop, connection, agent)
        desktop.golden(CENTER, baseline, tolerance=2)

    before = desktop.until_frame(lambda _: True)
    vpn_form(desktop, connection, agent, before)

    if desktop.shot:
        return

    desktop.golden(CENTER, baseline, tolerance=2)
    denied_identity(desktop, connection, agent, before)
    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("return stored VPN secret without user interaction")
    serial = get(connection, agent, "stored", 0)
    stored_password(connection, serial)
    expect_secret(connection, serial, "stored-secret")

    desktop.step("reuse OpenVPN password on the interactive secrets pass")
    serial = get(connection, agent, "stored", 1, hints=(), openvpn=True)
    stored_password(connection, serial)
    expect_secret(connection, serial, "stored-secret")
    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("restore the remembered VPN username when the profile lost it after reboot")
    profile = settings("stored", openvpn=True, username=None)
    serial = send(
        connection, agent, "GetSecrets", "a{sa{sv}}osasu", (profile, PROFILE_PATH, "vpn", [], 1)
    )
    stored_identity(connection, serial, "stored-account")
    username_update(
        connection, profile, persist=False, active=False, username="stored-account", uuid="stored"
    )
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
    activations(connection, active=False)

    for serial in (first, duplicate):
        assert response(connection, serial).header.fields[HeaderFields.error_name] == (
            AGENT + ".UserCanceled"
        )

    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("send a fresh challenge response alongside the stored password")

    with frost_backdrop(desktop) as striped:
        serial = get(connection, agent, "stored", 5, hints=hints, openvpn=True)
        stored_password(connection, serial)
        prompt_frame(desktop, striped, 262, frost=True)
        desktop.text("123456")
        desktop.key("Return")
        expected = {"password": "stored-secret", "challenge-response": "123456"}
        assert response(connection, serial).body == ({"vpn": {"secrets": ("a{ss}", expected)}},)

    desktop.golden(CENTER, baseline, tolerance=2)
    before = desktop.until_frame(lambda _: True)

    desktop.step("submit the VPN password and challenge response together")
    serial = get(connection, agent, "missing", 1, hints=("password", *hints), openvpn=True)
    search(connection, "missing", [])
    prompt_frame(desktop, before, 356)
    desktop.pointer("move 960 526")
    assert_cursor(desktop, 960, 526, "text")
    desktop.pointer("move 960 597")
    assert_cursor(desktop, 960, 597, "text")
    check_button_feedback(desktop, (960, 629), (750, 540))
    remember = (768, 625, 9, 9)
    checked = desktop.until_frame(lambda _: True).crop(*remember)

    with deadline("Remember password did not toggle"):
        desktop.until_frame(
            lambda frame: frame.crop(*remember).max_difference(checked) > 20,
            trigger=lambda: desktop.pointer(
                "move 960 629", "button left down", "button left up", "move 750 540"
            ),
        )

    desktop.pointer("move 960 629", "button left down", "button left up", "move 750 540")
    desktop.golden(remember, checked, tolerance=2)
    desktop.pointer("move 960 526", "button left down", "button left up")
    desktop.text("mistyped")
    desktop.key("Shift+Home")
    desktop.text("typed-secret")
    desktop.key("Tab")
    desktop.text("123456")
    desktop.key("Return")
    store(connection, "missing", "typed-secret", "stored-account")
    expected = {"password": "typed-secret", "challenge-response": "123456"}
    assert response(connection, serial).body == ({"vpn": {"secrets": ("a{ss}", expected)}},)
    desktop.golden(CENTER, baseline, tolerance=2)

    desktop.step("save VPN secret requested by NetworkManager")
    profile = settings("missing", "edited-secret")
    serial = send(connection, agent, "SaveSecrets", "a{sa{sv}}o", (profile, PROFILE_PATH))
    store(connection, "missing", "edited-secret")
    assert response(connection, serial).header.message_type == MessageType.method_return

    desktop.step("prompt for mandatory reauthentication despite supplied credentials")
    profile = settings("missing", "edited-secret", openvpn=True)
    serial = send(
        connection,
        agent,
        "GetSecrets",
        "a{sa{sv}}osasu",
        (profile, PROFILE_PATH, "vpn", ["password"], 3),
    )
    changed(desktop, CENTER, baseline)
    desktop.step("close VPN prompt on NetworkManager cancellation")
    cancel = send(connection, agent, "CancelGetSecrets", "os", (PROFILE_PATH, "vpn"))
    canceled = response(connection, serial)
    assert canceled.header.fields[HeaderFields.error_name] == AGENT + ".AgentCanceled"
    assert response(connection, cancel).header.message_type == MessageType.method_return
    desktop.golden(CENTER, baseline, tolerance=2)

    unavailable_keyring(desktop, connection, agent, baseline)

    desktop.step("register again when NetworkManager restarts")
    assert connection.send_and_get_reply(message_bus.ReleaseName(NM)).body == (1,)
    assert connection.send_and_get_reply(message_bus.RequestName(NM, 4)).body == (1,)
    register = call_from(connection, "RegisterWithCapabilities")
    assert register.header.fields[HeaderFields.sender] == agent.bus_name
    connection.send(new_method_return(register))
