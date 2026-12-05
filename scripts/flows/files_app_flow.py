"""Browse real files through a standalone client on a private compositor."""

import os
import subprocess as sp
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from files_activation_flow import file_manager_call, files_activation
from flow_session import BIN, line, session
from panel_fixture import Pointer, broker

FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
CONFIG = f"panel = off\npanel {{\n    font = {FONT}\n}}\n"
SIZE = "1280x800"


@contextmanager
def files_session(
    *,
    size=SIZE,
    config=CONFIG,
    prepare=lambda _: None,
    wm_config="",
    app_env=None,
    home=None,
    session_bus=False,
    start_path=None,
):
    with session("--size", size, config=wm_config, env={"WM_BENCH_SIZE": size}) as display:
        home = home or display.path / "home"
        home.mkdir()
        prepare(home)
        config_path = display.path / "files-config"
        config_path.write_text(config)
        env = {
            "HOME": str(home),
            "XDG_CONFIG_HOME": str(display.path / "app-config"),
            "XDG_STATE_HOME": str(display.path / "app-state"),
            "XDG_DATA_HOME": str(display.path / "app-data"),
            "XDG_CACHE_HOME": str(display.path / "app-cache"),
            "WM_FILES_TRACE": "1",
            **(app_env or {}),
        }

        if session_bus:
            broker(display, display.env["DBUS_SESSION_BUS_ADDRESS"])

        command = [BIN / "files", "--config", config_path]

        if start_path is not None:
            command.append(start_path)

        app = display.process(
            command,
            env=env,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        )
        yield display, app, home, config_path


def files_navigate():
    def prepare(home):
        folder = home / "folder"
        folder.mkdir()
        (folder / "apple.txt").touch()
        (folder / "pear.txt").touch()
        (folder / ".hidden").touch()

    with files_session(prepare=prepare) as (display, app, home, _):
        line(app.stderr, rb"files-listed n=1\b")
        line(app.stderr, b"files-ready")
        display.send("Down", "Return")
        line(app.stderr, rb"files-listed n=2\b")
        display.send("p")
        line(app.stderr, rb"files-filter n=2\b")
        display.send("e")
        line(app.stderr, rb"files-filter n=1\b")
        display.send("Escape")
        line(app.stderr, rb"files-filter n=2\b")
        (home / "folder" / "new.txt").touch()
        line(app.stderr, rb"files-frame n=3\b")
        display.send("Ctrl+h")
        line(app.stderr, rb"files-frame n=4\b")
        display.send("Alt+Up")
        line(app.stderr, rb"files-listed n=1\b")
        display.send("Alt+Left")
        line(app.stderr, rb"files-listed n=4\b")


def files_theme_terminal():
    with files_session() as (display, app, home, config):
        line(app.stderr, b"files-ready")
        assert display.frame().pixel(280, 220) == (0x14, 0x16, 0x1C)
        report = home.parent / "terminal-cwd"
        os.mkfifo(report)
        command = f'{os.environ["SHELL"]} -c "pwd > {report}"'
        replacement = config.with_suffix(".new")
        replacement.write_text(
            CONFIG + f"files {{\n    theme = light\n    terminal = {command}\n}}\n"
            "theme {\n    popover = #493366\n}\n"
        )
        replacement.replace(config)
        line(app.stderr, b"invalid setting theme = light")
        line(app.stderr, b"files-config-reloaded")
        line(app.stderr, b"files-frame")
        line(app.stderr, b"files-presented")
        assert display.frame().pixel(280, 220) == (0x49, 0x33, 0x66)
        display.send("Ctrl+Alt+t")

        with report.open() as stream:
            assert stream.readline().strip() == str(home)


def files_path_sidebar():
    def prepare(home):
        marked = home / "marked"
        marked.mkdir()
        (marked / "saved.txt").touch()
        (marked / ".hidden").touch()
        bookmarks = home.parent / "app-config/gtk-3.0/bookmarks"
        bookmarks.parent.mkdir(parents=True)
        bookmarks.write_text(f"{marked.as_uri()} Saved Folder\n")

    with files_session(prepare=prepare) as (display, app, _home, _):
        line(app.stderr, b"files-ready")
        space = line(app.stderr, rb"files-free mount=/ free=[0-9]+")
        root = os.statvfs("/")
        assert 0 < int(space.split(b"free=")[1]) <= root.f_blocks * root.f_frsize
        display.send("Ctrl+l", "Ctrl+a", "m", "a", "r", "k", "e", "d", "Return")
        line(app.stderr, rb"files-listed n=1\b.*marked")
        display.send("F6", "Down", "Return")
        line(app.stderr, rb"files-listed n=1\b.*home")
        display.send("Down", "Down", "Return")
        line(app.stderr, rb"files-listed n=1\b.*marked")


