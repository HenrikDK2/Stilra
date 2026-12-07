"""Drive capture states with the host journey's apps, input and service peers."""

from contextlib import closing

from dock_previews import dock_previews
from files_cases import ROW
from files_drag_trash import click, seed_trash
from files_fixture import fixture_png
from files_launch import file_window
from files_properties import ACCENT, open_properties
from files_views import context_menu
from panel_cases import open_dock_menu, open_drawer
from panel_tray import tray
from polkit_cases import polkit
from screenshot import drag, editor
from sharing import MONITOR, Bus, Cast, register_app, start_cast
from shell_cases import lock, osd


def panel(desktop):
    shot = desktop.shot

    if shot.state == "tray-menu":
        return tray(desktop)

    if shot.state == "dock-preview":
        return dock_previews(desktop)

    before = desktop.until_frame(lambda _: True)

    if shot.state == "rail":
        return shot.save(before, (0, 0, 84, 1080))

    if shot.state == "drawer":
        frame = shot.changed(desktop, before, (120, 650, 310, 380), lambda: open_drawer(desktop))
        return shot.save(frame, (0, 490, 490, 590))

    frame = shot.changed(desktop, before, (100, 140, 180, 90), lambda: open_dock_menu(desktop))
    shot.save(frame, (0, 80, 410, 260))


def files(desktop):
    shot = desktop.shot
    folder = desktop.home / "Pictures"
    folder.mkdir(exist_ok=True)
    (folder / "Albums").mkdir()
    (folder / "Landscape.png").write_bytes(fixture_png((125, 135, 125)))
    (folder / "Notes.txt").write_text("Notes")
    env = desktop.env | {"WM_FILES_TRACE": "1"}
    config = None
    ready = [b"files-symbols-ready"]

    if shot.state == "grid":
        config = desktop.home / "files-grid.conf"
        config.write_text("files {\n view = grid\n}\n")
        ready.append(b"files-tile-symbols-ready")

    if shot.state == "trash":
        (folder, _) = seed_trash(env)

    with file_window(desktop, folder, env, config, ready=ready) as (_, trace, _):
        trace(b"files-presented")

        if shot.state == "context-menu":
            x, y = map(shot.px, ROW)
            frame = context_menu(desktop, (x, y), trace)
            return shot.save(frame, (ROW[0] - 25, ROW[1] - 25, 490, 630))

        if shot.state.startswith("properties-"):
            return properties(desktop, trace)

        shot.save(desktop.until_frame(lambda _: True), (82, 0, 1838, 1080), left_aligned=True)


def properties(desktop, trace):
    shot = desktop.shot
    tabs = ("General", "Permissions", "Details", "Storage")
    tab = tabs.index(shot.state.removeprefix("properties-").capitalize())
    open_properties(desktop, "Home", "Down")

    if tab:
        desktop.key(*(["Ctrl+Tab"] * tab))

    trace(f"files-properties-frame tab={tabs[tab]}".encode())
    # The active tab draws a continuous accent underline under its label.
    area = shot.rect((729 + 129 * tab, 327, 76, 80))
    frame = desktop.until_frame(lambda frame: ACCENT * shot.px(58) in frame.crop(*area).data)
    shot.save(frame, (638, 144, 730, 810))


def screenshot(desktop):
    shot = desktop.shot

    def press(x, y):
        click(desktop, shot.px(x), shot.px(y))

    with editor(desktop):
        before = desktop.until_frame(lambda _: True)
        frame = shot.changed(
            desktop,
            before,
            (682, 600, 16, 280),
            lambda: drag(desktop, *map(shot.px, (690, 600, 1225, 880))),
        )

        if shot.state == "options":
            frame = shot.changed(desktop, frame, (980, 878, 119, 108), lambda: press(969, 1022))
        elif shot.state == "editor":
            frame = shot.changed(desktop, frame, (604, 1010, 28, 24), lambda: press(1064, 1022))

        shot.save(frame, (530, 535, 860, 545))

        if shot.state == "options":
            desktop.key("Escape")

        desktop.key("Escape")


def screenshare(desktop):
    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(bus)
        cast = Cast(bus)

        try:
            start_cast(desktop, cast, MONITOR, None)
        finally:
            cast.close()


DRIVERS = {
    "panel": panel,
    "files": files,
    "screenshot": screenshot,
    "screenshare": screenshare,
    "polkit": polkit,
    "nm-secret": polkit,
    "lock": lock,
    "osd": osd,
}
