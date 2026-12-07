"""Screen sharing through the private desktop portal and PipeWire."""

import os
import re
import shutil
import subprocess
from contextlib import closing, contextmanager
from pathlib import Path

from directory_events import CREATE, DirectoryEvents
from layout_flow import FOCUS
from portal_cases import DESKTOP, SCRIPTS, Bus, prepare_app_entries, register_app, signals
from private_bus import private_bus
from share_real_portal import Cast
from sharing_picker import cancel_picker, many_windows, prompt, single_source
from visuals import deadline


# The private bus has no RTKit, and these cases need neither elevated
# scheduling priority nor document export through FUSE.
RTKIT = (
    r"RTKit error: org\.freedesktop\.DBus\.Error\.ServiceUnknown"
    r"|RTKit does not give us (?:MaxRealtimePriority, using 1"
    r"|MinNiceLevel, using 0|RTTimeUSecMax, using -1)"
)
MISSING_SERVICE = (
    r"GDBus\.Error:org\.freedesktop\.DBus\.Error\.ServiceUnknown: "
    r"The name {} was not provided by any \.service files"
)
DAEMON_WARNINGS = {
    "pipewire.log": re.compile(r"\[W\]\[[^\]]+\] mod\.rt\s+\| .*?\] (?:" + RTKIT + ")"),
    "wireplumber.log": re.compile(r"W \S+\s+mod\.rt .*?: (?:" + RTKIT + ")"),
    "xdg-desktop-portal.log": re.compile(
        r"\(.*?/xdg-desktop-portal:\d+\): xdg-desktop-portal-WARNING \*\*: \S+: (?:"
        r"Document portal fuse mount point unknown: "
        + MISSING_SERVICE.format(r"org\.freedesktop\.portal\.Documents")
        + r"|Failed to load RealtimeKit property: "
        + MISSING_SERVICE.format(r"org\.freedesktop\.RealtimeKit1")
        # Firefox requests suspend inhibition during saves. Headless wm only inhibits idle.
        + r"|A backend call failed: idle inhibition unavailable for these flags"
        + ")"
    ),
}


