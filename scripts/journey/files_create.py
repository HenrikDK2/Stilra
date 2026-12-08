"""New file from the folder background menu: empty folder, cancel, create and duplicate name."""

from directory_events import CREATE, DirectoryEvents
from files_drag_trash import click
from files_feedback import discard_old_frames
from visuals import deadline

# Pane area below any row or tile of the one-item fixture folder.
BLANK = (700, 950)


def open_name_field(desktop, trace):
    click(desktop, *BLANK, "right")

    with deadline("Folder background menu did not open"):
        trace(b"files-menu-ready", b"child=false")

    # New folder, New file: pick by keyboard so the popup position does not matter.
    desktop.key("Home", "Down", "Return")

    # The popup holds keyboard focus until it closes. A name committed before Main regains it
    # opens its error sheet unfocused, and the next key lands in the filter instead.
    with deadline("Main window did not regain the keyboard after the menu"):
        trace(b"files-keyboard-main")

    desktop.key("Ctrl+a")


def create_file(desktop, folder, listed, trace):
    desktop.step("open an empty folder")
    scratch = desktop.home / ".create-fixture"
    scratch.mkdir()
    desktop.key("Ctrl+l", "Ctrl+a")
    desktop.text(str(scratch))
    desktop.key("Return")
    listed(scratch)
    created = scratch / "notes.txt"

    desktop.step("cancel a new file from the folder background menu")
    open_name_field(desktop, trace)
    desktop.text("notes.txt")
    desktop.key("Escape")
    desktop.key("F5")
    listed(scratch)
    assert not created.exists(), "Cancel created a file"
    assert not list(scratch.iterdir())
    discard_old_frames(desktop)

    desktop.step("create a new file from the folder background menu")
    open_name_field(desktop, trace)
    desktop.text("notes.txt")

    with DirectoryEvents(scratch, CREATE) as events:
        desktop.key("Return")
        # Stop at the created name; draining the iterator would wait out the whole timeout.
        names = []

        for name in events.names(timeout=5):
            names.append(name)

            if name == b"notes.txt":
                break

        assert b"notes.txt" in names, names

    trace(b"files-op-done kind=new-file status=ok")
    assert created.read_bytes() == b""
    discard_old_frames(desktop)

    desktop.step(
        "keep a replacement empty file when undoing New file",
        rules=(
            ("app", "Could not undo: .*", "Undo refuses a replaced file"),
            ("action", "file operation failed: New file has been replaced.*", "Identity differs"),
        ),
    )
    swap = scratch / ".swap"
    swap.touch()
    identity = swap.stat().st_ino
    swap.replace(created)
    desktop.key("Ctrl+z")
    trace(b"files-op-error ")
    desktop.key("Right", "Return")
    trace(b"files-op-done kind=undo")
    assert created.stat().st_ino == identity and created.read_bytes() == b""
    discard_old_frames(desktop)

    desktop.step(
        "keep an existing file when the new name is taken",
        rules=(
            ("app", "Could not new-file: .*", "Creating over an existing name is expected to fail"),
            ("action", "file operation failed: File exists .*", "Exclusive creation refuses it"),
        ),
    )
    created.write_bytes(b"keep")
    open_name_field(desktop, trace)
    desktop.text("notes.txt")
    desktop.key("Return")
    trace(b"files-op-error ")
    desktop.key("s")
    trace(b"files-op-done kind=new-file")
    assert created.read_bytes() == b"keep"
    assert [item.name for item in scratch.iterdir()] == ["notes.txt"]

    # Back to the screenshots folder through the Places sidebar, as open_screenshots does.
    click(desktop, 170, 160)
    listed(folder.parent)
    desktop.key("F6", "Home", "Return")
    listed(folder)
    discard_old_frames(desktop)
    created.unlink()
    scratch.rmdir()
