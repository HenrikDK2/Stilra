"""Verify the Files selection's properties through the existing desktop flow."""

import configparser
import hashlib
import shutil
import time
from pathlib import Path

import captures
from files_fixture import PROPERTIES_RGB as PREVIEW, fixture_png
from files_drag_trash import click, open_path
from files_feedback import (
    action_captions_are_regular,
    assert_cursor,
    check_disabled,
    dropdown_edges_match,
    filtered_account_row,
    hover_and_cancel,
    sublabel_matches,
)
from visuals import FIELD_FOCUS as FOCUS, deadline, field_caret, first_map


SELECTION = bytes.fromhex("382d1d")
ACCENT = bytes.fromhex("f5a524")
BACKGROUND = bytes.fromhex("14161c")


def properties_origin(frame):
    line = BACKGROUND * 540

    for y in range(frame.height):
        x = frame.row(y).find(line)

        if x >= 0:
            return x // 3, y

    return None


def height(line):
    """The window height a files-properties-frame trace reports."""
    return int(line.split(b"height=")[1].split()[0])


def open_properties(desktop, *selection):
    started = time.monotonic_ns()
    desktop.key(*selection, "Alt+Return")

    with deadline("Properties did not open a new window"):
        first_map(desktop, rb'app_id=Some\("files"\)', started)


