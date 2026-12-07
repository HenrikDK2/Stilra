"""Empty seeded Trash and deliver a file to a second Wayland client."""

import subprocess
import time
from pathlib import Path

from directory_events import CREATE, MOVED_TO, DirectoryEvents
from files_feedback import hover_and_cancel
from files_fixture import fixture_png, save_preview
from pointer_feedback import allow_cursor_capture, check_drag_source_disconnect
from visuals import config_edit, deadline, first_map


FOCUS = bytes((25, 231, 242))
LIST_SOFT = bytes((43, 82, 125))
LIST_ACCENT = bytes((18, 102, 170))
EMPTY = bytes((49, 86, 119))
RECEIVER = bytes((135, 47, 105))
POPOVER = bytes((73, 51, 102))
DESTRUCTIVE = bytes((255, 140, 144))
OLD_DESTRUCTIVE = bytes((255, 107, 94))
TRASH_BANNER = (0, 100, 320, 180)
CONFIRM_BUTTON_AREA = (1030, 550, 385, 135)
DELETE_KEY = "code111"  # Linux evdev KEY_DELETE


def drag_files(desktop, listed, trace):
    dragged = move_files(desktop, desktop.home / ".drag-source", listed, trace)

    with config_edit(desktop, allow_cursor_capture):
        drop_into_peer(desktop, dragged, listed)

    desktop.key("Alt+Home")
    listed(desktop.home)


def seed_trash(env):
    trash = Path(env["XDG_DATA_HOME"]) / "Trash"
    payloads, records = (trash / name for name in ("files", "info"))
    payloads.mkdir(parents=True, mode=0o700)
    records.mkdir(mode=0o700)

    for name in ("regular", "missing-metadata"):
        (payloads / name).write_text(name)

    (records / "regular.trashinfo").write_bytes(b"malformed record")
    (records / "orphan.trashinfo").write_bytes(b"")
    nested = payloads / "folder" / "nested"
    nested.mkdir(parents=True)
    (nested / "child.txt").write_text("Permanently remove this tree")
    (records / "folder.trashinfo").write_text("[Trash Info]\nPath=/original/folder\n")

    return payloads, records


def color_run(frame, color):
    for y in range(frame.height):
        row = frame.data[y * frame.width * 3 : (y + 1) * frame.width * 3]
        start = row.find(color * 16)

        if start >= 0 and start % 3 == 0:
            return start // 3 + 8, y

    return None


def trash_button(desktop):
    with deadline("Trash has no Empty button"):
        frame = desktop.until_frame(lambda shot: color_run(shot.crop(*TRASH_BANNER), EMPTY))

    x, y = color_run(frame.crop(*TRASH_BANNER), EMPTY)

    return x, y + TRASH_BANNER[1] + 8


def click(desktop, x, y, button="left"):
    desktop.pointer(f"move {x} {y}", f"button {button} down", f"button {button} up")


def confirm_frame(desktop, message, trigger):
    # An operation can finish before the compositor presents the dismissed card.
    # Start from a clear frame so the next red action belongs to this trigger.
    with deadline("the previous confirmation stayed visible"):
        desktop.until_frame(lambda shot: confirm_action(shot) is None)

    with deadline(message):
        return desktop.until_frame(confirm_action, trigger=trigger)


def confirm_action(frame):
    area = frame.crop(*CONFIRM_BUTTON_AREA)
    old_fill = color_run(area, OLD_DESTRUCTIVE)

    if old_fill:
        x, y = old_fill
        return CONFIRM_BUTTON_AREA[0] + x, CONFIRM_BUTTON_AREA[1] + y + 3

    for y in range(area.height):
        red = area.row(y).find(DESTRUCTIVE)

        if red >= 0 and red % 3 == 0:
            return CONFIRM_BUTTON_AREA[0] + red // 3, CONFIRM_BUTTON_AREA[1] + y


