"""Drive the file operations queue through the headless client."""

import fcntl
import os
import signal

from files_app_flow import files_session
from flow_session import line


def done(app, operation, status="ok"):
    line(app.stderr, f"files-op-done kind={operation} status={status}".encode())


def listed(app, count):
    line(app.stderr, rb"files-listed n=" + str(count).encode() + rb"\b")


def prepare_clipboard(home):
    (home / "destination").mkdir()
    (home / "item.txt").write_text("incoming")


def files_cut_paste():
    with files_session(prepare=prepare_clipboard) as (display, app, home, _):
        source = home / "item.txt"
        destination = home / "destination" / source.name
        line(app.stderr, b"files-ready")
        display.send("Down", "Down", "Ctrl+x")
        line(app.stderr, b"files-cut pending=true")
        display.send("Escape")
        line(app.stderr, b"files-cut pending=false")
        assert source.exists()
        display.send("Ctrl+x")
        line(app.stderr, b"files-cut pending=true")
        display.send("Up", "Return")
        line(app.stderr, rb"files-listed n=0\b")
        display.send("Ctrl+v")
        done(app, "move")
        assert destination.read_text() == "incoming" and not source.exists()
        display.send("Ctrl+z")
        done(app, "undo")
        assert source.read_text() == "incoming" and not destination.exists()
        display.send("Ctrl+Shift+z")
        done(app, "redo")
        assert destination.read_text() == "incoming" and not source.exists()


def files_copy_paste():
    def prepare(home):
        prepare_clipboard(home)
        (home / "destination" / "item.txt").write_text("existing")

    with files_session(prepare=prepare) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "Down", "Ctrl+c", "Up", "Return")
        line(app.stderr, b"files-listed n=1")
        display.send("Ctrl+v")
        line(app.stderr, b"files-op-conflict")
        display.send("k")
        done(app, "copy")
        assert (home / "item.txt").read_text() == "incoming"
        assert (home / "destination" / "item.txt").read_text() == "existing"
        copied = home / "destination" / "item (2).txt"
        assert copied.read_text() == "incoming"
        display.send("Ctrl+z")
        done(app, "undo")
        assert not copied.exists()
        assert (home / "item.txt").read_text() == "incoming"
        assert (home / "destination" / "item.txt").read_text() == "existing"
        display.send("Ctrl+Shift+z")
        done(app, "redo")
        assert copied.read_text() == "incoming"


def files_paste_across_windows():
    with files_session(prepare=prepare_clipboard) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "Down", "Ctrl+x")
        line(app.stderr, b"files-cut pending=true")
        display.send("Ctrl+n")
        ready = set()

        while len(ready) < 2:
            event = line(app.stderr, rb"files-ready|files-cut pending=true")
            ready.add(event.split()[0])

        display.send("Down", "Return")
        line(app.stderr, rb"files-listed n=0\b")
        display.send("Ctrl+v", "Ctrl+z")
        cleared = 0
        completed = []

        while cleared < 2 or len(completed) < 2:
            event = line(app.stderr, rb"files-cut pending=false|files-op-done kind=(move|undo)")

            if b"pending=false" in event:
                cleared += 1
            else:
                completed.append(event.split(b" kind=", 1)[1].strip())

        assert completed == [b"move status=ok", b"undo status=ok"]
        source = home / "item.txt"
        destination = home / "destination" / source.name
        assert source.read_text() == "incoming" and not destination.exists()
        display.send("Ctrl+w")


def files_paste_replace_undo():
    def prepare(home):
        prepare_clipboard(home)
        destination = home / "destination" / "item.txt"
        destination.write_text("existing")
        os.utime(destination, (1_700_000_000, 1_700_000_000))

    with files_session(prepare=prepare) as (display, app, home, _):
        source = home / "item.txt"
        destination = home / "destination" / source.name
        line(app.stderr, b"files-ready")
        display.send("Down", "Down", "Ctrl+x", "Up", "Return")
        listed(app, 1)
        display.send("Ctrl+v")
        line(app.stderr, b"files-op-conflict")
        display.send("Return")
        done(app, "move")
        assert not source.exists() and destination.read_text() == "incoming"
        display.send("Ctrl+z")
        done(app, "undo")
        assert source.read_text() == "incoming" and destination.read_text() == "existing"


def files_edit_trash_delete():
    with files_session(prepare=prepare_clipboard) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Ctrl+Shift+n", "n", "Return")
        done(app, "new-folder")
        assert (home / "n").is_dir()
        display.send("Ctrl+z")
        done(app, "undo")
        assert not (home / "n").exists()
        display.send("F5")
        line(app.stderr, rb"files-listed n=2\b")
        display.send("Down", "Down", "F2", "r", "Return")
        done(app, "rename")
        source = home / "r.txt"
        assert source.read_text() == "incoming"
        display.send("F5")
        listed(app, 2)
        display.send("Down", "Down", "code111")
        done(app, "trash")
        trash = home.parent / "app-data" / "Trash"
        assert (trash / "files" / source.name).read_text() == "incoming"
        assert "DeletionDate=" in (trash / "info" / "r.txt.trashinfo").read_text()
        display.send("Ctrl+z")
        done(app, "undo")
        assert source.read_text() == "incoming"
        assert list((trash / "info").iterdir()) == []
        display.send("F5")
        listed(app, 2)
        display.send("Down", "Down", "Shift+code111", "Return")
        assert source.exists()
        display.send("Shift+code111", "Tab", "Return")
        done(app, "delete")
        assert not source.exists()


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


def files_list_during_copy():
    with files_session(prepare=lambda home: prepare_copy(home, 1, 128)) as (
        display,
        app,
        home,
        _,
    ):
        line(app.stderr, b"files-ready")

        # A write lease holds the worker's open until navigation has presented.
        # SIGIO confirms the worker reached the open before we send input.
        lease_signal = {signal.SIGIO}
        mask = signal.pthread_sigmask(signal.SIG_BLOCK, lease_signal)

        try:
            with (home / "payload").open("r+b") as stream:
                fcntl.fcntl(stream, fcntl.F_SETLEASE, fcntl.F_WRLCK)
                navigate_during_copy(
                    display, app, 128, copy_started=lambda: signal.sigwait(lease_signal)
                )
        finally:
            signal.sigtimedwait(lease_signal, 0)
            signal.pthread_sigmask(signal.SIG_SETMASK, mask)

        done(app, "copy")

        with (home / "destination" / "payload").open("rb") as stream:
            stream.seek(-4, os.SEEK_END)
            assert stream.read() == b"tail"


def named_flows():
    return {
        "files-cut-paste": files_cut_paste,
        "files-copy-paste": files_copy_paste,
        "files-paste-across-windows": files_paste_across_windows,
        "files-paste-replace-undo": files_paste_replace_undo,
        "files-edit-trash-delete": files_edit_trash_delete,
        "files-list-during-copy": files_list_during_copy,
    }