def prepare(root, env, *, files=None):
    prepare_app_entries(env["XDG_DATA_HOME"])
    share = root / "share"
    config = share / "xdg-desktop-portal"
    portals = config / "portals"
    portals.mkdir(parents=True)
    source = SCRIPTS.parent / "packages/wm/wm-portal/data"
    shutil.copy(source / "wm.portal", portals)
    shutil.copy(source / "wm-portals.conf", config)

    with (root / "config/stilra/config").open("a") as settings:
        settings.write(
            "\napp org.stilra.JourneyCapture {\n share-dmabuf = yes\n}\n"
            "app picker-* {\n floating = yes\n}\n"
        )

    services = root / "services"
    services.mkdir()
    permission_store = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-permission-store"
    name = "org.freedesktop.impl.portal.PermissionStore"
    (services / (name + ".service")).write_text(
        f"[D-BUS Service]\nName={name}\nExec={permission_store}\n"
    )

    if files:
        from file_chooser import install

        install(root, files, SCRIPTS.parent / "packages/file-manager/files/data")
        env["WM_FILES_TRACE"] = "1"

    env.update(
        XDG_DATA_DIRS=os.pathsep.join(
            (str(share), env.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share")
        ),
        PIPEWIRE_RUNTIME_DIR=str(root),
        XDG_CURRENT_DESKTOP="wm",
        XDG_SESSION_TYPE="wayland",
    )


def start_buses(stack, root, env, *, chooser=False):
    config = root / "bus.conf"
    config.write_text(
        f"<busconfig><type>session</type><listen>unix:path={root}/bus</listen>"
        f"<auth>EXTERNAL</auth><servicedir>{root}/services</servicedir>"
        '<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/>'
        '<allow own="*"/></policy></busconfig>'
    )

    for variable in ("DBUS_SESSION_BUS_ADDRESS", "DBUS_SYSTEM_BUS_ADDRESS"):
        address = env[variable]
        stderr = None

        if chooser and variable == "DBUS_SESSION_BUS_ADDRESS":
            stderr = stack.enter_context((root / "file-chooser-activation.log").open("wb"))

        ready = stack.enter_context(
            private_bus(root, address, config=config, env=env, stderr=stderr)
        )
        assert ready.startswith(address + ",")


def daemon(stack, env, child, argv):
    log = Path(env["XDG_STATE_HOME"]) / "stilra/logs" / (Path(argv[0]).name + ".log")

    with log.open("wb") as stderr:
        child(stack, argv, env, stderr=stderr)


def start_audio_video(stack, env, child, *, observe=lambda _: None):
    with DirectoryEvents(env["PIPEWIRE_RUNTIME_DIR"], CREATE) as events:
        observe("PipeWire exec")
        daemon(stack, env, child, ["pipewire"])
        assert b"pipewire-0" in events.names(timeout=10)

    observe("PipeWire socket ready")
    daemon(stack, env, child, ["wireplumber", "--profile", "policy"])
    observe("WirePlumber spawned")


def start_frontend(stack, env, child, *, activate=False, chooser=False):
    if activate:
        from portal_cases import activate_portal

        activate_portal(Path(env["HOME"]), env)

    if chooser:
        from file_chooser import export_activation

        export_activation(env)

    bus = Bus(env["DBUS_SESSION_BUS_ADDRESS"])
    stack.callback(bus.close)
    bus.wait_owner("org.freedesktop.impl.portal.desktop.wm")
    frontend = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-desktop-portal"
    daemon(stack, env, child, [frontend])
    bus.wait_owner(DESKTOP)


SESSION = "org.freedesktop.portal.Session"
MONITOR = 1
WINDOW = 2
CURSOR_EMBEDDED = 2
CURSOR_METADATA = 4
PERSISTENT = 2


def start_cast(desktop, cast, source, token):
    options = {
        "types": ("u", source),
        "cursor_mode": ("u", CURSOR_EMBEDDED if source == MONITOR else CURSOR_METADATA),
        "multiple": ("b", False),
        "persist_mode": ("u", PERSISTENT),
    }

    if token:
        options["restore_token"] = ("s", token)

    cast.bus.request("SelectSources", "oa{sv}", (cast.session,), options)

    if token:
        return cast.bus.request("Start", "osa{sv}", (cast.session, ""), {})

    with prompt(desktop, cast) as result:
        single_source(desktop, source)

        if desktop.shot:
            return

        return result.result()


@contextmanager
def consumer(desktop, cast, node, props, *, webrtc=True, frame_hash=False):
    fd = cast.remote()

    try:
        process = subprocess.Popen(
            [
                "share-consumer",
                *(["--hash"] if frame_hash else []),
                *(["--webrtc"] if webrtc else []),
                str(fd),
                str(props.get("pipewire-serial", ("u", node))[1]),
            ],
            pass_fds=(fd,),
            stdout=subprocess.PIPE,
            text=True,
            env=desktop.env,
        )
    finally:
        os.close(fd)

    try:
        yield process.stdout
    finally:
        process.terminate()
        process.wait(timeout=10)
        process.stdout.close()


def stream_format(lines):
    return parse_format(next(line for line in lines if line.startswith("format ")))


def parse_format(line):
    match = re.fullmatch(r"format (\d+)x(\d+) fmt=(BGRx|BGRA|RGBx|RGBA) modifier=(\S+)\n", line)
    assert match, line

    return (int(match[1]), int(match[2])), match[4]


def frame_value(lines, field, previous=None, *, size=None):
    line = None
    crop = re.compile(rf" crop=-?\d+,-?\d+,{size[0]},{size[1]} ") if size else None

    try:
        for line in lines:
            match = re.search(rf" {field}=([^ \n]+)", line)

            if (
                line.startswith("frame ")
                and match
                and match[1] != previous
                and (crop is None or crop.search(line))
            ):
                return match[1]
    except TimeoutError as error:
        last = line.rstrip() if line else None
        error.add_note(f"Expected PipeWire frame {field}, last consumer line {last!r}")
        raise

    raise AssertionError(f"PipeWire consumer exited waiting for {field}")


def redraw_files(desktop, lines):
    initial = frame_value(lines, "hash")
    desktop.key("Ctrl+l")
    changed = frame_value(lines, "hash", initial)
    desktop.key("Escape")

    return frame_value(lines, "hash", changed)


def exercise_window(desktop, lines, size):
    desktop.step("redraw the shared Files window")
    redraw_files(desktop, lines)

    desktop.step("resize the shared window and wait for its new PipeWire format")
    desktop.key("Super+f")

    with deadline("PipeWire kept the old size after window resize"):
        resized, modifier = stream_format(lines)

    assert resized[0] > size[0] and resized[1] > size[1], (size, resized)
    print(f"PipeWire resized to {resized[0]}x{resized[1]} modifier={modifier}", flush=True)

    try:
        frame_value(lines, "hash", size=resized)
    except TimeoutError as error:
        error.add_note(f"No PipeWire picture after negotiating {resized} modifier={modifier}")
        raise

    desktop.step("move the cursor over the shared window")
    desktop.pointer("move 650 350")
    before = tuple(map(int, frame_value(lines, "cursor").split(",")))
    desktop.pointer("move 770 420")
    after = tuple(map(int, frame_value(lines, "cursor", ",".join(map(str, before))).split(",")))
    assert all(
        abs(end - start - difference) <= 3
        for start, end, difference in zip(before, after, (120, 70), strict=True)
    ), (before, after)

    # Leaving fullscreen puts the focus outline outside the recording ring.
    edge = (820, 1078)

    with deadline("fullscreen share did not show the recording ring"):
        desktop.until_frame(lambda frame: frame.pixel(*edge) == (242, 85, 90))

    with deadline("leaving fullscreen did not restore the focused outline"):
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) == tuple(FOCUS),
            trigger=lambda: desktop.key("Super+f"),
        )


