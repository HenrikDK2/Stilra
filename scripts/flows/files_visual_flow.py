"""Check Files menu and icon rendering on a fractional-scale headless output."""

import re

from files_app_flow import CONFIG, files_session
from flow_session import line
from panel_fixture import Pointer


def presented_frame(app, display, surface):
    callback = re.search(
        rb"wl_callback@(\d+)", line(app.stderr, surface + rb"\.frame\(wl_callback@")
    )
    line(app.stderr, rb"<- wl_callback@" + callback[1] + rb"\.done")

    return display.frame()


def files_fractional_menu():
    def prepare(home):
        (home / "file.txt").touch()

    config = (
        CONFIG
        + """
files {
    translucent = yes
}
theme {
    popover = #493366
    glass = #252830
    accent = #1266aa
}
"""
    )
    env = {"WAYLAND_DEBUG": "client", "XDG_DATA_DIRS": "/nonexistent", "XDG_DATA_HOME": None}

    with files_session(
        prepare=prepare, config=config, wm_config="output {\n scale = 1.15\n}\n", app_env=env
    ) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        pointer = Pointer(display)
        before = display.frame()
        pointer.run("move 600 113", "button right down")
        binding = line(app.stderr, rb"xdg_wm_base@\d+\.get_xdg_surface\(")
        surface = re.search(rb"wl_surface@\d+", binding)[0]
        line(app.stderr, rb"<- xdg_popup@\d+\.configure,")
        pointer.run("button right up")
        opened = presented_frame(app, display, surface)
        card = (0x49, 0x33, 0x66)
        accent = (0x12, 0x66, 0xAA)
        assert opened.pixel(820, 127) == card, opened.pixel(820, 127)
        assert opened.pixel(595, 200) == before.pixel(595, 200)
        assert opened.pixel(604, 200) != before.pixel(604, 200)
        assert any(opened.pixel(x, y) != card for x in range(892, 911) for y in range(174, 193)), (
            "Open with chevron is missing"
        )
        pointer.move((800, 317))
        hovered = presented_frame(app, display, surface)
        assert hovered.pixel(800, 317) == accent
        assert hovered.pixel(800, 147) == card
        pointer.click((800, 317))
        line(app.stderr, rb"files-op-done kind=trash status=ok")
        assert not (home / "file.txt").exists()
        assert (home / ".local/share/Trash/files/file.txt").is_file()


def files_theme_icons():
    def prepare(home):
        theme = home / ".icons/Papirus-Dark"
        icons = theme / "48x48/places"
        icons.mkdir(parents=True)
        (theme / "index.theme").write_text(
            "[Icon Theme]\nName=Flow\nDirectories=48x48/places\n\n"
            "[48x48/places]\nSize=48\nType=Fixed\nContext=Places\n"
        )

        for name in ("user-home", "text-x-generic"):
            (icons / f"{name}.svg").write_text(
                '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">'
                '<rect width="48" height="48" fill="#ec15a1"/></svg>'
            )

        (home / "file.txt").touch()

    with files_session(
        prepare=prepare,
        wm_config="output {\n scale = 1.15\n}\n",
        app_env={"WAYLAND_DEBUG": "client"},
    ) as (
        display,
        app,
        _,
        _,
    ):
        binding = line(app.stderr, rb"xdg_wm_base@\d+\.get_xdg_surface\(")
        surface = re.search(rb"wl_surface@\d+", binding)[0]
        line(app.stderr, b"files-symbols-ready")
        frame = presented_frame(app, display, surface)
        color = bytes((0xEC, 0x15, 0xA1))
        assert color in frame.crop(0, 60, 75, 120).data, "Home theme icon is missing"
        assert color in frame.crop(260, 80, 120, 75).data, "File theme icon is missing"
