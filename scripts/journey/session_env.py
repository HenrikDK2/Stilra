"""Build the private headless session environment for one journey run."""

import os
import pwd
import shutil
import shlex
import subprocess
import sys
from pathlib import Path

import jeepney

from private_bus import private_bus


PANEL_CASES = {"panel-dashboard", "panel-dock"}

# Notification settings per case. The older cases hold popups open with timeout 0.
_STICKY = " sticky = always\n client-timeout = honor-exact\n"
NOTIFICATION_SETTINGS = {
    "notification-expiry": " timeout-low = 1500\n timeout-normal = 3000\n",
    "notifications": _STICKY,
    "notification-actions": _STICKY,
    "notification-duplicate": _STICKY,
}

EXACT_WALLPAPER_CASES = {
    "calibrate",
    "files-compress",
    "files-ops",
    "files-restart",
    "files-trash",
    "files-viewer",
    "greeter-login",
    "launcher",
    "lock",
    "osd-power",
    "panel-dashboard",
    "panel-dock",
    "notification-actions",
    "notification-expiry",
    "notifications",
    "notifications-mako",
    "polkit",
    "portal",
    "reload",
    "screenshot-region",
    "terminal",
    "wallpaper",
    "wallpaper-default",
    "windows",
}


def reject_foreign_activation(root, binaries, env):
    foreign = root / "kde"
    services = foreign / "services"
    services.mkdir(parents=True)
    name = "org.freedesktop.impl.portal.desktop.wm"
    source = Path(__file__).resolve().parents[2] / "packages/wm/wm-portal/data"
    service = name + ".service"
    (services / service).write_text(
        (source / service).read_text().replace("@bindir@", str(binaries.resolve()))
    )
    address = f"unix:path={foreign}/bus"
    config = foreign / "bus.conf"
    config.write_text(
        f"<busconfig><type>session</type><listen>{address}</listen>"
        f"<auth>EXTERNAL</auth><servicedir>{services}</servicedir>"
        '<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/>'
        '<allow own="*"/></policy></busconfig>'
    )

    state = foreign / "state"
    foreign_env = env | {
        "XDG_CURRENT_DESKTOP": "KDE",
        "XDG_STATE_HOME": str(state),
        "DBUS_SESSION_BUS_ADDRESS": address,
        "WM_TEST_TIME_SCALE": "20",
    }
    foreign_env.pop("STILRA_SESSION", None)
    bus = [
        "dbus-send",
        "--session",
        "--print-reply",
        "--dest=org.freedesktop.DBus",
        "/org/freedesktop/DBus",
    ]

    with private_bus(foreign, address, config=config, env=foreign_env):
        result = subprocess.run(
            [*bus, "org.freedesktop.DBus.StartServiceByName", f"string:{name}", "uint32:0"],
            env=foreign_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )
        owner = subprocess.check_output(
            [*bus, "org.freedesktop.DBus.NameHasOwner", f"string:{name}"], env=foreign_env
        )

    assert result.returncode != 0 and b"boolean false" in owner, (result, owner)
    assert not list(state.rglob("*")), f"Portal activation wrote Stilra state in {state}"


def assert_activation_lifecycle(root):
    calls = [row.split() for row in (root / "activation").read_text().splitlines()]
    imported = calls[0][2:]
    expected = {
        "SHELL",
        "PATH",
        "WAYLAND_DISPLAY",
        "XCURSOR_THEME",
        "STILRA_SESSION",
        "DISPLAY",
        "XAUTHORITY",
    }
    assert expected <= set(imported)
    assert calls == [
        ["dbus-update-activation-environment", "--systemd", *imported],
        ["systemctl", "--user", "start", "stilra-session.target"],
        ["systemctl", "--user", "stop", "stilra-session.target", "graphical-session.target"],
        ["dbus-update-activation-environment", *(key + "=" for key in imported)],
        ["systemctl", "--user", "unset-environment", *imported],
    ]


def prepare_x11_activation(root):
    helper = root / "x11-activation.py"
    helper.write_text(
        "import os, subprocess, sys\n"
        "from contextlib import closing\n"
        f"sys.path.insert(0, {str(Path(jeepney.__file__).resolve().parents[1])!r})\n"
        "from jeepney import DBusAddress, new_method_call\n"
        "from jeepney.io.blocking import open_dbus_connection\n"
        "with closing(open_dbus_connection()) as bus, open(os.environ['HOME'] + "
        "'/x11-activation.stderr', 'w') as stderr:\n"
        "    daemon = DBusAddress('/org/freedesktop/DBus', bus_name='org.freedesktop.DBus', "
        "interface='org.freedesktop.DBus')\n"
        "    bus.send_and_get_reply(new_method_call(daemon, 'RequestName', 'su', "
        "('org.stilra.JourneyX11', 0)))\n"
        "    subprocess.run(['zenity', '--info'], stderr=stderr, timeout=30, env=os.environ | "
        "{'GDK_BACKEND': 'x11', 'GSK_RENDERER': 'cairo', 'GTK_A11Y': 'none'})\n"
    )
    (root / "services/org.stilra.JourneyX11.service").write_text(
        f"[D-BUS Service]\nName=org.stilra.JourneyX11\nExec={sys.executable} {helper}\n"
    )