def inspect_properties(desktop, root, image, listed, trace, open_row):
    desktop.step("see recursive size and counts in a folder's Properties")
    open_row(desktop, root, listed)

    def usage(count, files, folders):
        expected = f"files-properties bytes={count} files={files} folders={folders} stopped=false"

        with deadline("Properties did not display the selection's size and counts"):
            trace(expected.encode())

    def show(*selection):
        open_properties(desktop, *selection)

    def close():
        desktop.key("Escape")
        trace(b"files-keyboard-main")

    def at(x, y, *, frame=None):
        if frame is None:
            frame = desktop.until_frame(lambda shot: properties_origin(shot) is not None)

        left, top = properties_origin(frame)
        click(desktop, left + round(x * 1.15), top + round(y * 1.15))

    def feedback(x, y, *, frame=None, sample_offset=0):
        if frame is None:
            frame = desktop.until_frame(lambda shot: properties_origin(shot) is not None)

        left, top = properties_origin(frame)
        px, py = point = (left + round(x * 1.15), top + round(y * 1.15))
        bounds = (px + sample_offset - 6, py - 6, 12, 12)
        hover_and_cancel(desktop, point, (left + 580, top + 90), bounds, idle=frame, leave=True)

    def account_row(name, y, permissions, *, system=False):
        left, top = properties_origin(permissions)
        row, frame = filtered_account_row(desktop, left, top, name, y, permissions, system=system)
        feedback(485, row, frame=frame)
        at(485, row, frame=frame)

    def checksum(y, file, digest):
        feedback(475, y)
        frame = desktop.until_frame(lambda shot: properties_origin(shot) is not None)
        left, top = properties_origin(frame)
        value = (left + round(230 * 1.15), top + round((y - 10) * 1.15), 180, 22)
        before = frame.crop(*value)
        x, cy = left + round(475 * 1.15), top + round(y * 1.15)
        desktop.pointer(
            f"move {x} {cy}", "button left down", "button left up", f"move {left + 580} {top + 90}"
        )

        with deadline("Properties did not calculate the selected checksum"):
            trace(b"files-properties-checksum-saved")

        frame = desktop.until_frame(lambda shot: shot.crop(*value).max_difference(before) > 20)
        feedback(475, y, frame=frame)
        at(475, y)

        with deadline("Properties did not publish the copied checksum"):
            trace(b"files-clipboard set")

        actual = desktop.run("wl-paste", "--type", "text/plain").strip()
        assert actual == digest(file.read_bytes()).hexdigest().encode()

    def capture(name, tab, *, popup=None):
        def ready(shot):
            if (origin := properties_origin(shot)) is None:
                return False

            left, top = origin
            underline = shot.crop(left + round((62 + 112 * tab) * 1.15), top + 190, 24, 4)

            if ACCENT * 20 not in underline.data:
                return False

            if popup is not None:
                search = shot.crop(left + round(335 * 1.15), top + round(253 * 1.15), 200, 8)
                return (FOCUS * 50 in search.data) == popup

            return True

        with deadline(f"Properties did not render {name}"):
            frame = desktop.until_frame(ready)

        return captures.capture(frame, "properties-" + name.replace(" ", "-"))

    show("Home")
    usage(4096, 2, 1)
    desktop.key("Ctrl+Tab")
    trace(b"files-properties-frame tab=Permissions")
    folder_permissions = capture("permissions", 1)
    desktop.step("see the Inter glyph pixels in the enclosed-items sublabel")
    sublabel_matches(folder_permissions, properties_origin(folder_permissions), BACKGROUND)
    feedback(42, 534, frame=folder_permissions)
    at(42, 534, frame=folder_permissions)
    at(42, 534)
    desktop.step("dismiss Properties through the window manager")
    left, top = properties_origin(folder_permissions)
    title_corner = folder_permissions.crop(left + 596, top + 11, 37, 36)
    assert title_corner.data == BACKGROUND * (37 * 36), "Properties has a titlebar close button"
    at(530, 25)
    desktop.step("skip the empty Details tab for a folder")
    desktop.key("Ctrl+Tab")
    trace(b"files-properties-frame tab=Storage")
    desktop.key("Alt+F4")
    trace(b"files-keyboard-main")

    desktop.step("rename an image from its Properties thumbnail")
    show("End")
    image_size = image.stat().st_size
    usage(image_size, 1, 0)

    with deadline("Properties did not render the image thumbnail"):
        desktop.until_frame(lambda frame: bytes(PREVIEW) * 55 in frame.data)

    general = capture("general", 0)
    desktop.step("read the end of a long containing folder path")
    left, top = properties_origin(general)
    # Letters in the path suffix reach above the dots of a tail ellipsis.
    path_end = general.crop(left + 468, top + 253, 8, 10)
    assert max(path_end.data) > 90, "The containing folder name was truncated from the end"
    desktop.step("see regular-weight Open and Change captions in Properties")
    action_captions_are_regular(general, left, top)

    selected = desktop.until_frame(
        lambda frame: field_caret(frame, FOCUS) is not None,
        trigger=lambda: at(150, 73, frame=general),
    )
    initial = field_caret(selected, FOCUS)

    with deadline("Home did not move the Properties caret to the start"):
        start = desktop.until_frame(
            lambda frame: (caret := field_caret(frame, FOCUS)) is not None and caret < initial,
            trigger=lambda: desktop.key("Home"),
        )

    left = field_caret(start, FOCUS)
    desktop.key("Ctrl+a")
    desktop.text("wrong")

    with deadline("Cut did not move the Properties caret to the start"):
        desktop.until_frame(
            lambda frame: field_caret(frame, FOCUS) == left,
            trigger=lambda: desktop.key("Shift+Home", "Ctrl+x"),
        )

    trace(b"files-clipboard set")
    assert desktop.run("wl-paste", "--type", "text/plain").strip() == b"wrong"

    with deadline("Paste did not move the Properties caret from the start"):
        desktop.until_frame(
            lambda frame: (caret := field_caret(frame, FOCUS)) is not None and caret > left,
            trigger=lambda: desktop.key("Ctrl+v"),
        )

    with deadline("Shift+Home did not select the pasted Properties name"):
        desktop.until_frame(
            lambda frame: field_caret(frame, FOCUS, selection=SELECTION) == left,
            trigger=lambda: desktop.key("Shift+Home"),
        )

    desktop.text("sample.png")
    desktop.key("Escape")
    assert image.is_file()
    desktop.key("F2")
    desktop.text("renamed")
    desktop.key("Return")
    trace(b"files-properties-renamed")
    renamed = root / "renamed.png"
    assert renamed.is_file(), sorted(item.name for item in root.iterdir())
    assert renamed.read_bytes() == fixture_png(PREVIEW) and not image.exists()
    usage(image_size, 1, 0)

    desktop.step("apply the executable permission from Properties")
    feedback(185, 143)
    at(185, 143)
    tall = height(trace(b"files-properties-frame tab=Permissions"))
    desktop.step("select an owner inside the Permissions dropdown")
    owner = renamed.owner()
    permissions = capture("permissions", 1)
    feedback(445, 225, frame=permissions)
    at(445, 225)
    trace(b"files-properties-frame tab=Permissions")
    popup = capture("owner-dropdown", 1, popup=True)
    dropdown_edges_match(popup, properties_origin(popup))
    account_row(owner, 225, permissions, system=renamed.stat().st_uid < 1000)
    trace(b"files-properties-ownership-saved")
    assert renamed.owner() == owner

    desktop.step("search for a group inside the Permissions dropdown")
    group = renamed.group()
    permissions = capture("closed owner dropdown", 1, popup=False)
    left, top = properties_origin(permissions)
    group_search = (left + round(380 * 1.15), top + round(320 * 1.15), 165, 26)
    closed = permissions.crop(*group_search)
    feedback(445, 271, frame=permissions)
    at(445, 271)
    at(360, 312)
    assert_cursor(desktop, "text")
    desktop.pointer("scroll down", "scroll up")
    account_row(group, 271, permissions, system=renamed.stat().st_gid < 1000)
    trace(b"files-properties-ownership-saved")
    desktop.golden(group_search, closed, tolerance=5)
    assert renamed.group() == group

    for y in (399, 443, 487):
        for x in (283, 375, 468):
            feedback(x, y, frame=permissions, sample_offset=-24)

    left, top = properties_origin(permissions)
    apply_area = (left + round(475 * 1.15) - 6, top + round(618 * 1.15) - 6, 12, 12)
    disabled = permissions.crop(*apply_area)
    check_disabled(desktop, (apply_area[0] + 6, apply_area[1] + 6), idle=permissions)
    enabled = desktop.until_frame(
        lambda shot: shot.crop(*apply_area).max_difference(disabled) > 4,
        trigger=lambda: at(42, 540, frame=permissions),
    )
    feedback(475, 618, frame=enabled)
    at(475, 618)
    trace(b"files-properties-permissions-saved")
    assert renamed.stat().st_mode & 0o777 == 0o700
    usage(image_size, 1, 0)

    desktop.step("read image metadata and calculate a checksum in Details")
    feedback(295, 143)
    at(295, 143)
    trace(b"files-properties-frame tab=Details")
    capture("details-media", 2)
    checksum(311, renamed, hashlib.sha256)
    checksum(355, renamed, hashlib.md5)

    feedback(410, 143)
    at(410, 143)
    trace(b"files-properties-frame tab=Storage")

    desktop.step("change the PNG default application from Properties")
    feedback(70, 143, frame=capture("storage", 3))
    at(70, 143)
    general = capture("general", 0)
    feedback(475, 269, frame=general)
    left, top = properties_origin(general)
    title = (left + 29, top + 208, 260, 34)

    def association_picker(frame):
        baseline = frame.crop(*title)
        at(475, 269, frame=frame)

        return desktop.until_frame(lambda shot: shot.crop(*title).max_difference(baseline) > 40)

    applications = association_picker(general)
    feedback(490, 197, frame=applications)
    at(490, 197, frame=applications)
    general_title = general.crop(*title)
    general = desktop.until_frame(lambda shot: shot.crop(*title).max_difference(general_title) <= 2)
    applications = association_picker(general)
    feedback(350, 245, frame=applications)
    at(350, 245, frame=applications)
    trace(b"files-default-saved")
    config = configparser.ConfigParser()
    config.read(Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list")
    assert config["Default Applications"]["image/png"].split(";")[0] == "journey-properties.desktop"

    desktop.step("open the containing folder while Properties stays open")
    general = desktop.until_frame(lambda shot: shot.crop(*title).max_difference(general_title) <= 2)
    feedback(445, 225, frame=general)
    at(445, 225)
    listed(root)

    with deadline("Opening the containing folder closed Properties"):
        desktop.key("Ctrl+Tab")
        trace(b"files-properties-frame tab=Permissions")

    close()

    desktop.step("show Checksums at the top for a file with no media")
    note = root / "notes.txt"
    note.write_text("Properties test")
    # Creating and writing the note can deliver separate changes in one frame.
    trace(b"files-update n=")
    show("Home", "Down")
    usage(note.stat().st_size, 1, 0)
    desktop.key("Ctrl+Tab", "Ctrl+Tab")
    plain = height(trace(b"files-properties-frame tab=Details"))
    assert plain == tall, f"Details resized the window from {tall} to {plain} px"
    frame = capture("details-plain", 2)
    left, top = properties_origin(frame)
    assert bytes.fromhex("212328") * 200 in frame.row(top + round(210 * 1.15))
    checksum(227, note, hashlib.sha256)
    checksum(271, note, hashlib.md5)
    close()
    note.unlink()
    trace(b"files-update n=")

    desktop.step("see combined size and counts for a folder and an image")
    show("Home", "Shift+Down")
    usage(4096 + image_size, 3, 2)
    desktop.step("skip the empty Details tab for a folder selection")
    desktop.key("Ctrl+Tab", "Ctrl+Tab")
    trace(b"files-properties-frame tab=Storage")
    close()
    desktop.key("Alt+Home")
    listed(desktop.home)
    renamed.unlink()
    shutil.rmtree(root / "entries")
    desktop.step("cycle Properties Storage across two sandbox filesystems")
    open_path(desktop, Path("/"), listed)
    show("Home", "Shift+Down")
    desktop.key("Ctrl+Shift+Tab")
    storage = capture("multiple filesystems", 2)
    left, top = properties_origin(storage)
    mount = (left + 174, top + round(413 * 1.15) - 9, 130, 18)
    feedback(475, 201, frame=storage)
    at(475, 201, frame=storage)

    with deadline("Next filesystem did not change the displayed mount point"):
        desktop.region(mount, lambda crop: crop.max_difference(storage.crop(*mount)) > 20)

    close()
    desktop.key("Alt+Home")
    listed(desktop.home)
