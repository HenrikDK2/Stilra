"""Idle baselines from frames that stopped changing, not from mid-ease frames."""

from directory_events import MOVED_TO, DirectoryEvents
from frame_pixels import Frame
import vclock
from visuals import deadline

# Longer than the slowest Files idle ease (250 ms header enable) plus a frame.
SETTLE_SECONDS = 0.3


def latest_name(desktop):
    """Name of the newest recorded frame, or "" before the first; names sort by sequence."""
    return max((path.name for path in desktop.frames.glob("*.ppm")), default="")


def quiet_frame(desktop, since, minimum, quiet=SETTLE_SECONDS, patience=None):
    """The newest frame once the change after `since` has finished drawing.

    Waits for a frame newer than the `since` name (the change reached the screen), at least
    `minimum` seconds (the change's animation), then until no frame arrived for `quiet`
    seconds. Under load a late change still counts: nothing returns before its frames,
    unless `patience` seconds pass without any: then the change drew nothing and the newest
    frame is the one to judge.
    """
    started = vclock.monotonic()
    seen = []

    try:
        with (
            deadline("frames never settled", 20),
            DirectoryEvents(desktop.frames, MOVED_TO) as events,
        ):
            limits = started + minimum, started + patience if patience else float("inf")
            return _quiet(desktop, events, since, limits, quiet, seen)
    except AssertionError as error:
        names = sorted(path.name for path in desktop.frames.glob("*"))
        error.add_note(
            f"since {since!r}, {len(seen)} frames arrived, last {seen[-3:]}; on disk {names[-4:]}"
        )
        raise


def _quiet(desktop, events, since, limits, quiet, seen):
    earliest, unchanged = limits

    while True:
        latest = latest_name(desktop)
        wait = max(quiet, earliest - vclock.monotonic())
        arrived = vclock.next_event(events, wait, lambda name: name.endswith(b".ppm"))

        if arrived is not None:
            seen.append(arrived.decode())
            continue

        if not latest or (latest <= since and vclock.monotonic() < unchanged):
            continue

        try:
            return Frame.parse((desktop.frames / latest).read_bytes())
        except FileNotFoundError:
            continue


def settled(desktop, bounds):
    """Crop of the latest frame once no frame changed it for `SETTLE_SECONDS`.

    An idle baseline sampled mid-ease (enable fade, dialog open) never matches later frames.
    """
    with (
        deadline(f"Area {bounds} did not settle"),
        DirectoryEvents(desktop.frames, MOVED_TO) as events,
    ):
        crop = desktop.until_frame(lambda _: True).crop(*bounds)
        moved = True

        while moved:
            moved = False

            for name in events.names(timeout=SETTLE_SECONDS):
                if not name.endswith(b".ppm"):
                    continue

                latest = Frame.parse((desktop.frames / name.decode()).read_bytes()).crop(*bounds)

                if latest.max_difference(crop):
                    crop, moved = latest, True
                    break

        return crop
