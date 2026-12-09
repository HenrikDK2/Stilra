"""Play gnome-keyring against the Stilra prompter: unlock prompt and exchange."""

import base64
import os
import subprocess
import time
from contextlib import closing

from cryptography.hazmat.primitives import hashes, padding
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from jeepney import (
    DBusAddress,
    HeaderFields,
    MessageType,
    new_method_call,
    new_method_return,
    new_signal,
)
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from captures import capture
from polkit_cases import call_from, response
from shell_cases import CENTER

NAME = "org.gnome.keyring.SystemPrompter"
SECRETS = "org.freedesktop.secrets"
REJECTED = ("keyring", "rejected prompter caller .*", "Strangers must be refused and logged")
PATH = "/org/gnome/keyring/Prompter"
INTERFACE = "org.gnome.keyring.internal.Prompter"
CARD = (600, 240, 720, 560)
CALLBACK = "/org/gnome/keyring/Prompt/p1"
# RFC 3526 group 5, the 1536-bit IKE group gcr uses.
PRIME = int(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A0879"
    "8E3404DDEF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B"
    "0BFF5CB6F406B7EDEE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA4836"
    "1C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804"
    "F1746C08CA237327FFFFFFFFFFFFFFFF",
    16,
)


class Exchange:
    """The client half of gcr's sx-aes-1 exchange."""

    def __init__(self):
        self.private = int.from_bytes(os.urandom(192), "big") >> 1
        self.key = None

    def public(self):
        public = pow(2, self.private, PRIME)
        encoded = base64.b64encode(public.to_bytes((public.bit_length() + 7) // 8, "big"))

        return "[sx-aes-1]\npublic=" + encoded.decode() + "\n"

    def receive(self, text):
        fields = dict(line.split("=", 1) for line in text.splitlines()[1:] if "=" in line)
        assert text.startswith("[sx-aes-1]\n"), text

        if self.key is None:
            peer = int.from_bytes(base64.b64decode(fields["public"]), "big")
            shared = pow(peer, self.private, PRIME).to_bytes(192, "big")
            self.key = HKDF(algorithm=hashes.SHA256(), length=16, salt=None, info=b"").derive(
                shared
            )

        if "secret" not in fields:
            return None

        decrypt = Cipher(
            algorithms.AES(self.key), modes.CBC(base64.b64decode(fields["iv"]))
        ).decryptor()
        padded = decrypt.update(base64.b64decode(fields["secret"])) + decrypt.finalize()
        unpad = padding.PKCS7(128).unpadder()

        return unpad.update(padded) + unpad.finalize()


def has_notice(frame):
    """True once the red form notice is painted: an error-colored pixel inside the card."""
    data = frame.data

    return any(
        data[at] > 200 and data[at + 1] < 120 and data[at + 2] < 120
        for at in range(0, len(data) - 2, 3)
    )


def prompt_properties(new):
    return {
        "title": ("s", "Unlock Keyring"),
        "message": ("s", "Authentication required"),
        "description": ("s", "Enter password for the 'login' keyring to unlock it."),
        "password-new": ("b", new),
        "continue-label": ("s", "Unlock"),
    }


def method(connection, member, signature, body):
    address = DBusAddress(PATH, NAME, INTERFACE)
    serial = next(connection.outgoing_serial)
    connection.send(new_method_call(address, member, signature, body), serial=serial)

    return serial


def ready(connection):
    request = call_from(connection, "PromptReady")
    connection.send(new_method_return(request))

    return request.body


def perform(connection, exchange, new=False):
    return method(
        connection,
        "PerformPrompt",
        "osa{sv}s",
        (CALLBACK, "password", prompt_properties(new), exchange.public()),
    )


def wait_owned(connection):
    for _ in range(100):
        if connection.send_and_get_reply(message_bus.NameHasOwner(NAME)).body[0]:
            return

        time.sleep(0.1)

    raise AssertionError("prompter never claimed " + NAME)


def serve(address, environment, check):
    """Run a prompter on the private bus while `check(connection)` talks to it."""
    with closing(open_dbus_connection(address)) as connection:
        with subprocess.Popen(
            ["stilra-polkit", "--watch-parent", "--keyring"],
            env=environment | {"DBUS_SESSION_BUS_ADDRESS": address},
            stdin=subprocess.PIPE,
        ) as process:
            try:
                check(connection)
            finally:
                process.stdin.close()
                assert process.wait(timeout=10) == 0


def refuse_strangers(desktop, connection):
    """Without the test override only the secrets owner running the keyring daemon may prompt."""
    wait_owned(connection)
    desktop.step(
        "refuse a client that does not own the Secret Service name",
        rules=(REJECTED,),
    )
    denied = method(connection, "BeginPrompting", "o", (CALLBACK,))
    error = response(connection, denied)
    assert error.header.fields[HeaderFields.error_name].endswith("AccessDenied")

    desktop.step(
        "refuse the Secret Service owner when its program is not the keyring daemon",
        rules=(REJECTED,),
    )
    claim = message_bus.RequestName(SECRETS, 4)
    assert connection.send_and_get_reply(claim).body == (1,)
    again = method(connection, "BeginPrompting", "o", (CALLBACK,))
    error = response(connection, again)
    assert error.header.fields[HeaderFields.error_name].endswith("AccessDenied")
    stray = method(connection, "StopPrompting", "o", (CALLBACK,))
    error = response(connection, stray)
    assert error.header.fields[HeaderFields.error_name].endswith("AccessDenied")


def run(desktop, address, environment, baseline):
    serve(address, environment, lambda connection: refuse_strangers(desktop, connection))
    fixture = environment | {"STILRA_KEYRING_ANY_CALLER": "1"}
    serve(address, fixture, lambda connection: exercise(desktop, connection, baseline))


def exercise(desktop, connection, baseline):
    desktop.step("begin prompting and receive the prompter key")
    exchange = Exchange()
    wait_owned(connection)
    method(connection, "BeginPrompting", "o", (CALLBACK,))
    first = ready(connection)
    assert first[0] == "" and first[2].startswith("[sx-aes-1]\npublic="), first
    assert exchange.receive(first[2]) is None

    desktop.step("type the keyring password into the Stilra prompt")
    before = desktop.until_frame(lambda _: True)
    perform(connection, exchange)
    desktop.until_frame(lambda frame: frame.crop(*CENTER).data != before.crop(*CENTER).data)
    capture(desktop, "keyring-unlock", crop=CARD)
    desktop.text("correct horse")
    capture(desktop, "keyring-unlock-typed", crop=CARD)
    desktop.key("Return")
    reply, _, text = ready(connection)
    assert reply == "yes"
    assert exchange.receive(text) == b"correct horse"
    desktop.until_frame(lambda frame: frame.crop(*CENTER).data == before.crop(*CENTER).data)

    desktop.step("cancel the prompt")
    perform(connection, exchange)
    desktop.until_frame(lambda frame: frame.crop(*CENTER).data != before.crop(*CENTER).data)
    desktop.key("Escape")
    reply, _, text = ready(connection)
    assert reply == "no" and exchange.receive(text) is None

    desktop.step("reject a new keyring password that does not match its confirmation")
    perform(connection, exchange, new=True)
    desktop.until_frame(lambda frame: frame.crop(*CENTER).data != before.crop(*CENTER).data)
    capture(desktop, "keyring-new", crop=CARD)
    desktop.text("first password")
    desktop.key("Tab")
    desktop.text("other password")
    desktop.key("Return")
    desktop.until_frame(lambda frame: has_notice(frame.crop(*CARD)))
    capture(desktop, "keyring-new-mismatch", crop=CARD)
    desktop.key("Escape")
    reply, _, text = ready(connection)
    assert reply == "no" and exchange.receive(text) is None
    desktop.until_frame(lambda frame: frame.crop(*CENTER).data == before.crop(*CENTER).data)

    desktop.step("ignore a NameOwnerChanged forged by a client")
    fresh = CALLBACK + "2"
    method(connection, "BeginPrompting", "o", (fresh,))
    ready(connection)
    prompter = connection.send_and_get_reply(message_bus.GetNameOwner(NAME)).body[0]
    me = connection.unique_name
    forged = new_signal(
        DBusAddress("/org/freedesktop/DBus", interface="org.freedesktop.DBus"),
        "NameOwnerChanged",
        "sss",
        (me, me, ""),
    )
    forged.header.fields[HeaderFields.destination] = prompter
    connection.send(forged)

    desktop.step("refuse a malformed exchange without showing a prompt")
    broken = method(
        connection,
        "PerformPrompt",
        "osa{sv}s",
        (fresh, "password", prompt_properties(False), "[sx-aes-1]\npublic=AA==\n"),
    )
    error = response(connection, broken)
    assert error.header.message_type == MessageType.error
    assert error.header.fields[HeaderFields.error_name].endswith("InvalidArgs")

    desktop.step("stop prompting")
    stop = method(connection, "StopPrompting", "o", (CALLBACK,))
    assert response(connection, stop).header.message_type == MessageType.method_return
    desktop.golden(CENTER, baseline, tolerance=2)
