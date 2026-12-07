"""Build and capture a current UI state through the private host journey."""

import argparse
import os
import shlex
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack, closing
from decimal import Decimal, InvalidOperation
from pathlib import Path


TRAY_SECTIONS = {
    "wifi": (22, 224),
    "ethernet": (50, 224),
    "vpn": (22, 196),
    "bluetooth": (50, 196),
    "brightness": (50, 168),
    "notifications": (22, 140),
    "battery": (50, 140),
    "media": (43, 112),
}

SURFACES = {
    "seek": ("query", "results", "selection", "arithmetic", "dismissed"),
    "panel": (
        "rail",
        "drawer",
        "drawer-sound",
        "drawer-sound-applications",
        "drawer-wifi",
        "drawer-ethernet",
        "drawer-vpn",
        "drawer-bluetooth",
        "drawer-notifications",
        "dock-menu",
        "tray-menu",
        "dock-preview",
        "sound",
        "sound-details",
        "sound-usb-input",
        "sound-applications",
        "sound-no-applications",
        "sound-name",
        "sound-motion",
        "media-name",
        "wifi-switched",
        "ethernet-switched",
        "vpn-switched",
        "bluetooth-switched",
        "notifications-switched",
        "brightness-half",
        "brightness-full",
        "brightness-min",
        "battery-charging",
        "battery-full-charge",
        "battery-plugged",
        "battery-estimate-unavailable",
        "battery-charging-closed",
        "battery-plugged-closed",
        *TRAY_SECTIONS,
    ),
    "files": (
        "grid",
        "list",
        "properties-general",
        "properties-permissions",
        "properties-details",
        "properties-storage",
        "context-menu",
        "trash",
    ),
    "screenshot": ("selection", "options", "editor"),
    "screenshare": ("picker", "live", "live-name", "live-permissions"),
    "polkit": ("prompt",),
    "nm-secret": ("prompt",),
    "greeter": ("sign-in",),
    "lock": ("prompt",),
    "osd": ("volume",),
}


def output_scale(value):
    try:
        scale = Decimal(value)

        if scale.is_finite() and Decimal("0.5") <= scale <= 4:
            units = scale * 120

            if abs(units - round(units)) < Decimal("0.000001"):
                return format(scale.normalize(), "f")
    except InvalidOperation:
        pass

    raise argparse.ArgumentTypeError("scale must be a multiple of 1/120 from 0.5 to 4")


class Shot:
    def __init__(self, surface, state, scale, output, *, full=False):
        self.surface = surface
        self.state = state
        self.scale = scale
        self.output = output
        self.full = full
        self.ratio = float(scale) / 1.15
        self.size = f"{self.px(1920)}x{self.px(1080)}"

    def px(self, pixels):
        return round(pixels * self.ratio)

    def rect(self, bounds):
        x, y, width, height = bounds
        left, top = self.px(x), self.px(y)

        return left, top, self.px(x + width) - left, self.px(y + height) - top

    def changed(self, desktop, baseline, bounds, trigger=None):
        area = self.rect(bounds)
        before = baseline.crop(*area)

        return desktop.until_frame(
            lambda frame: frame.crop(*area).max_difference(before) > 24, trigger=trigger
        )

    def capture(self, desktop):
        from shot_surfaces import DRIVERS
        from visuals import deadline

        desktop.shot = self
        desktop.step(f"capture {self.surface} {self.state}")

        with deadline(f"capture {self.surface} {self.state}: timed out", seconds=8):
            desktop.mapped(rb'namespace="wallpaper"')
            # The map log precedes composition. Wait until two exposed points
            # differ so a shot cannot pick the solid startup frame.
            desktop.until_frame(
                lambda frame: (
                    frame.pixel(self.px(156), self.px(450))
                    != frame.pixel(self.px(1750), self.px(1020))
                )
            )
            DRIVERS[self.surface](desktop)

    def environment(self, root, binaries, renderer, cases):
        from session_env import environment
        from shot_surfaces import panel_environment

        env = environment(
            root, binaries, renderer, scale=self.scale, cases=cases, demo_wallpaper=True
        )
        env.update(STILRA_HEADLESS_SIZE=self.size, WM_BENCH_SIZE=self.size)

        if self.surface == "panel":
            panel_environment(env, self.state)

        return env

    def greeter(self, root, stack, env, renderer, frames):
        import socket

        from desktop import Frame, recorded_frames
        from greeter_cases import child, greeter

        server = stack.enter_context(socket.socket(socket.AF_UNIX))
        server.bind(env["GREETD_SOCK"])
        server.listen(1)
        size = f"{self.px(920)}x{self.px(690)}"

        with closing(recorded_frames(frames)) as recorded:
            greeter(
                stack,
                env
                | {
                    "WM_TEST_ANIMATION_FRAMES": str(frames),
                    "WM_TEST_GREETER_SCALE_120": str(round(Decimal(self.scale) * 120)),
                },
                renderer,
                child,
                size=size,
            )

            for frame in map(Frame.parse, recorded):
                # The compositor can record a blank frame before the greeter maps.
                width, height = frame.width // 3, frame.height // 3

                if (
                    max(frame.crop(width, height, width, height).data) > 160
                    and max(frame.pixel(frame.width - 8, frame.height - 8)) > 8
                ):
                    return frame

    def save(self, frame, bounds=None, *, physical=False, left_aligned=False):
        from frame_pixels import rgb_png

        if self.full or bounds is None:
            bounds = (0, 0, frame.width, frame.height)
        elif not physical:
            bounds = self.rect(bounds)

        x, y, width, height = bounds

        if not self.full and width > 1000:
            if not left_aligned:
                x += (width - 1000) // 2

            width = 1000

        crop = frame.crop(x, y, width, height)
        rows = (crop.row(row) for row in range(height))
        (self.output / "crop.png").write_bytes(rgb_png(width, height, rows))


