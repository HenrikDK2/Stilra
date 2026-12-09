"""Idle baselines from frames that stopped changing, not from mid-ease frames."""

from directory_events import MOVED_TO, DirectoryEvents
from frame_pixels import Frame
from visuals import deadline

# Longer than the slowest Files idle ease (250 ms header enable) plus a frame.
SETTLE_SECONDS = 0.3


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
