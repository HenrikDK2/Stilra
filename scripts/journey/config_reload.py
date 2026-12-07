"""Config reload through visible wallpaper changes."""

import pwd
import subprocess
import time
from contextlib import ExitStack, closing
from pathlib import Path

from frame_pixels import Frame
from greeter_cases import child, greeter
from session_io import recorded_frames
from visuals import BLUE, RED, deadline, desktop_color, first_map, ppm, wm_event


def prepare_login(stack, binaries, env, renderer, cases, shot):
    root = Path(env["HOME"])

    if "reload" in cases and shot is None:
        prepare(root, binaries, env)

    if "greeter-login" not in cases:
        return None

    if shot is None:
        greeter_wallpaper(root, env, renderer)

    return stack.enter_context((root / "session.stderr").open("wb"))


def greeter_wallpaper(root, env, renderer):
    assert Path("/etc/stilra/headless-fixtures").is_file()
    account = Path(pwd.getpwnam(env["USER"]).pw_dir)
    directory = account / ".config/stilra"
    directory.mkdir(parents=True)

    def show(name, config, color, channel):
        image = root / f"greeter-{name}.ppm"
        ppm(image, 16, 16, [color] * (16 * 16))
        config.write_text(f"wallpaper {{\n path = {image}\n}}\n")
        frames = root / f"greeter-{name}-frames"
        frames.mkdir()
        capture = env | {"WM_TEST_ANIMATION_FRAMES": str(frames)}

        with (
            ExitStack() as stack,
            deadline(f"greeter did not draw the {name} wallpaper"),
            closing(recorded_frames(frames)) as shots,
        ):
            greeter(stack, capture, renderer, child)

            for shot in shots:
                pixel = Frame.parse(shot).pixel(20, 20)

                if pixel[channel] > 100 and max(pixel) - min(pixel) > 80:
                    break

    legacy = directory / "config"
    show("legacy", legacy, (240, 16, 16), 0)
    legacy.unlink()
    source = root / "greeter-generation"
    (directory / "config.managed").symlink_to(source)
    show("managed", source, (16, 16, 240), 2)


def prepare(root, binaries, env):
    config = Path(env["XDG_CONFIG_HOME"]) / "stilra/config"
    managed = root / "managed-generation"
    initial = config.read_text().replace(" mode = fill", " mode = fill\n color = #be3024")
    initial += "launcher = foot -a managed-launcher\n"
    managed.write_text(initial)
    managed.chmod(0o444)
    config.with_name("config.managed").symlink_to(managed)
    baseline = subprocess.check_output([binaries / "wm", "--default-config"], env=env, text=True)
    repo = Path(__file__).resolve().parents[2]
    baseline += (repo / "packages/wm/wm-wallpaper/src/default.conf").read_text()
    config.with_name("config.embedded").write_text(baseline)
    config.write_text(baseline + "\nlauncher = lookapp\n")


def reload_managed_config(desktop):
    managed = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config.managed"
    desktop.step("show the managed wallpaper over the stale generated default")

    with deadline("managed wallpaper did not load"):
        desktop_color(desktop, BLUE)

    desktop.step("launch the managed command over the old generated Lookapp default")
    started = time.monotonic_ns()
    desktop.key("Super+Space")

    with deadline("managed launcher did not map"):
        first_map(desktop, rb'app_id=Some\("managed-launcher"\)', started)

    desktop.key("Alt+F4")

    def publish(source, target, color):
        started = time.monotonic_ns()
        source.replace(target)

        with deadline("managed config change did not reload"):
            wm_event(desktop, rb'result="ok" .*msg=configuration reload finished', started)
            desktop_color(desktop, color)

    desktop.step("reload a writable override beside the managed config")
    override = managed.with_name("override.tmp")
    override.write_text("wallpaper {\n mode = solid\n}\n")
    publish(override, managed.with_name("config.local"), RED)

    desktop.step("activate a new managed generation and keep the writable override")
    next_source = desktop.home / "managed-generation-next"
    next_source.write_text(managed.read_text().replace("#be3024", "#246c36"))
    next_source.chmod(0o444)
    next_link = managed.with_name("managed.tmp")
    next_link.symlink_to(next_source)
    publish(next_link, managed, (36, 108, 54))
