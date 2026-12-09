"""Toggle the default microphone and check the OSD tile, typing and pointer passthrough."""

import time

from visuals import deadline, first_map, wm_event


CARD = (800, 420, 320, 240)


def count(frame, area, colour):
    data = frame.crop(*area).data
    return sum(colour(r, g, b) for r, g, b in zip(data[::3], data[1::3], data[2::3]))


def danger(r, g, b):
    return r > 190 and g < 140 and b < 130


def accent(r, g, b):
    return r > 200 and 120 < g < 190 and b < 90


def shot_mic_muted(desktop):
    """The rail status group with the muted-microphone indicator, once it has appeared."""
    shot = desktop.shot
    area = shot.rect((0, 640, 84, 440))
    frame = desktop.until_frame(lambda f: count(f, area, danger) > 12)

    return shot.save(frame, (0, 640, 84, 440))


def microphone_shot(desktop):
    """Capture the centred microphone card muted, or live after a second toggle."""
    from pulse_case import pulse

    shot = desktop.shot
    area = shot.rect(CARD)
    desktop.until_frame(lambda _: True)

    gone = rb'exe="[^"]*/osd" msg=client disconnected'

    with pulse(desktop.env, microphone=True) as events:
        started = time.monotonic_ns()
        desktop.key("Super+m")
        assert events.readline() == b"source mic muted=1\n"
        frame = desktop.until_frame(lambda f: count(f, area, danger) > 150)

        if shot.state == "microphone-muted":
            shot.save(frame, CARD)
            return wm_event(desktop, gone, started)

        wm_event(desktop, gone, started)
        desktop.wait_for_socket_removal("osd-microphone.sock")
        started = time.monotonic_ns()
        desktop.key("Super+m")
        assert events.readline() == b"source mic muted=0\n"
        frame = desktop.until_frame(lambda f: count(f, area, accent) > 150)
        shot.save(frame, CARD)
        wm_event(desktop, gone, started)


def microphone(desktop):
    from shell_cases import configuration

    from directory_events import MOVED_TO, DirectoryEvents
    from pulse_case import pulse

    proof = desktop.home / "mic-input"
    pointer = desktop.home / "mic-pointer"
    terminal = [
        "foot",
        "-a",
        "journey-microphone",
        "--",
        "python3",
        "-c",
        """import os, sys, tty
from pathlib import Path
def publish(path, data):
    target = Path(path)
    temporary = target.with_suffix(".tmp")
    temporary.write_text(data)
    temporary.replace(target)
line = sys.stdin.readline()
tty.setraw(0)
sys.stdout.write("\\x1b[?1000h\\x1b[?1006h")
sys.stdout.flush()
publish(sys.argv[1], line)
click = bytearray()
while not click.endswith(b"M"):
    click.extend(os.read(0, 1))
publish(sys.argv[2], click.decode())
while os.read(0, 64):
    pass
""",
        proof,
        pointer,
    ]

    def tile(frame):
        # The card is centred on the output; crop its glyph and caption with a margin.
        return frame.crop(frame.width // 2 - 100, frame.height // 2 - 80, 201, 161)

    def corner(frame):
        return frame.crop(frame.width - 76, frame.height - 132, 61, 61)

    def muted_pixels(frame, area=tile):
        data = area(frame).data
        return sum(
            r > 190 and g < 140 and b < 130 for r, g, b in zip(data[::3], data[1::3], data[2::3])
        )

    def live(frame):
        data = tile(frame).data
        return sum(min(rgb) > 210 for rgb in zip(data[::3], data[1::3], data[2::3])) > 25

    with pulse(desktop.env, microphone=True) as events:
        with DirectoryEvents(desktop.home, MOVED_TO) as files:
            with desktop.launch(terminal, rb'app_id=Some\("journey-microphone"\)'):
                desktop.step("toggle the default microphone and keep typing in foot")

                with deadline("Foot did not paint the microphone HUD backdrop"):
                    baseline = tile(desktop.until_frame(lambda f: set(tile(f).data) == {36}))

                with deadline("Super+M did not mute the default microphone"):
                    started = time.monotonic_ns()
                    desktop.key("Super+m")
                    assert events.readline() == b"source mic muted=1\n"
                    first_map(desktop, rb'namespace="osd-microphone"', started)
                    desktop.until_frame(lambda frame: muted_pixels(frame) > 25)

                desktop.text("still typing")
                desktop.key("Return")
                assert next(files.names(timeout=2)) == proof.name.encode()
                assert proof.read_text() == "still typing\n"
                frame = desktop.until_frame(lambda frame: muted_pixels(frame) > 25)
                assert muted_pixels(frame, corner) == 0, "microphone tile left the output centre"
                desktop.pointer(
                    f"move {frame.width // 2} {frame.height // 2}",
                    "button left down",
                    "button left up",
                    "move 400 400",
                )
                assert next(files.names(timeout=2)) == pointer.name.encode()
                assert pointer.read_bytes().startswith(b"\x1b[<0;")

                with deadline("Super+M did not unmute the default microphone"):
                    desktop.key("Super+m")
                    assert events.readline() == b"source mic muted=0\n"
                    desktop.until_frame(live)

                with deadline("hardware microphone key did not mute the default microphone"):
                    desktop.key("code248")
                    assert events.readline() == b"source mic muted=1\n"
                    desktop.until_frame(lambda frame: muted_pixels(frame) > 25)

                desktop.step("disable Super+M and bind the microphone action to Super+Shift+M")
                bindings = "\nkeybinds {\n Super+m = none\n Super+Shift+m = spawn osd mic-mute\n}\n"

                with configuration(desktop, bindings):
                    with deadline("rebound microphone shortcut did not unmute the default input"):
                        desktop.key("Super+m", "Super+Shift+m")
                        assert events.readline() == b"source mic muted=0\n"

                desktop.until_frame(live)
                desktop.until_frame(lambda frame: tile(frame).max_difference(baseline) <= 2)

                desktop.step("keep the live glyph when the server keeps the source live")
                # The last fade frame can match the backdrop while the old HUD still owns IPC.
                desktop.wait_for_socket_removal("osd-microphone.sock")
                started = time.monotonic_ns()
                desktop.key("Super+m")
                assert events.readline() == b"source mic muted=0\n"
                first_map(desktop, rb'namespace="osd-microphone"', started)
                desktop.until_frame(live)
                wm_event(desktop, rb'exe="[^"]*/osd" msg=client disconnected', started)
                desktop.until_frame(lambda frame: tile(frame).max_difference(baseline) <= 2)
