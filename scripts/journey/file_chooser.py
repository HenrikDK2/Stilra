"""Drive the installed Files backend through the public chooser."""

import os
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing

from apps import application
from directory_events import CLOSE_WRITE, MOVED_TO, DirectoryEvents
from files_drag_trash import click
from portal_cases import Bus
from session_io import log_lines
from visuals import deadline, first_map, wm_event

CHOOSER = "org.freedesktop.portal.FileChooser"
BACKEND = "org.freedesktop.impl.portal.desktop.files"
FILES = rb'app_id=Some\("files"\)'


def install(root, binaries, data):
    share = root / "share/xdg-desktop-portal/portals"
    (share / "files.portal").write_bytes((data / "files.portal").read_bytes())
    service = f"{BACKEND}.service"
    (root / "services" / service).write_text(
        (data / service).read_text().replace("@bindir@", str(binaries))
    )


def export_activation(env):
    values = {key: env[key] for key in ("WAYLAND_DISPLAY", "STILRA_SESSION")}
    subprocess.check_output(
        [
            "gdbus",
            "call",
            "--session",
            "--dest",
            "org.freedesktop.DBus",
            "--object-path",
            "/org/freedesktop/DBus",
            "--method",
            "org.freedesktop.DBus.UpdateActivationEnvironment",
            str(values),
        ],
        env=env,
    )


def listed(rows, path, count=None):
    expected = b'path="' + os.fsencode(path) + b'"'

    for row in rows:
        if row.startswith(b"files-listed ") and expected in row:
            if count is not None:
                assert f"n={count} ".encode() in row, row

            break

    for row in rows:
        if row.startswith(b"files-presented"):
            return


def steam_directory(desktop, folder, rows):
    desktop.step("activate Files through the public Steam library directory request")
    started = time.monotonic_ns()
    options = {
        "directory": ("b", True),
        "multiple": ("b", False),
        "modal": ("b", False),
        "current_folder": ("ay", os.fsencode(folder) + b"\0"),
    }

    def request():
        with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
            title = "Create or select new Steam library folder"
            return bus.request("OpenFile", "ssa{sv}", ("", title), options, CHOOSER)

    with ThreadPoolExecutor(max_workers=1) as pool:
        result = pool.submit(request)
        first_map(desktop, FILES, started)
        listed(rows, folder)
        desktop.key("Home", "Return")
        selected = folder / "Library"
        listed(rows, selected)
        frame = desktop.until_frame(lambda _: True)
        click(desktop, frame.width - 50, frame.height - 30)
        assert result.result()["uris"] == [selected.as_uri()]


def download(desktop, rows):
    desktop.step("save a real Firefox document through native Files")
    source = desktop.home / "web"
    source.mkdir()
    name = "portal-proof.svg"
    contents = (
        b'<svg xmlns="http://www.w3.org/2000/svg" width="100%" height="100%">'
        b'<rect width="100%" height="100%" fill="#25a041"/></svg>'
    )
    page = source / name
    page.write_bytes(contents)
    profile = source / "profile"
    profile.mkdir()
    (profile / "user.js").write_text(
        'user_pref("browser.aboutwelcome.enabled", false);\n'
        'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        'user_pref("security.sandbox.warn_unprivileged_namespaces", false);\n'
        'user_pref("browser.download.useDownloadDir", false);\n'
        'user_pref("browser.download.alwaysOpenPanel", false);\n'
        'user_pref("widget.use-xdg-desktop-portal.inhibit", 0);\n'
        'user_pref("widget.use-xdg-desktop-portal.file-picker", 1);\n'
    )
    arguments = ["firefox", "--offline", "--no-remote", "--profile", profile]
    arguments.append(page.as_uri())
    saved = desktop.home / name

    def open_save():
        started = time.monotonic_ns()
        desktop.key("Ctrl+s")
        first_map(desktop, FILES, started)
        desktop.key("Alt+Home")
        listed(rows, desktop.home)

        return started

    def wait_saved(events):
        assert any(
            entry == os.fsencode(name) and saved.exists() and saved.read_bytes() == contents
            for entry in events.names()
        )

    with application(desktop, arguments):
        desktop.until_frame(lambda frame: frame.pixel(405, 405) == (37, 160, 65))

        with DirectoryEvents(desktop.home, CLOSE_WRITE | MOVED_TO) as events:
            open_save()
            desktop.key("Return")
            wait_saved(events)

        saved.write_bytes(b"existing contents")
        started = open_save()
        desktop.key("Return", "Escape", "Escape")
        disconnected = rb'exe="[^"]*/(?:files|\.files-wrapped)" msg=client disconnected'
        wm_event(desktop, disconnected, started)
        assert saved.read_bytes() == b"existing contents"

        with DirectoryEvents(desktop.home, CLOSE_WRITE | MOVED_TO) as events:
            open_save()
            desktop.key("Return", "Tab", "Return")
            wait_saved(events)


def filtered_open(desktop, rows):
    desktop.step("return all eligible files through the public chooser")
    folder = desktop.home / "filters"
    folder.mkdir()

    for name in ("a.PNG", "b.txt", "c.bin"):
        (folder / name).touch()

    allowed = ("Images and text", [(0, "*.[pP][nN][gG]"), (1, "text/plain")])
    options = {
        "multiple": ("b", True),
        "current_folder": ("ay", os.fsencode(folder) + b"\0"),
        "filters": ("a(sa(us))", [allowed]),
        "current_filter": ("(sa(us))", allowed),
    }

    def request():
        with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
            return bus.request("OpenFile", "ssa{sv}", ("", "Select test files"), options, CHOOSER)

    started = time.monotonic_ns()

    with ThreadPoolExecutor(max_workers=1) as pool:
        result = pool.submit(request)
        first_map(desktop, FILES, started)
        listed(rows, folder, count=2)
        desktop.key("Ctrl+a", "Tab", "Tab", "Tab", "Return")
        selected = result.result()
        assert selected["uris"] == [(folder / name).as_uri() for name in ("a.PNG", "b.txt")]
        assert selected["current_filter"] == allowed


def multiple_directories(desktop, rows):
    desktop.step("return multiple selected directories through the public chooser")
    folder = desktop.home / "workspaces"
    names = ("Alpha", "Beta")

    for name in names:
        (folder / name).mkdir(parents=True)

    (folder / "ignored.txt").touch()
    options = {
        "multiple": ("b", True),
        "directory": ("b", True),
        "current_folder": ("ay", os.fsencode(folder) + b"\0"),
    }

    def request():
        with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
            return bus.request("OpenFile", "ssa{sv}", ("", "Select directories"), options, CHOOSER)

    started = time.monotonic_ns()

    with ThreadPoolExecutor(max_workers=1) as pool:
        result = pool.submit(request)
        first_map(desktop, FILES, started)
        listed(rows, folder, count=2)
        desktop.key("Ctrl+a", "Tab", "Tab", "Return")
        assert result.result()["uris"] == [(folder / name).as_uri() for name in names]


def exercise(desktop):
    root = desktop.home
    folder = root / "steam-destination"
    (folder / "Library").mkdir(parents=True)

    with ExitStack() as stack, deadline("public file chooser did not finish", seconds=18):
        rows = log_lines(root / "file-chooser-activation.log", stack)
        steam_directory(desktop, folder, rows)
        multiple_directories(desktop, rows)
        filtered_open(desktop, rows)
        download(desktop, rows)
