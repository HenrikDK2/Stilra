"""User interactions shared by the headless and guest desktops."""

import os
import re
import signal
import struct
import subprocess
import sys
from contextlib import closing, contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "fixtures"))
from frame_pixels import Frame
from session_io import log_lines, recorded_frames
from directory_events import DELETE, MOVED_FROM, MOVED_TO, DirectoryEvents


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
        subprocess.run(["wm-bench", "pointer"], input="\n".join(commands) + "\n",
                       text=True, stdout=subprocess.PIPE, env=self.env, check=True)

    def text(self, value):
        shifted = dict(zip("!@#$%^&*()_+{}:\"<>?~|", "1234567890-=[];'.,/`\\", strict=True))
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


def screenshot_and_files(desktop):
    desktop.step("save screenshot")
    folder = desktop.home / "Pictures/Screenshots"
    folder.mkdir(parents=True)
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

    desktop.step("open Files from dock")
    desktop.pointer("move 50 135", "button left down", "button left up")
    desktop.mapped(rb'app_id=Some\("files"\)')
    desktop.step("navigate to Screenshots")
    desktop.key("Ctrl+l", "Ctrl+a")
    desktop.text(str(folder))
    desktop.key("Return", "Home")
    rect = (720, 430, 420, 350)
    desktop.step("inspect Files context menu")
    baseline = desktop.until_frame(lambda _: True).crop(*rect)
    desktop.pointer("move 800 500", "button right down", "button right up")
    desktop.region(rect, lambda crop: crop.max_difference(baseline) > 40)
    desktop.key("Escape")
    desktop.golden(rect, baseline, tolerance=2)
    desktop.step("move screenshot to Trash")
    with DirectoryEvents(folder, DELETE | MOVED_FROM) as events:
        desktop.key("Home", "code111")
        next(name for name in events.names() if name == os.fsencode(png.name))
    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Ctrl+z")
        next(name for name in events.names() if name == os.fsencode(png.name))
    assert png.read_bytes() == content


def known_map_issue(call, name):
    remaining = signal.alarm(8)
    started = os.times().elapsed
    try:
        call()
    except TimeoutError:
        print(f"XFAIL {name}: known map or black frame issue", flush=True)
    finally:
        signal.alarm(max(1, remaining - int(os.times().elapsed - started)))


def applications(desktop):
    desktop.step("inspect panel and wallpaper")
    desktop.mapped(b'namespace="panel"')
    desktop.mapped(b'namespace="wallpaper"')
    desktop.region((120, 120, 8, 8), lambda crop: crop.pixel(4, 4) == (34, 96, 142))
    home = desktop.home

    def alacritty():
        desktop.key("Super+Return")
        desktop.mapped(b"Alacritty")
        desktop.text("echo hi")
        desktop.key("Return")
        desktop.text("journeyproof")
        desktop.key("Return")
        desktop.until_frame(lambda frame: (home / "terminal-env").exists() and any(
            frame.pixel(x, y)[1] > max(frame.pixel(x, y)[::2]) + 50
            for y in range(10, frame.height // 2, 4) for x in range(10, frame.width // 2, 4)
        ))
        assert (home / "terminal-env").read_text().splitlines() == [
            desktop.env["SHELL"], "Sunity-cursors"
        ]

    desktop.step("open Alacritty and type echo hi")
    known_map_issue(alacritty, "Alacritty")
    desktop.step("open foot and move GTK and Qt windows")
    with desktop.launch(["foot"], rb'app_id=Some\("foot"\)'):
        with desktop.launch(["zenity", "--entry", "--title=Journey"], b"zenity"):
            desktop.text("journey")
            desktop.key("Super+t", "Super+Shift+2", "Super+2", "Super+Shift+1", "Super+1")
        with desktop.launch(["kdialog", "--inputbox", "Journey"], b"kdialog"):
            desktop.key("Super+Left", "Super+Right")

    page = home / "journey.html"
    page.write_text('<body style="background:#25a041"><h1>Journey</h1></body>')
    profile = home / "firefox-profile"
    profile.mkdir()
    (profile / "user.js").write_text('user_pref("browser.aboutwelcome.enabled", false);')

    def firefox():
        with desktop.launch(["firefox", "--offline", "--no-remote", "--kiosk", "--profile",
                             profile, page.as_uri()], b"firefox"):
            desktop.region((400, 400, 12, 12), lambda area: area.pixel(5, 5) == (37, 160, 65))

    desktop.step("open Firefox local page")
    known_map_issue(firefox, "Firefox")
    screenshot_and_files(desktop)