def accept_confirmation(desktop, frame):
    with deadline("Files confirmation did not close after accepting"):
        desktop.until_frame(
            lambda shot: confirm_action(shot) is None,
            trigger=lambda: click(desktop, *confirm_action(frame)),
        )


def trash_cases(desktop, trash, listed, trace):
    delete_from_trash(desktop, trash, listed, trace)
    empty_trash(desktop, trash, trace)
    delete_from_menu(desktop, trash, listed, trace)


def delete_from_trash(desktop, trash, listed, trace):
    desktop.step("confirm Delete in Trash and remove the folder and matching trashinfo")
    payloads, records = trash
    x, y = trash_button(desktop)
    click(desktop, x - 65, y)
    listed(payloads)
    click(desktop, 600, 113)

    confirmation = confirm_frame(
        desktop, "Delete in Trash did not ask for confirmation", lambda: desktop.key(DELETE_KEY)
    )
    assert (payloads / "folder" / "nested" / "child.txt").is_file()
    assert (records / "folder.trashinfo").is_file()
    x, y = confirm_action(confirmation)
    hover_and_cancel(desktop, (x + 12, y), (x, y + 90))
    assert (payloads / "folder").is_dir()
    accept_confirmation(desktop, confirmation)
    trace(b"files-op-done kind=delete status=ok")
    trace(b"files-trash label=Trash (2)")
    assert not (payloads / "folder").exists()
    assert not (records / "folder.trashinfo").exists()
    assert (records / "regular.trashinfo").is_file()


def empty_trash(desktop, trash, trace):
    desktop.step("hover both Empty Trash confirmation buttons and cancel")
    x, y = trash_button(desktop)

    def open_card():
        click(desktop, x, y)

    confirmation = confirm_frame(desktop, "Empty Trash confirmation did not appear", open_card)
    save_preview(desktop, confirmation, "empty-trash", (770, 425, 750, 290))
    _, accept_y = confirm_action(confirmation)
    right = assert_compact_frost(confirmation)
    cancel = (right - round((24 + 124 + 8 + 14) * 1.15), accept_y + 4)
    accept = (right - round((24 + 14) * 1.15), accept_y + 4)

    for label, (button_x, button_y) in (("Cancel", cancel), ("Empty Trash", accept)):
        sample = (button_x - 3, button_y - 3, 6, 6)
        idle = confirmation.crop(*sample)

        with deadline(f"{label} did not show pointer hover"):
            desktop.until_frame(
                lambda frame: frame.crop(*sample).max_difference(idle) > 2,
                trigger=lambda: desktop.pointer(f"move {button_x} {button_y}"),
            )

    with deadline("Cancel did not dismiss Empty Trash"):
        desktop.until_frame(
            lambda frame: confirm_action(frame) is None, trigger=lambda: click(desktop, *cancel)
        )

    assert len(list(trash[0].iterdir())) == 2
    desktop.step("confirm Empty Trash with corrupt and missing metadata")
    confirmation = confirm_frame(desktop, "Empty Trash did not reopen", open_card)
    assert len(list(trash[0].iterdir())) == 2
    accept_confirmation(desktop, confirmation)
    trace(b"files-op-done kind=empty-trash status=ok")
    trace(b"files-trash label=Trash (0)")
    assert all(not list(directory.iterdir()) for directory in trash)

    desktop.step("see Empty disappear when Trash reaches zero")

    with deadline("Empty button stayed visible with Trash (0)"):
        desktop.until_frame(lambda shot: color_run(shot.crop(*TRASH_BANNER), EMPTY) is None)


