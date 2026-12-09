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
import hdr_cases, hdr_parity, hdr_cursor
import xwayland_cursor
import hdr_report
import hdr_sdr_match
import visuals
import wallpaper_default as wallpaper_default_cases
import windows as window_cases
import portal_cases
from screenshot import exercise_editor
from sharing import share_window
import files_cases
import files_compress as files_compress_cases
import files_pe_icon as files_pe_icon_cases
import files_scroll as files_scroll_steps
import files_scroll_feel
import files_shards
import file_chooser
import files_picker
import greeter_cases
import notification_cases
import notification_duplicate as duplicate_notify
import notification_expiry
import notification_tray
import panel_cases
import polkit_cases
from profile_case import terminal_profile
import profile_gpu
import profile_idle
import profile_motion
import profile_key
import profile_session
import shell_cases
import x11_login_cases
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


def files_appimage_icons(desktop):
    files_cases.files(desktop, files_shards.appimage_icons_shard)


def files_operations(desktop):
    files_cases.files(desktop, files_shards.operations_shard)


def files_compress(desktop):
    files_compress_cases.exercise(desktop)


def files_pe_icon(desktop):
    files_pe_icon_cases.exercise(desktop)


def files_restart(desktop):
    files_cases.files(desktop, files_shards.restart_shard)


def files_scroll(desktop):
    config = desktop.home / "files-scroll.conf"
    config.write_text("")
    files_scroll_steps.scroll_retained_rows(desktop, desktop.home / "scroll", config)
    files_scroll_feel.scroll_feel(desktop, desktop.home / "feel", config)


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


def notification_expiry_case(desktop):
    notification_expiry.expiry(desktop)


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
    x11_login_cases.x11_dialogs(desktop)


def terminal(desktop):
    with terminal_profile(desktop):
        apps.terminal(desktop)


def gpu_profile(desktop):
    profile_gpu.verify(desktop)


def idle_profile(desktop):
    profile_idle.verify(desktop)


def motion_profile(desktop):
    profile_motion.verify(desktop)


def key_profile(desktop):
    profile_key.verify(desktop)


def session_profile(desktop):
    profile_session.verify(desktop)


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


def wallpaper_default(desktop):
    wallpaper_default_cases.default_wallpaper(desktop)


def reload_config(desktop):
    visuals.reload_config(desktop)

    if (Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config.managed").is_symlink():
        config_reload.reload_managed_config(desktop)


def hdr_switch(desktop):
    hdr_cases.switch(desktop)


def hdr_parity_case(desktop):
    hdr_parity.parity(desktop)


def hdr_cursor_case(desktop):
    hdr_cursor.hdr_cursor(desktop)


def hdr_sdr_match_case(desktop):
    hdr_sdr_match.sdr_match(desktop)
    hdr_report.hdr_report(desktop)


def windows(desktop):
    window_cases.windows(desktop)


def xwayland_cursor_case(desktop):
    xwayland_cursor.xwayland_cursor(desktop)


CASES = {
    "greeter-login": greeter_login,
    "wallpaper": wallpaper,
    "wallpaper-default": wallpaper_default,
    "terminal": terminal,
    "profile-gpu": gpu_profile,
    "profile-idle": idle_profile,
    "profile-motion": motion_profile,
    "profile-key": key_profile,
    "profile-session": session_profile,
    "files-trash": files_trash,
    "files-viewer": files_viewer,
    "files-appimage-icons": files_appimage_icons,
    "files-ops": files_operations,
    "files-compress": files_compress,
    "files-pe-icon": files_pe_icon,
    "files-restart": files_restart,
    "files-scroll": files_scroll,
    "files-picker": native_picker,
    "file-chooser": public_file_chooser,
    "windows": windows,
    "xwayland-cursor": xwayland_cursor_case,
    "hdr-switch": hdr_switch,
    "hdr-sdr-match": hdr_sdr_match_case,
    "hdr-parity": hdr_parity_case,
    "hdr-cursor": hdr_cursor_case,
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
    "notification-expiry": notification_expiry_case,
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