def worker_env(case):
    if case not in PANEL_CASES:
        return None

    # Match the NixOS default of Inter without the panel's default mono family.
    env = os.environ.copy()
    inter = Path(env["JOURNEY_FONTS"]) / "truetype/InterVariable.ttf"
    env["JOURNEY_FONTS"] = str(inter.resolve(strict=True).parent)
    env["XDG_DATA_DIRS"] = os.pathsep.join(
        directory
        for directory in env.get("XDG_DATA_DIRS", "").split(os.pathsep)
        if directory and not (Path(directory) / "fonts").is_dir()
    )

    return env


def use_packaged_wm(binaries, shims, env, package):
    # stilra-session starts its sibling wm. Keep the unwrapped session binary
    # so the private systemctl and activation shims still receive its calls.
    shutil.copy2(binaries / "stilra-session", shims / "stilra-session")
    (shims / "wm").symlink_to(Path(package) / "bin/wm")
    env["PATH"] = os.pathsep.join(
        entry for entry in env["PATH"].split(os.pathsep) if not (Path(entry) / "Xwayland").exists()
    )
    assert shutil.which("Xwayland", path=env["PATH"]) is None


def environment(
    root, binaries, renderer, *, scale="1.15", cases=(), lavapipe=False, demo_wallpaper=False
):
    env = {
        key: os.environ[key]
        for key in (
            "PATH",
            "LD_LIBRARY_PATH",
            "FONTCONFIG_FILE",
            "XDG_DATA_DIRS",
            "VK_DRIVER_FILES",
            "XCURSOR_PATH",
            "WM_TEST_KMS_DRAG_STALL_MS",
            "WM_PROFILE",
            "STILRA_PROFILE",
            "STILRA_PROFILE_SAMPLER",
        )
        if key in os.environ
    }

    # bwrap already isolates the case; Firefox's nested user-namespace sandbox dies there
    # ("writing /proc/self/uid_map: EPERM", every child SIGSEGV), leaving a black page.
    env["MOZ_ASSUME_USER_NS"] = "0"

    if PANEL_CASES.intersection(cases):
        env["WM_TEST_TIME_SCALE"] = os.environ.get("WM_TEST_TIME_SCALE", "8")
        env["WM_PANEL_MEASURE"] = "1"

    if "windows" in cases:
        env["STILRA_PROFILE_RING_MIB"] = "1"

    if "profile-session" in cases:
        env["STILRA_PROFILE"] = "1"

    if "profile-gpu" in cases:
        env.update(
            STILRA_PROFILE_GPU="1", WM_TEST_GPU_PROFILE="1", MESA_SHADER_CACHE_DISABLE="true"
        )
        # The heap sampler otherwise starts with the capture; the case checks heap call sites,
        # so sample from startup and densely enough for a short run.
        env.setdefault("STILRA_HEAP_SAMPLE_KIB", "16")

    user = pwd.getpwuid(os.getuid()).pw_name
    shims = root / "bin"
    shims.mkdir()
    proof = shims / "journeyproof"
    proof.write_text(
        '#!/bin/sh\nprintenv SHELL XCURSOR_THEME > "$HOME/terminal-env"\n'
        'printf "\\033[42m    hi    \\033[0m\\n"\n'
    )
    proof.chmod(0o700)

    source = Path(__file__).resolve().parents[2]

    if not shutil.which("stilra-profile", path=env["PATH"]):
        profiler = shims / "stilra-profile"
        profiler.write_text(
            "#!/bin/sh\n"
            f"export PYTHONPATH={shlex.quote(str(source / 'libs/support/profile'))}\n"
            "exec "
            + shlex.join([sys.executable, str(source / "packages/wm/stilra-profile/cli.py")])
            + ' "$@"\n'
        )
        profiler.chmod(0o700)

    for name in ("systemctl", "dbus-update-activation-environment"):
        path = shims / name
        delegate = ""

        if name == "dbus-update-activation-environment" and "greeter-login" in cases:
            binary = shutil.which(name, path=env["PATH"])
            delegate = f'[ "${{1:-}}" != --systemd ] || shift\nexec {shlex.quote(binary)} "$@"\n'

        path.write_text(
            "#!/bin/sh\n"
            'test "$DBUS_SESSION_BUS_ADDRESS" = "unix:path=$HOME/bus" || exit 75\n'
            'printf "%s %s\\n" "${0##*/}" "$*" >> "$HOME/activation"\n' + delegate
        )
        path.chmod(0o700)

    env.update(
        HOME=str(root),
        USER=user,
        LOGNAME=user,
        SHELL=pwd.getpwuid(os.getuid()).pw_shell,
        XDG_RUNTIME_DIR=str(root),
        XDG_CONFIG_HOME=str(root / "config"),
        XDG_STATE_HOME=str(root / "state"),
        XDG_CACHE_HOME=str(root / "cache"),
        XDG_DATA_HOME=str(root / "data"),
        DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={root}/system-bus",
        DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/bus",
        PULSE_SERVER=f"unix:{root}/pulse",
        PATH=f"{shims}:{binaries}:{env['PATH']}",
        GREETD_SOCK=str(root / "greetd"),
        STILRA_GREETER_USERS=user,
        WM_TEST_EVDEV=f"keyboard:journey:{root}/keyboard,touchpad:Journey Pad:{root}/touchpad",
        STILRA_SESSION_BACKEND="headless",
        STILRA_HEADLESS_RENDERER=renderer,
        WM_TEST_ANIMATIONS="off",
        MOZ_ENABLE_WAYLAND="1",
        GDK_BACKEND="wayland",
        WM_BENCH_SIZE="1920x1080",
        XDG_PICTURES_DIR=str(root / ("Pictures % #" if "portal" in cases else "Pictures")),
        QT_QPA_PLATFORM="wayland",
        WM_PANEL_BACKLIGHT_ROOT=str(root / "backlight"),
    )

    for name in ("systemctl", "dbus-update-activation-environment"):
        assert Path(shutil.which(name, path=env["PATH"])) == shims / name

    if runtime := os.environ.get("JOURNEY_FILES_RUNTIME"):
        env["JOURNEY_FILES_RUNTIME"] = runtime

    if "greeter-login" in cases and (package := os.environ.get("JOURNEY_COMPOSITOR")):
        use_packaged_wm(binaries, shims, env, package)

    config = root / "config/stilra/config"
    config.parent.mkdir(parents=True)
    image = source / "scripts/fixtures/demo-wallpaper.png"

    if not demo_wallpaper and EXACT_WALLPAPER_CASES.intersection(cases):
        image = root / "wallpapers/blue.ppm"
        image.parent.mkdir()
        image.write_bytes(b"P6\n2 1\n255\n" + bytes((34, 96, 142)) * 2)

    config.write_text(
        "terminal = alacritty\nfocus-indicator = always\nfocus-indicator-style = outline\n"
        f"output {{\n scale = {scale}\n}}\npanel {{\n dock = files\n}}\n"
        f"wallpaper {{\n path = {image}\n mode = fill\n interval = 1h\n}}\n"
    )

    if "notifications-mako" in cases:
        with config.open("a") as notification_config:
            notification_config.write("\nnotifications {\n backend = mako\n}\n")

        env["JOURNEY_NOTIFICATION_RENDERER"] = "mako"

    for case, settings in NOTIFICATION_SETTINGS.items():
        if case in cases:
            config.write_text(config.read_text() + f"\nnotifications {{\n{settings}}}\n")
            break

    if {"notifications", "notifications-mako"}.intersection(cases):
        env["PULSE_SERVER"] = f"unix:{root}/pulse-notifications"

    alacritty = config.parents[1] / "alacritty"
    alacritty.mkdir()
    (alacritty / "alacritty.toml").write_text("[window]\nopacity = 0.7\nblur = true\n")
    entries = root / "data/applications"
    entries.mkdir(parents=True)
    (entries / "journey-foot.desktop").write_text(
        "[Desktop Entry]\nType=Application\nName=Journey Foot\nExec=foot -a dock-launch-survivor\n"
    )
    shutil.copy(
        Path(__file__).resolve().parents[2] / "packages/file-manager/files/data/files.desktop",
        entries,
    )
    shutil.copy(
        Path(__file__).resolve().parents[2]
        / "packages/image-viewer/image-viewer/data/image-viewer.desktop",
        entries,
    )
    mesa = Path(os.environ["WM_APPS_MESA"])
    env["__EGL_VENDOR_LIBRARY_FILENAMES"] = str(mesa / "share/glvnd/egl_vendor.d/50_mesa.json")
    env["LIBGL_DRIVERS_PATH"] = str(mesa / "lib/dri")
    nodes = [] if lavapipe else sorted(Path("/dev/dri").glob("renderD[0-9]*"))
    node = str(nodes[0]) if nodes else "0"
    env["WM_VK_RENDER_NODE"] = node
    drivers = mesa / "share/vulkan/icd.d"
    env["VK_DRIVER_FILES"] = ":".join(
        map(str, sorted(drivers.glob("*.json" if nodes else "lvp_icd*.json")))
    )

    if not nodes:
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"

    print(f"{renderer} render node {node}", flush=True)
    os.mkfifo(root / "keyboard")
    os.mkfifo(root / "touchpad")

    return env
