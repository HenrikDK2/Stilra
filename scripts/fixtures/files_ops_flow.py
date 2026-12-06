"""Drive the file operations queue through the headless client."""

import os

from flow_session import line


def done(app, operation, status="ok"):
    line(app.stderr, f"files-op-done kind={operation} status={status}".encode())


def prepare_copy(home, megabytes, entries=10_000, *, payload=None):
    (home / "destination").mkdir()
    (home / "listing").mkdir()
    source = home / "payload"

    if payload is None:
        with source.open("wb") as stream:
            stream.truncate(megabytes * 1024 * 1024)
            stream.seek(-4, os.SEEK_END)
            stream.write(b"tail")
    else:
        os.link(payload, source)

    listing = os.open(home / "listing", os.O_DIRECTORY)

    try:
        for index in range(entries):
            os.close(os.open(f"item-{index:05}", os.O_CREAT, 0o600, dir_fd=listing))
    finally:
        os.close(listing)


def navigate_during_copy(display, app, entries=10_000, *, copying=True, copy_started=lambda: None):
    display.send("Down", "Down", "Down", "Ctrl+c", "Up", "Up", "Return")
    line(app.stderr, rb"files-listed n=0\b")

    if copying:
        display.send("Ctrl+v")
        line(app.stderr, b"files-op-start kind=copy")
        copy_started()

    display.send("Alt+Up")
    parent = line(app.stderr, rb"files-listed n=3\b|files-op-done kind=copy")
    assert b"files-listed" in parent, parent
    display.send("Down", "Down", "Return")
    expected = f"files-listed n={entries} ".encode()
    result = line(app.stderr, expected + b"|files-op-done kind=copy")
    assert expected in result, result

    return result