def worker(binaries, surface, state, renderer, scale, output, framing):
    from host import run, timeout

    shot = Shot(surface, state, scale, Path(output), full=framing == "full")
    cases = {"panel": ["panel-dashboard"], "screenshare": ["webrtc-share"]}
    signal.signal(signal.SIGALRM, timeout)

    with tempfile.TemporaryDirectory(prefix="stilra-shot-") as home:
        signal.alarm(90)
        root, binaries = Path(home), Path(binaries)

        if surface == "greeter":
            env = shot.environment(root, binaries, renderer, [])
            frames = root / "frames"
            frames.mkdir()

            with ExitStack() as stack:
                shot.save(shot.greeter(root, stack, env, renderer, frames))
        else:
            run(root, binaries, renderer, cases.get(surface, []), shot=shot)

        signal.alarm(0)


def capture(binaries, surface, state, renderer, scale, output, *, full):
    output.mkdir()

    with tempfile.TemporaryFile() as logs:
        result = subprocess.run(
            [
                "scripts/dev/sandbox",
                sys.executable,
                str(Path(__file__).resolve()),
                binaries,
                "--worker",
                surface,
                state,
                renderer,
                scale,
                output,
                "full" if full else "crop",
            ],
            stdout=logs,
            stderr=subprocess.STDOUT,
        )

        if result.returncode:
            logs.seek(max(0, logs.tell() - 24_000))
            print(f"capture at output scale {scale} failed", file=sys.stderr)
            print(logs.read().decode(errors="replace").strip(), file=sys.stderr)
            sys.exit(result.returncode)


def main(binaries, argv):
    parser = argparse.ArgumentParser(prog="just shot")
    parser.add_argument("surface", nargs="?", choices=SURFACES)
    parser.add_argument("--state")
    parser.add_argument("--renderer", choices=("software", "vulkan"), default="software")
    parser.add_argument("--scale", type=output_scale, help="native output scale (default: 1 and 2)")
    parser.add_argument("--list", action="store_true", help="list surfaces and states")
    parser.add_argument("--full", action="store_true", help="capture the entire output")
    args = parser.parse_args(argv)

    if args.list:
        for surface, states in SURFACES.items():
            print(f"{surface}: {', '.join(states)}")

        return

    if args.surface is None:
        parser.error("choose a surface or use --list")

    states = SURFACES[args.surface]
    state = args.state or states[0]

    if state not in states:
        parser.error(f"{args.surface} states: {', '.join(states)}")

    started = time.monotonic()
    binaries = Path(binaries).resolve()
    destination = Path("/tmp/stilra-shot")
    destination.mkdir(mode=0o700, exist_ok=True)

    if destination.is_symlink() or destination.stat().st_uid != os.getuid():
        parser.error(f"{destination} must be a directory owned by the current user")

    subprocess.run(
        ["cargo", "flow-build", "--quiet", "--locked", "--workspace", "--bins"], check=True
    )
    subprocess.run(
        [
            "cargo",
            "flow-build",
            "--quiet",
            "--locked",
            "-p",
            "panel",
            "--example",
            "panel-fixtures",
        ],
        check=True,
    )

    if args.surface == "screenshare" and state == "live":
        flags = subprocess.check_output(
            ["pkg-config", "--cflags", "--libs", "libpipewire-0.3"], text=True
        )
        subprocess.run(
            [
                "cc",
                "scripts/bench/share_real_consumer.c",
                "-o",
                binaries / "share-consumer",
                *shlex.split(flags),
            ],
            check=True,
        )

    stem = f"{args.surface}-{state}"

    if args.full:
        stem += "-full"

    scales = (args.scale,) if args.scale else ("1", "2")

    with tempfile.TemporaryDirectory(prefix="shot-", dir=binaries.parent) as output:
        output = Path(output)

        for scale in scales:
            capture(
                binaries, args.surface, state, args.renderer, scale, output / scale, full=args.full
            )

        for scale in scales:
            suffix = {"1": "", "2": "-2x"}.get(scale, f"-native-{scale}")
            path = destination / f"{stem}{suffix}.png"

            with tempfile.NamedTemporaryFile(dir=destination, delete=False) as staged:
                temporary = Path(staged.name)

                try:
                    staged.write((output / scale / "crop.png").read_bytes())
                    staged.close()
                    temporary.replace(path)
                finally:
                    temporary.unlink(missing_ok=True)

            print(path)

    print(f"shot wall time {time.monotonic() - started:.2f} s")


if __name__ == "__main__":
    if sys.argv[2:3] == ["--worker"]:
        worker(sys.argv[1], *sys.argv[3:])
    else:
        main(sys.argv[1], sys.argv[2:])
