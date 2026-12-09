"""User interactions shared by the headless and guest desktops."""

import os
import re
import shutil
import struct
import subprocess
import sys
from contextlib import closing, contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "fixtures"))
from frame_pixels import Frame
from session_io import log_lines, recorded_frames
from directory_events import DELETE, MOVED_TO, DirectoryEvents


import apps
import captures
import config_reload
import hdr_cases
import visuals
import windows as window_cases
import portal_cases
from screenshot import exercise_editor
from sharing import share_window
import files_cases
import files_compress as files_compress_cases
import files_shards
import file_chooser
import files_picker
import greeter_cases
import notification_cases
import notification_duplicate as duplicate_notify
import notification_tray
import panel_cases
import polkit_cases
from profile_case import terminal_profile
import profile_gpu
import shell_cases
from input_devices import Fake


class Desktop:
    def __init__(self, env, stack, logs):
        self.step = logs.begin
        self.shot = None
        self.env = env
        self.stack = stack
        self.home = Path(env["HOME"])
        self.frames = Path(env["WM_TEST_ANIMATION_FRAMES"])
        self.log = Path(env["XDG_STATE_HOME"]) / "stilra/logs/wm.log"

    def run(self, *argv):
        return subprocess.run(argv, env=self.env, stdout=subprocess.PIPE, check=True).stdout

    def key(self, *keys):
        self.run("wm-bench", "key", *keys)

    def wait_for_socket_removal(self, name):
        runtime = Path(self.env["XDG_RUNTIME_DIR"])

        with DirectoryEvents(runtime, DELETE) as events:
            if (runtime / name).exists():
                with visuals.deadline(f"previous owner did not remove {name}"):
                    assert os.fsencode(name) in events.names()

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

    def until_frame(self, predicate, *, trigger=None, rect=None):
        """Check the latest frame, or watch from before a new interaction."""
        predicate = captures.watch(predicate, rect)

        with closing(recorded_frames(self.frames)) as events:
            if trigger is not None:
                trigger()
            elif current := max(self.frames.glob("*.ppm"), default=None):
                first = Frame.parse(current.read_bytes())

                if predicate(first):
                    return first

            return next(frame for frame in map(Frame.parse, events) if predicate(frame))

    def region(self, rect, predicate):
        return self.until_frame(lambda shot: predicate(shot.crop(*rect)), rect=rect).crop(*rect)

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
    exercise_editor(desktop)


def files_trash(desktop):
    files_cases.files(desktop, files_shards.sidebar_shard)


def files_viewer(desktop):
    files_cases.files(desktop, files_shards.viewer_shard)


def files_operations(desktop):
    files_cases.files(desktop, files_shards.operations_shard)


def files_compress(desktop):
    files_compress_cases.exercise(desktop)


def files_restart(desktop):
    files_cases.files(desktop, files_shards.restart_shard)


def native_picker(desktop):
    files_picker.files_picker(desktop)


def public_file_chooser(desktop):
    file_chooser.exercise(desktop)


def panel_dashboard(desktop):
    panel_cases.desktop_panel(desktop)


def panel_dock(desktop):
    panel_cases.panel_dock(desktop)


def notifications(desktop):
    if desktop.env.get("JOURNEY_NOTIFICATION_RENDERER") != "mako":
        notification_tray.entry_card(desktop)

    notification_cases.exercise(desktop)


def notification_duplicate(desktop):
    duplicate_notify.duplicate(desktop)


def notification_actions(desktop):
    notification_cases.actions_at_integer_scales(desktop)


def portal(desktop):
    desktop.step("check output power visibility on normal and sandbox sockets")
    wm = Path(shutil.which("wm", path=desktop.env["PATH"]))
    desktop.run(wm.parent / "examples/flow-client", "security-context")
    portal_cases.portal(desktop)


def power_menu(desktop):
    shell_cases.osd(desktop)


def logout(desktop, root, *, power_menu):
    if not power_menu:
        # The compositor can close the device as soon as the logout binding fires.
        with closing(Fake(root / "keyboard")) as keyboard:
            keyboard.send(
                2_000_000, (1, 125, 1), (1, 42, 1), (1, 18, 1), (1, 18, 0), (1, 42, 0), (1, 125, 0)
            )

        return

    with portal_cases.next_overlay(desktop, "osd-power") as mapped:
        menu = greeter_cases.child(desktop.stack, ["osd", "power"], desktop.env)
        mapped()

    desktop.key("Down", "Return", "Right", "Return")
    assert menu.wait(timeout=10 * visuals.TIMEOUT_SCALE) == 0


def calibrate(desktop):
    shell_cases.calibrate(desktop)


def lock(desktop):
    shell_cases.lock(desktop)


def polkit(desktop):
    polkit_cases.polkit(desktop)