def files_bookmark_drag():
    remote = "smb://server/share Remote bookmark"

    def prepare(home):
        (home / "added").mkdir()
        (home / "saved").mkdir()

    with files_session(prepare=prepare) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        bookmarks = home.parent / "app-config/gtk-3.0/bookmarks"
        added = (home / "added").as_uri()
        saved = f"{(home / 'saved').as_uri()} Saved"
        bookmarks.parent.mkdir(parents=True)
        bookmarks.write_text(f"{remote}\n{saved}\n")
        line(app.stderr, rb"files-bookmarks n=1\b")
        pointer = Pointer(display)

        def verify(*rows):
            line(app.stderr, b"files-bookmark-saved")
            assert bookmarks.read_text().splitlines() == [remote, *rows]

        pointer.drag((300, 103), (95, 155))
        verify(added, saved)
        line(app.stderr, rb"files-bookmarks n=2\b")
        pointer.drag((95, 168), (95, 210))
        verify(saved, added)
        line(app.stderr, rb"files-bookmarks n=2\b")
        display.send("Alt+Up")
        verify(added, saved)
        line(app.stderr, rb"files-bookmarks n=2\b")
        display.send("F2", "r", "Return")
        verify(f"{added} r", saved)
        display.send("code111")  # KEY_DELETE
        verify(saved)
        line(app.stderr, rb"files-bookmarks n=1\b")
        display.send("Ctrl+z")
        verify(f"{added} r", saved)
        line(app.stderr, rb"files-bookmarks n=2\b")

        replacement = bookmarks.with_suffix(".new")
        replacement.write_text(f"{(home / 'saved').as_uri()} External\n")
        replacement.replace(bookmarks)
        line(app.stderr, rb"files-bookmarks n=1\b")
        pointer.click((95, 168))
        line(app.stderr, rb"files-listed n=0\b.*saved")


def files_large_listing():
    def prepare(home):
        listing = home / "large"
        listing.mkdir()
        directory = os.open(listing, os.O_DIRECTORY)

        try:
            for index in range(10_000):
                os.close(os.open(f"item-{index:05}.txt", os.O_CREAT, 0o600, dir_fd=directory))
        finally:
            os.close(directory)

    # Keep bulk fixture creation off the shared disk. The app still lists
    # real entries and sees real directory-watch events.
    memory_dir = "/dev/shm" if os.access("/dev/shm", os.W_OK | os.X_OK) else None

    with (
        TemporaryDirectory(dir=memory_dir, prefix="wm-files-list-") as directory,
        files_session(prepare=prepare, home=Path(directory) / "home") as (display, app, home, _),
    ):
        line(app.stderr, b"files-ready")
        display.send("Down", "Return")
        line(app.stderr, rb"files-listed n=10000\b")
        line(app.stderr, b"files-presented")
        region = display.frame().crop(260, 100, 120, 110)
        assert len(set(region.data)) > 8
        # A read-only create emits one watched event. Closing a writable
        # descriptor can add a second update to the same paint.
        os.close(os.open(home / "large" / "new", os.O_CREAT | os.O_EXCL, 0o600))
        line(app.stderr, rb"files-update n=1\b")
        line(app.stderr, rb"files-frame n=10001\b")


def files_menu():
    def prepare(home):
        (home / "visible").touch()
        (home / ".hidden").touch()

    with files_session(prepare=prepare, app_env={"WAYLAND_DEBUG": "client"}) as (
        display,
        app,
        _,
        _,
    ):
        line(app.stderr, b"files-ready")
        Pointer(display).click((1180, 27))
        line(app.stderr, rb"<- xdg_popup@\d+\.configure,")
        line(app.stderr, rb"<- wl_keyboard@\d+\.enter,")
        display.send("Down", "Return")
        line(app.stderr, rb"files-frame n=2\b")


