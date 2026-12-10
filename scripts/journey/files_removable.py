"""Drive sidebar and Flash actions through the private UDisks peer."""

import os
import subprocess
import sys
from pathlib import Path

from captures import capture
from files_drag_trash import click, open_path
from files_drive_layout import assert_drive_alignment
from files_feedback import check_disabled, discard_old_frames, hover_action, hover_and_cancel
from files_fixture import DISABLED_RGB
from files_sidebar import inspect_devices
from files_subtype_default import verify_subtype_default
from files_views import ACCENT, context_menu
from shell_cases import changed
from visuals import deadline

FLASH_ACCEPT = (1288, 714)
FLASH_BACK = (1156, 714)


def flash_accept_frame(desktop, fill, stage):
    x, y = FLASH_ACCEPT

    # Sample inside the trailing button, clear of its label. The lone Cancel
    # during eject sits there with the card fill, distinct from either choice state.
    with deadline(f"Flash {stage} button did not render"):
        return desktop.until_frame(lambda shot: shot.pixel(x + 30, y - 7) == fill)


def capture_flash_target(desktop, trace, peer, device):
    desktop.step("see Flash drive selection and cancel erase confirmation")
    away = (1110, 410)
    flash = FLASH_ACCEPT
    back = FLASH_BACK
    area = (1225, 696, 125, 36)
    drive = (1190, 542)
    hover_action(desktop, drive)
    x, y = drive
    desktop.pointer(f"move {x} {y}", "button left down", "button left up")
    enabled = flash_accept_frame(desktop, ACCENT, "drive selection")
    capture(enabled, "dialog-flash-pick")
    hover_and_cancel(desktop, flash, away, idle=enabled, leave=True)
    desktop.pointer(
        f"move {flash[0]} {flash[1]}",
        "button left down",
        "button left up",
        f"move {away[0]} {away[1]}",
    )
    trace(b"files-flash-confirm")
    confirmation = desktop.until_frame(lambda shot: bytes((255, 140, 144)) in shot.crop(*area).data)
    capture(confirmation, "dialog-flash-confirm")

    hover_and_cancel(desktop, back, away, idle=confirmation, leave=True)
    hover_and_cancel(desktop, flash, away, leave=True)

    desktop.pointer(f"move {back[0]} {back[1]}", "button left down", "button left up")
    flash_accept_frame(desktop, ACCENT, "return to drive selection")

    desktop.step("flash a private image and eject the sandbox drive")
    desktop.pointer(f"move {flash[0]} {flash[1]}", "button left down", "button left up")
    trace(b"files-flash-confirm")
    desktop.pointer("button left down", "button left up", f"move {away[0]} {away[1]}")

    with deadline("Private UDisks peer did not open the target"):
        assert peer.stdout.readline() == b"opened\n"

    with deadline("Flash progress dialog did not render"):
        active = desktop.until_frame(lambda shot: shot.pixel(1270, 706) == (49, 86, 119))

    hover_and_cancel(desktop, (1308, 714), away, idle=active, leave=True)
    peer.stdin.write(b"go\n")
    peer.stdin.flush()
    trace(b"files-flash-result Done")
    assert device.read_bytes()[:1024] == (desktop.home / "01-Images/installer.iso").read_bytes()

    result = flash_accept_frame(desktop, ACCENT, "completion")

    for point in (back, flash):
        hover_and_cancel(desktop, point, away, idle=result, leave=True)

    desktop.pointer(
        f"move {flash[0]} {flash[1]}",
        "button left down",
        "button left up",
        f"move {away[0]} {away[1]}",
    )
    trace(b"files-flash-ejected")
    ejected = flash_accept_frame(desktop, DISABLED_RGB, "ejected")
    check_disabled(desktop, flash, idle=ejected)
    desktop.pointer(f"move {back[0]} {back[1]}", "button left down", "button left up")


def capture_removable(desktop, row, images, listed, trace):
    verify_subtype_default(desktop, images, listed, trace)
    discard_old_frames(desktop)
    desktop.step("show a removable device in the sidebar")
    sidebar = (110, 75, 235, 440)
    dialog = (650, 310, 620, 420)
    baseline = desktop.until_frame(lambda _: True).crop(*sidebar)
    peer_script = Path(__file__).with_name("files_udisks_peer.py").resolve()
    device = desktop.home / ".journey-usb"
    device.write_bytes(bytes(4096))
    mount = Path("/tmp/files-journey-device")
    mount.mkdir()
    command = [sys.executable, peer_script, desktop.env["DBUS_SYSTEM_BUS_ADDRESS"], device, mount]
    env = desktop.env | {"PYTHONPATH": os.pathsep.join(sys.path)}

    with subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as peer:
        try:
            with deadline("Private UDisks peer did not acquire its bus name"):
                assert peer.stdout.readline() == b"ready\n"

            # Only the sandbox root and the private drive: host binds such as /nix/store stay out.
            rows = trace(b"files-devices rows=", b" managed=1").rstrip()
            assert rows == b"files-devices rows=2 managed=1", rows
            changed(desktop, sidebar, baseline)
            eject_x, controls_y = inspect_devices(desktop)
            assert_drive_alignment(desktop.until_frame(lambda _: True), (eject_x, controls_y))
            mount_row = (170, controls_y)
            unmount = (eject_x - round(24 * 1.15), controls_y)
            hover_action(desktop, mount_row)

            # The unmount button exists only once UDisks reports the mount point, which can land
            # after the navigation. Hovering earlier finds blank sidebar and a stale cursor.
            slot = (unmount[0] - 6, unmount[1] - 6, 12, 12)
            bare = desktop.until_frame(lambda _: True).crop(*slot)
            click(desktop, *mount_row)
            listed(mount)

            with deadline("Mounted drive did not show its unmount button"):
                desktop.until_frame(lambda shot: shot.crop(*slot).max_difference(bare) > 3)

            # Leave the drive row first: its hover tint matches the eject pill at the eject centre.
            desktop.pointer("move 1110 410")
            hover_action(desktop, (eject_x, controls_y))
            hover_action(desktop, unmount)
            click(desktop, *unmount)
            trace(b"files-device-complete drive=")
            open_path(desktop, images, listed)
            desktop.step("see the disabled Flash button before choosing a drive")
            underlying = desktop.until_frame(lambda _: True)
            before = underlying.crop(*dialog)
            x, y = FLASH_ACCEPT
            content_fill = underlying.pixel(x + 30, y - 7)

            def open_flash():
                context_menu(desktop, row, trace)
                desktop.key("End", "Return")
                image = b"files-flash-image bytes=1024"
                targets = b"files-flash-targets count=1"

                with deadline("Flash image and private drive did not become ready"):
                    pending = {image, targets}

                    while pending:
                        line = trace(b"files-flash-")
                        pending = {event for event in pending if event not in line}

                changed(desktop, dialog, before)

            open_flash()
            disabled = flash_accept_frame(desktop, DISABLED_RGB, "initial")
            check_disabled(desktop, FLASH_ACCEPT, idle=disabled)
            hover_and_cancel(desktop, FLASH_BACK, (1110, 410))
            click(desktop, *FLASH_BACK)
            flash_accept_frame(desktop, content_fill, "dismissed")
            open_flash()
            capture_flash_target(desktop, trace, peer, device)
            flash_accept_frame(desktop, content_fill, "closed after eject")
        finally:
            if peer.poll() is None:
                peer.terminate()

            peer.wait(timeout=10)
