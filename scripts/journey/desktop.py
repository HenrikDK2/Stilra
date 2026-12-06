"""User interactions shared by the headless and guest desktops."""

import os
import re
import struct
import subprocess
import sys
from contextlib import closing, contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "fixtures"))
from frame_pixels import Frame
from session_io import log_lines, recorded_frames
from directory_events import DELETE, MOVED_FROM, MOVED_TO, DirectoryEvents


import apps
import visuals
import windows as window_cases
from sharing import share_window


class Desktop:
    def __init__(self, env, stack, logs):
        self.step = logs.begin
        self.env = env
        self.stack = stack
        self.home = Path(env["HOME"])
        self.frames = Path(env["WM_TEST_ANIMATION_FRAMES"])
        self.log = Path(env["XDG_STATE_HOME"]) / "stilra/logs/wm.log"

    def run(self, *argv):
        return subprocess.run(argv, env=self.env, stdout=subprocess.PIPE, check=True).stdout

    def key(self, *keys):
        self.run("wm-bench", "key", *keys)

    def pointer(self, *commands):
        subprocess.run(
            ["wm-bench", "pointer"],
            input="\n".join(commands) + "\n",
            text=True,
            stdout=subprocess.PIPE,
            env=self.env,
            check=True,
        )

    def text(self, value):
        shifted = dict(zip('!@#$%^&*()_+{}:"<>?~|', "1234567890-=[];'.,/`\\", strict=True))
        keys = []

        for character in value:
            if character == " ":
                keys.append("space")
            elif character in shifted:
                keys.append("Shift+" + shifted[character])
            elif character.isupper():
                keys.append("Shift+" + character.lower())
            else:
                keys.append(character)

        self.key(*keys)

    def mapped(self, label):
        match = re.compile(label, re.I)

        for row in log_lines(self.log, self.stack):
            if b"msg=first map" in row and match.search(row):
                return

    @contextmanager
    def launch(self, argv, label):
        process = subprocess.Popen(argv, env=self.env)

        try:
            self.mapped(label)
            yield
        finally:
            process.terminate()
            process.wait(timeout=10)

    def until_frame(self, predicate):
        with closing(recorded_frames(self.frames)) as events:
            current = max(self.frames.glob("*.ppm"), default=None)

            if current:
                first = Frame.parse(current.read_bytes())

                if predicate(first):
                    return first

            return next(frame for frame in map(Frame.parse, events) if predicate(frame))

    def region(self, rect, predicate):
        return self.until_frame(lambda shot: predicate(shot.crop(*rect))).crop(*rect)

    def golden(self, rect, expected, tolerance=0):
        return self.region(rect, lambda crop: crop.max_difference(expected) <= tolerance)


def save_region(desktop):
    desktop.step("save screenshot")
    folder = desktop.home / "Pictures/Screenshots"
    folder.mkdir(parents=True, exist_ok=True)

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Print")
        desktop.mapped(b'namespace="screenshot"')
        desktop.pointer("drag left 230 230", "move 460 460", "button left up")
        desktop.key(*(["Tab"] * 8), "Return")
        desktop.pointer("drag left 270 270", "move 420 400", "button left up")
        desktop.key("Ctrl+s")
        png = folder / os.fsdecode(next(name for name in events.names() if name.endswith(b".png")))

    content = png.read_bytes()
    assert content[:8] == b"\x89PNG\r\n\x1a\n"
    assert struct.unpack_from(">II", content, 16) == (230, 230)
    assert png.stat().st_mode & 0o777 == 0o600

    return png


def screenshot_region(desktop):
    save_region(desktop).unlink()


def files_trash(desktop):
    png = save_region(desktop)
    folder = png.parent
    content = png.read_bytes()
    desktop.step("open Files from dock")
    desktop.pointer("move 50 135", "button left down", "button left up")
    desktop.mapped(rb'app_id=Some\("files"\)')
    desktop.step("navigate to Screenshots")
    desktop.key("Super+f", "Ctrl+l", "Ctrl+a")
    desktop.text(str(folder))
    desktop.key("Return", "Home")
    rect = (720, 430, 420, 350)
    desktop.step("inspect Files context menu")
    baseline = desktop.until_frame(lambda _: True).crop(*rect)
    desktop.pointer("move 800 500", "button right down", "button right up")
    desktop.region(rect, lambda crop: crop.max_difference(baseline) > 40)
    desktop.key("Escape")
    desktop.pointer("move 120 380")
    desktop.golden(rect, baseline, tolerance=2)
    desktop.step("move screenshot to Trash")

    with DirectoryEvents(folder, DELETE | MOVED_FROM) as events:
        desktop.key("Home", "code111")
        next(name for name in events.names() if name == os.fsencode(png.name))

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Ctrl+z")
        next(name for name in events.names() if name == os.fsencode(png.name))

    assert png.read_bytes() == content
    desktop.key("Ctrl+w")
    png.unlink()


def panel_dashboard(desktop):
    desktop.step("open calendar and dashboard")

    for binding in ("Super+n", "Super+s"):
        rect = (80, 90, 460, 420)
        original = desktop.until_frame(lambda _: True).crop(*rect)
        desktop.key(binding)
        desktop.region(rect, lambda area: area.max_difference(original) > 40)
        desktop.key("Escape")


def power_menu(desktop):
    desktop.step("open and cancel power menu")
    desktop.key("Super+Escape")
    desktop.mapped(b"osd")
    desktop.key("Escape")


def calibrate(desktop):
    desktop.step("adjust calibration then discard")

    with desktop.launch(["wm-calibrate"], b"calibrat"):
        desktop.key("Right", "Return", "Left", "Escape")


def webrtc_share(desktop):
    with desktop.launch(["foot"], rb'app_id=Some\("foot"\)'):
        share_window(desktop)


def greeter_login(desktop):
    activation = (desktop.home / "activation").read_text()
    assert activation.startswith("dbus-update-activation-environment")


def terminal(desktop):
    apps.terminal(desktop)


def browser(desktop):
    apps.browser(desktop)


def launcher(desktop):
    apps.launcher(desktop)


def application_logs(desktop):
    apps.application_logs(desktop)


def wallpaper(desktop):
    visuals.wallpaper(desktop)


def reload_config(desktop):
    visuals.reload_config(desktop)


def windows(desktop):
    window_cases.windows(desktop)


CASES = {
    "greeter-login": greeter_login,
    "wallpaper": wallpaper,
    "terminal": terminal,
    "files-trash": files_trash,
    "windows": windows,
    "firefox": browser,
    "screenshot-region": screenshot_region,
    "webrtc-share": webrtc_share,
    "panel-dashboard": panel_dashboard,
    "osd-power": power_menu,
    "launcher": launcher,
    "calibrate": calibrate,
    "logs": application_logs,
    "reload": reload_config,
}
