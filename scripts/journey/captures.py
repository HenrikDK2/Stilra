"""Save named design captures from journey steps when `just journey --captures` asks.

A step calls `capture(desktop, "rest")` or `capture(frame, "hover", crop=(x, y, w, h))`
at a visible state. Without --captures the call returns at once and reads no frame.
With it, each worker writes `<dir>/<case>/<renderer>-<scale>-<name>.png`; crops are
logical pixels, scaled by the worker's output scale.
"""

import os
import re
import shutil
import signal
import sys
import time
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "fixtures"))
from frame_pixels import rgb_png  # noqa: E402

DIRECTORY = "JOURNEY_CAPTURE_DIR"
SCALE = "JOURNEY_OUTPUT_SCALE"
VARIANT = "JOURNEY_SCALE_VARIANT"
RENDERER = "JOURNEY_RENDERER"
FAILURES = "JOURNEY_FAILURE_DIR"


def scale():
    """The output scale this journey worker configured."""
    return float(os.environ.get(SCALE, "1.15"))


def enabled():
    """True when this run writes captures."""
    return bool(os.environ.get(DIRECTORY))


def scaled_variant():
    """True in the extra scale 1 and scale 2 runs that exist only to capture."""
    return bool(os.environ.get(VARIANT))


def logical(rect, factor):
    """Physical rectangle covering logical `rect` at `factor`."""
    x, y, width, height = rect
    left, top = round(x * factor), round(y * factor)

    return left, top, round((x + width) * factor) - left, round((y + height) * factor) - top


def from_physical(rect, factor=1.15):
    """Logical rectangle for a physical `rect` measured at `factor`."""
    return tuple(value / factor for value in rect)


def capture(source, name, crop=None):
    """Write the current frame of a Desktop or Frame `source` as a named PNG; return `source`."""
    if not (directory := os.environ.get(DIRECTORY)):
        return source

    assert re.fullmatch(r"[a-z0-9][a-z0-9-]*", name), f"capture name {name!r} is not kebab-case"
    checked = checked_crop() if _checked[1] is not None else None
    frame = source.until_frame(lambda _: True) if hasattr(source, "until_frame") else source
    factor = scale()

    if crop is not None:
        x, y, width, height = logical(crop, factor)
        width, height = min(width, frame.width - x), min(height, frame.height - y)
        frame = frame.crop(x, y, width, height)

    renderer = os.environ[RENDERER]
    path = Path(directory) / f"{renderer}-{factor:g}-{name}.png"
    path.write_bytes(png(frame))

    if checked is not None:
        path.with_name(f"{path.stem}-checked.png").write_bytes(png(checked))

    return source


def png(frame):
    """Eight-bit PNG bytes of `frame`; deep frames keep each sample's high byte."""
    step = frame.sample_size

    return rgb_png(frame.width, frame.height, [frame.row(y)[::step] for y in range(frame.height)])


def fit(frame, limit=1000):
    """`frame` halved until it is at most `limit` pixels wide."""
    while frame.width > limit:
        frame = frame.halve()

    return frame


_checked = [None, None]


def watch(predicate, rect=None):
    """Wrap a frame predicate so a failure can show the last frame and region it checked."""

    def checked(frame):
        _checked[:] = frame, rect
        return predicate(frame)

    return checked


def checked_crop():
    """The last checked region, or the full frame fitted to 1000 px, or None."""
    frame, rect = _checked

    if frame is None:
        return None

    return frame.crop(*rect) if rect else fit(frame)


@contextmanager
def on_failure():
    """Save the last checked frame region when the journey raises."""
    try:
        yield
    except BaseException:
        failure()
        raise


def failure():
    """Save what the failed assertion last checked and print its path for the host."""
    # A deadline() re-arm near the budget end would kill the downscale mid-way and mask the crop.
    signal.alarm(0)

    if (crop := checked_crop()) is None:
        return

    directory = Path(os.environ.get(FAILURES, "/tmp"))
    label = f"{os.environ.get(RENDERER, 'frame')}-{scale():g}-{time.time_ns()}"
    path = directory / f"failure-{label}.png"
    path.write_bytes(png(crop))
    print(f"failure frame: {path}", file=sys.stderr, flush=True)


def configure(binaries, renderer, case, options):
    """Set this worker's capture directory and variant scale from its host options."""
    os.environ[RENDERER] = renderer
    root = Path(binaries).parent / "journey-captures"
    os.environ[FAILURES] = str(root)
    root.mkdir(exist_ok=True)
    scale = None

    for option in options:
        if option.startswith("--scale="):
            scale = option.removeprefix("--scale=")
            os.environ[VARIANT] = "1"
        elif option.startswith("--capture="):
            directory = root / option.removeprefix("--capture=") / case
            directory.mkdir(parents=True, exist_ok=True)
            os.environ[DIRECTORY] = str(directory)

    return scale


class Request:
    """The host side of `--captures DIR`: worker options, scale variants and collection."""

    def __init__(self, binaries, destination):
        self.root = Path(binaries).parent / "journey-captures"
        self.destination = destination
        self.token = f"run-{os.getpid()}"
        self.options = [f"--capture={self.token}"] if destination else []

    def variants(self, cases, renderers):
        if not self.destination:
            return

        import output_variants

        for case in cases:
            if case not in output_variants.SCALE_READY:
                print(
                    f"captures: {case} only at its default scale: "
                    "its steps check physical coordinates measured at that scale",
                    flush=True,
                )
                continue

            for renderer in renderers:
                for scale in output_variants.CAPTURE_SCALES:
                    if scale in output_variants.SCALES_SKIPPED.get(case, ()):
                        continue

                    yield case, renderer, f"--scale={scale}"

    def collect(self):
        if not self.destination:
            return

        staging = self.root / self.token

        if staging.is_dir():
            shutil.copytree(staging, self.destination, dirs_exist_ok=True)
            shutil.rmtree(staging)

        count = sum(1 for _ in Path(self.destination).rglob("*.png"))
        print(f"captures: {count} PNGs in {self.destination}", flush=True)


def request(arguments, binaries):
    """Split `--captures DIR` from the case list."""
    arguments = list(arguments)
    destination = None

    if "--captures" in arguments:
        at = arguments.index("--captures")

        if at + 1 >= len(arguments):
            sys.exit("--captures needs a directory")

        destination = Path(arguments.pop(at + 1)).resolve()
        arguments.pop(at)

    return arguments, Request(binaries, destination)
