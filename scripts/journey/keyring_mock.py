"""Serve the Secret Service calls the NetworkManager agent makes to a private peer."""

from jeepney import HeaderFields, new_method_return

from polkit_cases import call_from

SESSION = "/org/freedesktop/secrets/session/test"
ITEM = "/org/freedesktop/secrets/collection/default/item"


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


def serve_items(connection, serial, uuid, entries):
    """Answer a search with one item per (key, text) entry, then serve each item."""
    paths = [ITEM + str(index or "") for index in range(len(entries))]
    search(connection, uuid, paths, serial)

    for path, (key, text) in zip(paths, entries):
        attrs = call_from(connection, "Get")
        assert attrs.header.fields[HeaderFields.path] == path
        connection.send(new_method_return(attrs, "v", (("a{ss}", {"setting-key": key}),)))
        secret = call_from(connection, "GetSecret")
        assert secret.header.fields[HeaderFields.path] == path
        assert secret.body == (SESSION,)
        value = (SESSION, b"", text.encode(), "text/plain")
        connection.send(new_method_return(secret, "(oayays)", (value,)))


def stored_password(connection, serial):
    serve_items(connection, serial, "stored", [("password", "stored-secret")])


def stored_identity(connection, serial, identity):
    """Serve a keyring holding the remembered password and username."""
    serve_items(
        connection, serial, "stored", [("password", "stored-secret"), ("username", identity)]
    )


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