def named_flows():
    import files_thumbnail_flow as thumbnails

    return {
        "files-navigate": files_navigate,
        "files-theme-terminal": files_theme_terminal,
        "files-path-sidebar": files_path_sidebar,
        "files-bookmark-drag": files_bookmark_drag,
        "files-list-10k": files_large_listing,
        "files-menu": files_menu,
        "files-open-with": files_open_with,
        "files-properties": files_properties,
        "files-instance": files_instance,
        "files-activation": files_activation,
        "files-thumbnails": thumbnails.files_thumbnails,
        "files-legacy-thumbnails": thumbnails.files_legacy_thumbnails,
        "files-tiff-svg-thumbnails": thumbnails.files_tiff_svg_thumbnails,
    }


def files_open_with():
    def prepare(home):
        data = home.parent / "app-data"
        config = home.parent / "app-config"
        (data / "mime").mkdir(parents=True)
        (data / "applications").mkdir()
        config.mkdir()
        (home / "file one.s13").touch()
        (home / "file two.s14").touch()
        (data / "mime/globs2").write_text("90:text/x-s13:*.s13\n90:text/x-s14:*.s14\n")

        for app in ("Default", "Second"):
            (data / f"applications/{app}.desktop").write_text(
                f"[Desktop Entry]\nType=Application\nName={app}\n"
                f"Exec=/bin/echo {app} %f\nMimeType=text/x-s13;\n"
            )

        (config / "mimeapps.list").write_text(
            "[Default Applications]\ntext/x-s13=Absent.desktop;Default.desktop;\n"
            "[Removed Associations]\ntext/x-s13=Second.desktop;\n"
        )

    env = {
        "XDG_DATA_DIRS": "/nonexistent",
        "XDG_CONFIG_DIRS": "/nonexistent",
        "XDG_CURRENT_DESKTOP": "Fixture",
        "WAYLAND_DEBUG": "client",
    }

    with files_session(prepare=prepare, app_env=env) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "Return")
        expected = f"Default {home / 'file one.s13'}\n".encode()
        assert line(app.stdout, b"^Default ") == expected
        display.send("Down", "Return")
        line(app.stderr, rb"files-open-with mime=text/x-s14 handlers=0")
        line(app.stderr, rb"<- xdg_popup@\d+\.configure,")
        display.send("Return", "s", "Down", "Return", "Down", "Return")
        line(app.stderr, b"files-default-saved")
        expected = f"Second {home / 'file two.s14'}\n".encode()
        assert line(app.stdout, b"^Second ") == expected
        defaults = home.parent / "app-config/mimeapps.list"
        assert "text/x-s14=Second.desktop;" in defaults.read_text()


def files_properties():
    def prepare(home):
        folder = home / "folder" / "nested"
        folder.mkdir(parents=True)
        (home / "folder").chmod(0o750)
        (folder / "item").write_bytes(b"abc")

    with files_session(prepare=prepare) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "Alt+Return")
        line(app.stderr, b"files-properties bytes=3 files=1 folders=1 mode=750")
        (home / "folder/nested/item").write_bytes(b"abcdef")
        line(app.stderr, b"files-properties bytes=6 files=1 folders=1 mode=750")
        display.send("Escape")


def files_instance():
    def prepare(home):
        folder = home / "second window"
        folder.mkdir()
        (folder / ".hidden name").write_text("contents")
        (folder / "other").touch()

    with files_session(prepare=prepare, session_bus=True) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        folder = home / "second window"
        # A forwarding client needs the bus and an absolute path, even without Wayland.
        forwarded = display.process(
            [BIN / "files", str(folder)], env={"WAYLAND_DISPLAY": "missing"}
        )
        assert forwarded.wait() == 0
        line(app.stderr, rb"files-listed n=1\b.*second window")
        line(app.stderr, b"files-ready")

        def call(method, *uris):
            return file_manager_call(display, method, *uris)

        invalid = call("ShowItems", (folder / "other").as_uri(), "smb://server/file")
        assert invalid.returncode != 0 and b"Expected local file URIs" in invalid.stderr
        assert (
            call(
                "ShowItems", (folder / ".hidden name").as_uri(), (folder / "other").as_uri()
            ).returncode
            == 0
        )
        line(app.stderr, rb"files-revealed n=2\b")
        line(app.stderr, b"files-ready")
        assert call("ShowItemProperties", (folder / "other").as_uri()).returncode == 0
        line(app.stderr, rb"files-properties .*other.*File")

        # Closing one window must leave the same owner accepting requests.
        display.send("Ctrl+w")
        assert call("ShowFolders", home.as_uri()).returncode == 0
        line(app.stderr, rb"files-listed n=1\b.*home")
        line(app.stderr, b"files-ready")
