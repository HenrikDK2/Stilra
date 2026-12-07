"""ScreenCast portal client for `scripts/bench/share-real`, like an app calling getDisplayMedia.

Talks to the real xdg-desktop-portal frontend over an explicit bus address
(never the environment's), so it can only reach the sandbox bus.
"""

import os

from jeepney import DBusAddress, MatchRule, message_bus, new_method_call
from jeepney.io.blocking import Proxy, open_dbus_connection

DESKTOP = "org.freedesktop.portal.Desktop"
DESKTOP_PATH = "/org/freedesktop/portal/desktop"
SCREENCAST = "org.freedesktop.portal.ScreenCast"
REQUEST = "org.freedesktop.portal.Request"
DBUS = "org.freedesktop.DBus"

MONITOR = 1
CURSOR_HIDDEN = 1
TIMEOUT = 10 * int(os.environ.get("JOURNEY_TIMEOUT_SCALE", "1"))


class PortalError(RuntimeError):
    pass


class Bus:
    """One connection to the sandbox bus; fds enabled for OpenPipeWireRemote."""

    def __init__(self, address):
        self.connection = open_dbus_connection(address, enable_fds=True)
        self.bus = Proxy(message_bus, self.connection)

        # The request path embeds our unique name without ':' and with '.' -> '_'.
        self.sender = self.connection.unique_name.removeprefix(":").replace(".", "_")
        self.tokens = 0

    def close(self):
        self.connection.close()

    def wait_owner(self, name):
        """Block until `name` has an owner on the bus (NameOwnerChanged, no polling)."""
        rule = MatchRule(
            type="signal",
            sender=DBUS,
            interface=DBUS,
            member="NameOwnerChanged",
            path="/org/freedesktop/DBus",
        )
        rule.add_arg_condition(0, name)

        with self.connection.filter(rule) as queue:
            self.bus.AddMatch(rule)

            if self.bus.NameHasOwner(name)[0]:
                return

            while True:
                signal = self.connection.recv_until_filtered(queue, timeout=TIMEOUT)

                if signal.body[2]:
                    return

    def token(self, prefix):
        self.tokens += 1

        return f"sharereal{prefix}{self.tokens}"

    def request(self, method, signature, args, options, interface=SCREENCAST, *, timeout=TIMEOUT):
        """Call a portal method that answers through a Request object's Response signal."""
        token = self.token("r")
        path = f"{DESKTOP_PATH}/request/{self.sender}/{token}"
        rule = MatchRule(type="signal", interface=REQUEST, member="Response", path=path)

        with self.connection.filter(rule) as queue:
            self.bus.AddMatch(rule)
            options = dict(options, handle_token=("s", token))
            self.call(method, signature, (*args, options), interface)
            response, results = self.connection.recv_until_filtered(queue, timeout=timeout).body

        if response != 0:
            raise PortalError(f"{method}: response {response}")

        return {key: value for key, (_, value) in results.items()}

    def call(self, method, signature, args, interface=SCREENCAST):
        address = DBusAddress(DESKTOP_PATH, bus_name=DESKTOP, interface=interface)
        reply = self.connection.send_and_get_reply(
            new_method_call(address, method, signature, args), timeout=TIMEOUT
        )

        if reply.header.message_type.name == "error":
            raise PortalError(f"{method}: {reply.header.fields} {reply.body}")

        return reply.body


class Cast:
    """One ScreenCast session: picker answered by WM_TEST_PORTAL_PICK in wm-portal."""

    def __init__(self, bus):
        self.bus = bus
        created = bus.request(
            "CreateSession", "a{sv}", (), {"session_handle_token": ("s", bus.token("s"))}
        )
        self.session = created["session_handle"]

    def start(self):
        """SelectSources + Start; returns the stream list [(node_id, properties)]."""
        self.bus.request(
            "SelectSources",
            "oa{sv}",
            (self.session,),
            {
                "types": ("u", MONITOR),
                "cursor_mode": ("u", CURSOR_HIDDEN),
                "multiple": ("b", False),
            },
        )
        started = self.bus.request("Start", "osa{sv}", (self.session, ""), {})

        return [
            (node, {key: value for key, (_, value) in properties.items()})
            for node, properties in started["streams"]
        ]

    def remote(self):
        """A PipeWire fd limited to this session's nodes (the frontend's OpenPipeWireRemote)."""
        (fd,) = self.bus.call("OpenPipeWireRemote", "oa{sv}", (self.session, {}))

        return fd.to_raw_fd()

    def close(self):
        address = DBusAddress(
            self.session, bus_name=DESKTOP, interface="org.freedesktop.portal.Session"
        )
        self.bus.connection.send_and_get_reply(new_method_call(address, "Close"), timeout=TIMEOUT)