def assert_compact_frost(frame):
    # The test theme uses a purple glass tint, distinct from Files' list colors.
    # Measure its widest horizontal run above the body and buttons.
    widest = (0, 0, 0)

    for y in range(440, 575):
        start = None

        for x in range(730, 1520):
            red, green, blue = frame.pixel(x, y)
            glass = 45 < red < 130 and blue - red > 21 and blue - green > 34

            if glass:
                if start is None:
                    start = x
            elif start is not None:
                widest = max(widest, (x - start, start, y))
                start = None

        if start is not None:
            widest = max(widest, (1520 - start, start, y))

    width, start, y = widest
    assert 486 <= width <= 500, f"Expected a 432px card at 1.15, saw a {width}px glass run"
    backdrop = frame.pixel(start - 24, y)
    mixed = tuple((217 * tint + 38 * under + 127) // 255 for tint, under in zip(POPOVER, backdrop))
    pixels = [frame.pixel(x, y) for x in range(start + 16, start + width - 16)]
    glass_pixels = sum(
        max(abs(channel - expected) for channel, expected in zip(pixel, mixed)) <= 2
        for pixel in pixels
    )
    assert glass_pixels >= len(pixels) * 0.95, f"Card lacks Frost pixels near {mixed}"

    return start + width


def delete_from_menu(desktop, trash, listed, trace):
    desktop.step("confirm Delete permanently from the item context menu outside Trash")
    source = desktop.home / ".permanent-delete"
    source.mkdir()
    item = source / "remove.txt"
    item.write_text("Delete directly")
    shortcut = source / "shortcut.txt"
    shortcut.write_text("Delete directly with the keyboard")
    open_path(desktop, source, listed)
    click(desktop, 600, 113, "right")
    trace(b"files-menu-ready")
    confirmation = confirm_frame(
        desktop,
        "Delete permanently context action did not ask for confirmation",
        lambda: desktop.key("Home", *(["Down"] * 6), "Return"),
    )
    assert item.is_file()
    accept_confirmation(desktop, confirmation)
    trace(b"files-op-done kind=delete status=ok")
    assert not item.exists()

    desktop.key("F5")
    listed(source)
    desktop.key("Home")
    confirmation = confirm_frame(
        desktop,
        "Shift+Delete did not ask for confirmation",
        lambda: desktop.key(f"Shift+{DELETE_KEY}"),
    )
    assert shortcut.is_file()
    accept_confirmation(desktop, confirmation)
    trace(b"files-op-done kind=delete status=ok")
    assert not shortcut.exists()
    assert all(not list(directory.iterdir()) for directory in trash)


def open_path(desktop, path, listed):
    desktop.key("Ctrl+l", "Ctrl+a")
    desktop.text(str(path))
    desktop.key("Return")
    listed(path)


def ink_size(frame):
    points = [
        (x, y)
        for y in range(frame.height)
        for x in range(frame.width)
        if min(frame.pixel(x, y)) >= 128
    ]
    assert points, "Label ink is missing"
    x, y = zip(*points)

    return max(x) - min(x) + 1, max(y) - min(y) + 1


def list_selection_visible(frame):
    for y in (172, 221):
        middle = frame.crop(535, y, 12, 1)
        end = frame.crop(frame.width - 24, y, 12, 1)
        edge = frame.crop(frame.width - 5, y, 5, 1)
        name = frame.crop(412, y - 9, 112, 19)

        if middle.data != LIST_SOFT * 12 or end.data != LIST_SOFT * 12:
            return False

        if LIST_SOFT in edge.data or LIST_ACCENT * 8 in name.data:
            return False

    return LIST_SOFT not in frame.crop(535, 194, 12, 1).data


def move_files(desktop, source, listed, trace):
    folder = source / "Drop"
    folder.mkdir(parents=True)
    item = source / "drag.png"
    item.write_bytes(fixture_png())
    second = source / "preview.txt"
    second.write_text("Second selected file")
    open_path(desktop, source, listed)
    thumbnail = bytes((235, 21, 161))
    desktop.region((240, 145, 300, 49), lambda shot: thumbnail * 8 in shot.data)
    desktop.step("see two inset Details selection fills span the row")

    def select_two():
        click(desktop, 600, 147)
        desktop.key("Shift+Down")

    with deadline("Details selection did not cover both rows"):
        desktop.until_frame(list_selection_visible, trigger=select_two)

    desktop.step("see a neutral drag stack, count badge and highlighted accepting folder")
    target = (400, 98, 175, 30)
    icon = (601, 114, 100, 85)

    with deadline("Drag icon or folder highlight missing"):
        frame = desktop.until_frame(
            lambda shot: (
                FOCUS * 12 in shot.crop(*target).data
                and thumbnail * 8 in shot.crop(*icon).data
                and LIST_ACCENT * 12 in shot.crop(*icon).data
            ),
            trigger=lambda: desktop.pointer(
                "move 600 147", "button left down", "move 660 155", "move 600 113"
            ),
        )

    # The accepting row can cross behind the drag surface. Below it, only the badge is accent.
    assert FOCUS not in frame.crop(599, 146, 90, 51).data, "Drag stack has a focus outline"
    assert list_selection_visible(frame), "Drag sources lost their Details row selection"
    save_preview(desktop, frame, "drag", (240, 80, 550, 125))

    desktop.step("see Inter Regular in the Drop row and Move chip")
    # At 1.15 Inter's lowercase descender and the Move cap are distinct from the old fallback.
    row_ink = ink_size(frame.crop(412, 103, 47, 30))
    move_ink = ink_size(frame.crop(614, 174, 60, 21))
    assert row_ink == (33, 14), f"Drop label ink is {row_ink}"
    assert move_ink[0] in (34, 35) and move_ink[1] in (10, 11), f"Move chip ink is {move_ink}"

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.pointer("button left up")
        assert b"drag.png" in events.names(timeout=5)

    trace(b"files-op-done kind=move status=ok")
    assert not item.exists()
    assert not second.exists()
    assert (folder / item.name).read_bytes() == fixture_png()
    assert (folder / second.name).read_text() == "Second selected file"

    return folder


def drop_into_peer(desktop, folder, listed):
    desktop.step("drop text/uri-list into a second Files client")
    open_path(desktop, folder, listed)
    destination = desktop.home / ".drag-receiver"
    target = destination / "Drop"
    target.mkdir(parents=True)
    config = destination / ".files.conf"
    config.write_text(
        f"files {{\n translucent = no\n}}\ntheme {{\n popover = #{RECEIVER.hex()}\n"
        f" focus = #{FOCUS.hex()}\n}}\n"
    )
    env = desktop.env.copy()
    env.pop("DBUS_SESSION_BUS_ADDRESS")
    started = time.monotonic_ns()

    with subprocess.Popen(["files", "--config", str(config), str(destination)], env=env) as peer:
        try:
            first_map(desktop, rb'app_id=Some\("files"\)', started)
            banner = (0, 100, 1920, 180)

            frame = desktop.region(banner, lambda strip: color_run(strip, RECEIVER))
            receiver_x = color_run(frame, RECEIVER)[0] - 8
            source_x = (receiver_x + frame.width // 2) % frame.width

            with DirectoryEvents(target, CREATE | MOVED_TO) as events:
                with deadline("Second Files client did not accept the drag"):
                    desktop.until_frame(
                        lambda shot: FOCUS * 12 in shot.crop(receiver_x + 285, 98, 70, 28).data,
                        trigger=lambda: desktop.pointer(
                            f"move {source_x + 370} 113",
                            "button left down",
                            f"move {source_x + 380} 140",
                            f"move {receiver_x + 370} 113",
                        ),
                    )

                desktop.pointer("button left up")
                assert b"drag.png" in events.names(timeout=5)

            assert (target / "drag.png").read_bytes() == fixture_png()
            assert (folder / "drag.png").exists()

            check_drag_source_disconnect(
                desktop,
                peer,
                receiver_x + 370,
                lambda shot: color_run(shot.crop(*banner), RECEIVER) is None,
            )
            assert (target / "drag.png").exists()
        finally:
            if peer.poll() is None:
                peer.terminate()

            peer.wait(timeout=10)