def stop_from_panel(desktop, cast):
    # The LIVE chip moves vertically as service indicators change.
    def live_row(frame):
        return next((y for y in range(430, 940) if is_rose(frame.pixel(41, y))), None)

    def stop_row(frame):
        return next((y for y in range(400, 960) if is_rose(frame.pixel(410, y))), None)

    def is_rose(rgb):
        red, green, blue = rgb

        return red > green + 35 and red > blue + 15

    with signals(cast.bus, SESSION, "Closed", cast.session) as closed:
        rail = desktop.until_frame(lambda frame: live_row(frame) is not None)
        y = live_row(rail) + 10
        desktop.pointer(f"move 41 {y}", "button left down", "button left up")
        popup = desktop.until_frame(lambda frame: stop_row(frame) is not None)
        y = stop_row(popup) + 5
        desktop.pointer(f"move 410 {y}", "button left down", "button left up")
        closed()


def share_window(desktop):
    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(bus)
        token = None

        for source, restore in ((WINDOW, False), (WINDOW, True), (MONITOR, False)):
            desktop.step("restore window share" if restore else f"pick source type {source}")
            cast = Cast(bus)

            try:
                started = start_cast(desktop, cast, source, token if restore else None)

                if source == WINDOW:
                    token = started["restore_token"]
                    assert token

                ((node, props),) = started["streams"]
                expected = props["size"][1]
                assert props["source_type"] == ("u", source), props

                # The first window offers LINEAR. The restored window and
                # monitor exercise modifierless MemFd consumers.
                webrtc = source == WINDOW and not restore

                with consumer(
                    desktop, cast, node, props, webrtc=webrtc, frame_hash=source == MONITOR
                ) as lines:
                    size, modifier = stream_format(lines)
                    print(f"PipeWire {size[0]}x{size[1]} modifier={modifier}", flush=True)
                    assert all(
                        abs(pixels - logical * 1.15) <= 5
                        for pixels, logical in zip(size, expected, strict=True)
                    ), (size, expected)
                    assert modifier in (("none", "0x0") if webrtc else ("none",)), modifier

                    if not restore and source == WINDOW:
                        if os.access("/dev/udmabuf", os.R_OK | os.W_OK):
                            assert modifier == "0x0", modifier
                        else:
                            print("SKIP DmaBuf fixation: sandbox lacks /dev/udmabuf", flush=True)

                    if source == WINDOW and not restore:
                        exercise_window(desktop, lines, size)
                    elif not restore:
                        desktop.step("redraw Files while sharing the monitor")
                        before = redraw_files(desktop, lines)
                        desktop.step("move the embedded cursor over the shared wallpaper")
                        desktop.pointer("move 1450 800")
                        first = frame_value(lines, "hash", before)
                        desktop.pointer("move 1600 850")
                        second = frame_value(lines, "hash", first)
                        desktop.pointer("move 1450 800")
                        assert frame_value(lines, "hash", second) == first
                    else:
                        frame_value(lines, "size", "0")

                    if restore:
                        desktop.step("stop the restored share from the panel across a clock tick")
                        stop_from_panel(desktop, cast)
                    elif source == MONITOR:
                        desktop.step("stop the monitor share with the global shortcut")

                        with signals(bus, SESSION, "Closed", cast.session) as closed:
                            desktop.key("Super+Shift+x")
                            closed()
            finally:
                cast.close()

        cancel_picker(desktop, bus)

        # A separate app starts with the default source tab.
        with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as picker_bus:
            register_app(picker_bus, "Picker")
            many_windows(desktop, picker_bus)