def greeter_choices(desktop):
    desktop.step("exercise greeter choices without desktop portal services")

    with closing(portal_cases.Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        assert not bus.bus.NameHasOwner(portal_cases.DESKTOP)[0]

    assert not (desktop.home / "pipewire-0").exists()
    greeter_cases.greeter_choices(desktop)


def webrtc_share(desktop):
    with desktop.launch(["files"], rb'app_id=Some\("files"\)'):
        share_window(desktop)


def greeter_login(desktop):
    activation = (desktop.home / "activation").read_text().splitlines()
    assert activation[0].startswith("dbus-update-activation-environment --systemd ")
    assert activation[1:] == ["systemctl --user start stilra-session.target"], activation
    desktop.step("open an X11 dialog and check Xwayland startup diagnostics")
    dialog = "env GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none zenity --info"

    with visuals.deadline("the login wallpaper did not map"):
        shell_cases.wallpaper_pixel(desktop)

    with visuals.config_edit(
        desktop,
        lambda config: config.replace("terminal = alacritty", f"terminal = {dialog}"),
    ):
        with visuals.deadline("the X11 dialog did not map"):
            frame = desktop.until_frame(lambda _: True)
            center = (frame.width // 4, frame.height // 4, frame.width // 2, frame.height // 2)
            background = frame.crop(*center)
            desktop.until_frame(
                lambda frame: frame.crop(*center).max_difference(background) > 40,
                trigger=lambda: desktop.key("Super+Return"),
            )

        desktop.key("Escape")

    diagnostics = (desktop.home / "session.stderr").read_text(errors="replace")
    assert "the -nolock option can only be used by root" not in diagnostics, diagnostics[-4000:]

    with visuals.deadline("the shortcut X11 dialog did not close"):
        desktop.golden(center, background, tolerance=5)

    desktop.step("open an X11 dialog through private D-Bus activation")

    def activate():
        desktop.run(
            "dbus-send",
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.StartServiceByName",
            "string:org.stilra.JourneyX11",
            "uint32:0",
        )

    try:
        with visuals.deadline("the D-Bus activated X11 dialog did not map"):
            desktop.until_frame(
                lambda frame: frame.crop(*center).max_difference(background) > 40,
                trigger=activate,
            )
    except AssertionError as error:
        stderr = desktop.home / "x11-activation.stderr"
        raise AssertionError(error, stderr.read_text() if stderr.exists() else "") from error

    desktop.key("Escape")

    with visuals.deadline("the activated X11 dialog did not close"):
        desktop.golden(center, background, tolerance=5)

    desktop.step("open an X11 dialog through configured autostart")

    with visuals.config_edit(
        desktop, lambda config: config + f"\napp zenity {{\n start = {dialog}\n}}\n"
    ):
        with visuals.deadline("the autostart X11 dialog did not map"):
            desktop.until_frame(lambda frame: frame.crop(*center).max_difference(background) > 40)

        desktop.key("Escape")


def terminal(desktop):
    with terminal_profile(desktop):
        apps.terminal(desktop)


def gpu_profile(desktop):
    profile_gpu.verify(desktop)


def browser(desktop):
    apps.browser(desktop)


def dmabuf_rgba(desktop):
    apps.dmabuf_rgba(desktop)


def launcher(desktop):
    apps.launcher(desktop)


def application_logs(desktop):
    apps.application_logs(desktop)


def wallpaper(desktop):
    visuals.wallpaper(desktop)


def reload_config(desktop):
    visuals.reload_config(desktop)

    if (Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config.managed").is_symlink():
        config_reload.reload_managed_config(desktop)


def hdr_switch(desktop):
    hdr_cases.switch(desktop)


def windows(desktop):
    window_cases.windows(desktop)


CASES = {
    "greeter-login": greeter_login,
    "wallpaper": wallpaper,
    "terminal": terminal,
    "profile-gpu": gpu_profile,
    "files-trash": files_trash,
    "files-viewer": files_viewer,
    "files-ops": files_operations,
    "files-compress": files_compress,
    "files-restart": files_restart,
    "files-picker": native_picker,
    "file-chooser": public_file_chooser,
    "windows": windows,
    "hdr-switch": hdr_switch,
    "firefox": browser,
    "dmabuf-rgba": dmabuf_rgba,
    "screenshot-region": screenshot_region,
    "webrtc-share": webrtc_share,
    "portal": portal,
    "panel-dashboard": panel_dashboard,
    "panel-dock": panel_dock,
    "notifications": notifications,
    "notification-actions": notification_actions,
    "notification-duplicate": notification_duplicate,
    "notifications-mako": notifications,
    "osd-power": power_menu,
    "launcher": launcher,
    "calibrate": calibrate,
    "logs": application_logs,
    "reload": reload_config,
    "lock": lock,
    "polkit": polkit,
    "greeter-choices": greeter_choices,
}
