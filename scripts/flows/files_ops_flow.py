"""Drive the file operations queue through the headless client."""

import fcntl
import os
import signal
import subprocess

from files_app_flow import files_session
from flow_session import HELPER, line, session
from panel_fixture import Pointer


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


def files_wayland_clipboard():
    with files_session(prepare=prepare_clipboard) as (display, app, home, _):
        source = home / "item.txt"
        line(app.stderr, b"files-ready")

        for key, operation in (("Ctrl+c", b"copy"), ("Ctrl+x", b"cut")):
            display.send("Down", "Down", key)
            line(app.stderr, b"files-clipboard set")

            probe = display.process([HELPER, "50", "uri"], stderr=subprocess.PIPE)
            line(probe.stderr, b"^selection$")
            display.send("v")
            line(probe.stderr, b"^text/uri-list " + source.as_uri().encode())
            line(
                probe.stderr,
                b"^x-special/gnome-copied-files " + operation + b" " + source.as_uri().encode(),
            )
            display.send("Escape")
            assert probe.wait() == 0


def files_wayland_drag():
    with files_session(prepare=prepare_clipboard) as (display, app, home, _):
        external = display.path / "external"
        external.write_text("external")
        line(app.stderr, b"files-ready")
        probe = display.process(
            [HELPER, "50", "uri"],
            env={"FLOW_FILE_URI": external.as_uri()},
            stderr=subprocess.PIPE,
        )
        line(probe.stderr, b"^entered$")
        display.send("c")
        line(probe.stderr, b"^selection$")
        pointer = Pointer(display)
        pointer.move((940, 137))
        display.send("Ctrl+v")
        done(app, "copy")
        assert (home / external.name).read_text() == "external"

        pointer.run("move 300 100", "button left down")
        line(probe.stderr, b"^uri drag started$")
        pointer.move((940, 103))
        line(probe.stderr, b"^uri source action.*Copy")
        pointer.run("button left up")
        done(app, "copy")
        line(probe.stderr, b"^uri drag finished$")
        assert (home / "destination" / external.name).read_text() == "external"

        pointer.run("move 940 171", "button left down", "move 300 100")
        line(probe.stderr, b"^uri drag entered$")
        pointer.move((310, 105))
        line(probe.stderr, b"^uri drag motion$")
        pointer.run("button left up")
        line(probe.stderr, b"^uri dropped " + (home / "item.txt").as_uri().encode())


def wayland_uri_drag():
    with session("--size", "640x240", env={"WM_BENCH_SIZE": "640x240"}) as display:
        uri = (display.path / "uri item").as_uri()
        owner = display.process(
            [HELPER, "50", "uri"], env={"FLOW_FILE_URI": uri}, stderr=subprocess.PIPE
        )
        line(owner.stderr, b"^entered$")
        display.send("c")
        line(owner.stderr, b"^selection$")
        target = display.process([HELPER, "80", "uri"], stderr=subprocess.PIPE)
        line(target.stderr, b"^selection$")
        display.send("v")
        line(target.stderr, b"^text/uri-list " + uri.encode())
        line(target.stderr, b"^x-special/gnome-copied-files copy " + uri.encode())

        pointer = Pointer(display)
        pointer.run("move 350 95", "button left down")
        line(owner.stderr, b"^uri drag started$")
        pointer.move((40, 95))
        line(target.stderr, b"^uri drag entered$")
        pointer.move((50, 95))
        line(target.stderr, b"^uri drag motion$")
        pointer.run("button left up")
        line(target.stderr, b"^uri dropped " + uri.encode())
        line(owner.stderr, b"^uri drag finished$")
        line(target.stderr, b"^uri drag left$")

        pointer.run("move 350 95", "button left down")
        line(owner.stderr, b"^uri drag started$")
        pointer.move((40, 95))
        line(target.stderr, b"^uri drag entered$")
        display.send("Escape")
        line(owner.stderr, b"^uri source cancelled$")
        line(target.stderr, b"^uri drag left$")
        pointer.run("button left up")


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
        source.chmod(0o600)
        trash = home.parent / "app-data" / "Trash"

        for directory in (trash, trash / "files", trash / "info"):
            directory.mkdir(parents=True, exist_ok=True)
            directory.chmod(0o755)

        display.send("F5")
        listed(app, 2)
        display.send("Down", "Down", "code111")
        outcome = line(app.stderr, rb"files-op-(done kind=trash status=ok|error)")
        assert b"status=ok" in outcome, outcome
        assert (trash / "files" / source.name).read_text() == "incoming"
        assert (trash / "files" / source.name).stat().st_mode & 0o777 == 0o600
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
        "files-wayland-clipboard": files_wayland_clipboard,
        "files-wayland-drag": files_wayland_drag,
        "wayland-uri-drag": wayland_uri_drag,
        "files-paste-across-windows": files_paste_across_windows,
        "files-paste-replace-undo": files_paste_replace_undo,
        "files-edit-trash-delete": files_edit_trash_delete,
        "files-list-during-copy": files_list_during_copy,
    }
