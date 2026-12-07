"""ScreenCast picker interactions inside the WebRTC journey."""

import os
import re
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
from pathlib import Path

from portal_cases import PortalError, next_overlay
from share_real_portal import Cast
from visuals import deadline

SCALE = 1.15
ACCENT = (245, 165, 36)
FOCUS = bytes((247, 181, 74))


def click(desktop, x, y):
    desktop.pointer(
        f"move {round(x * SCALE)} {round(y * SCALE)}", "button left down", "button left up"
    )


def patch(frame, rect, scale=SCALE):
    return frame.crop(*(round(part * scale) for part in rect))


def accent(frame, x, y, scale=SCALE):
    region = patch(frame, (x - 3, y - 3, 7, 7), scale)
    return any(region.data[i : i + 3] == bytes(ACCENT) for i in range(0, len(region.data), 3))


def first_option_focused(frame):
    region = patch(frame, (466, 669, 40, 6))
    return any(region.data[i : i + 3] == FOCUS for i in range(0, len(region.data), 3))


def caption(frame, x, y):
    region = patch(frame, (x + 8, y, 80, 16))
    return any(min(region.data[i : i + 3]) > 155 for i in range(0, len(region.data), 3))


def painted_preview(frame, x, y):
    preview = patch(frame, (x + 12, y + 12, 240, 145))
    return any(min(preview.data[i : i + 3]) > 115 for i in range(0, len(preview.data), 3))


def export_frame(desktop, name, frame, tiles):
    if not os.environ.get("JOURNEY_PICKER_FRAMES"):
        return

    if not all(painted_preview(frame, x, y) for x, y in tiles):
        with deadline(f"preview pixels did not arrive for {name}"):
            frame = desktop.until_frame(
                lambda frame: all(painted_preview(frame, x, y) for x, y in tiles)
            )

    save(desktop, name, frame)


def save(desktop, name, frame):
    if not os.environ.get("JOURNEY_PICKER_FRAMES"):
        return

    pattern = r'category=renderer renderer="(software|vulkan)" backend="headless"'
    renderer = re.search(pattern, desktop.log.read_text())[1]
    directory = Path("/workspace/.target/picker-frames") / renderer
    directory.mkdir(parents=True, exist_ok=True)
    (directory / f"{name}.ppm").write_bytes(frame.ppm())


@contextmanager
def prompt(desktop, cast):
    desktop.pointer("move 10 54")

    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = worker.submit(cast.bus.request, "Start", "osa{sv}", (cast.session, ""), {})

        try:
            mapped()
            yield result
        finally:
            if not result.done():
                desktop.key("Escape", "Escape", "Escape")


def option(desktop, row_y, choice=None, x=620):
    click(desktop, x, row_y)

    if choice is not None:
        click(desktop, x, row_y + 26 + 21 * choice)


def single_source(desktop, source):
    shot = desktop.shot
    scale = float(shot.scale) if shot else SCALE

    def selected(frame):
        return accent(frame, 440, 384, scale) and accent(frame, 440, 603, scale)

    with deadline("source picker did not paint a whole selected tile"):
        frame = desktop.until_frame(selected)

    if shot:
        shot.save(frame, (340, 310, 1240, 480), left_aligned=True)
        return

    click(desktop, 460, 425)

    if source == 2:
        export_frame(desktop, "window", frame, [(363, 384)])

        with deadline("Options did not open from the grid-aligned trigger"):
            desktop.until_frame(
                lambda frame: accent(frame, 363, 414) and not accent(frame, 363, 520),
                trigger=lambda: click(desktop, 451, 643),
            )

        option(desktop, 534, 1)
        option(desktop, 596, 2)
        click(desktop, 398, 643)
    else:
        export_frame(desktop, "screens", frame, [(363, 384)])
        click(desktop, 398, 643)
        option(desktop, 472, 0)
        click(desktop, 398, 643)

    click(desktop, 1293, 643)


def grid_captions(frame, count):
    return all(caption(frame, x, y + 181) for x, y in grid_tiles(count))


def grid_tiles(count):
    return [(398 + (index % 3) * 296, 170 + (index // 3) * 221) for index in range(count)]


def capture_row_counts(desktop, bus, count):
    cast = Cast(bus)

    try:
        cast.bus.request("SelectSources", "oa{sv}", (cast.session,), {"types": ("u", 2)})

        with prompt(desktop, cast) as result, deadline(f"picker did not paint for {count} windows"):
            x, y = (363, 266) if count == 5 else (398, 170)
            label_y = y + (196 if count == 5 else 181)
            frame = desktop.until_frame(lambda frame: caption(frame, x, label_y))

            if count == 5:
                tiles = [(x + (slot % 3) * 320, y + (slot // 3) * 236) for slot in range(count)]
            else:
                tiles = grid_tiles(count)

            export_frame(desktop, "five" if count == 5 else "nine", frame, tiles)
            desktop.key("Escape")

            try:
                result.result()
            except PortalError as error:
                assert str(error) == "Start: response 1", error
    finally:
        cast.close()


def many_windows(desktop, bus):
    desktop.step("open twelve real windows and check three complete rows")
    titles = (
        "Build log",
        "Release notes",
        "Shell setup",
        "Session journal",
        "Filter target",
        "Workspace plan",
        "Review notes",
        "Test summary",
        "Source list",
        "Manual",
        "Project",
    )

    with ExitStack() as stack:
        for index, title in enumerate(titles):
            app = f"picker-{index}"
            size = "360x540" if index == 8 else "700x300" if index == 7 else "640x400"
            command = f"printf '%s\n\n' '{title}'; uname -sr; pwd; exec cat"
            terminal = ["foot", "-o", "tweak.font-monospace-warn=no", "-a", app, "-T", title]
            stack.enter_context(
                desktop.launch(
                    ["env", "LC_ALL=C.UTF-8", *terminal, "-w", size, "sh", "-c", command],
                    rb'app_id=Some\("' + app.encode() + rb'"\)',
                )
            )

            if os.environ.get("JOURNEY_PICKER_FRAMES") and index in (3, 7):
                capture_row_counts(desktop, bus, index + 2)

        cast = Cast(bus)
        stack.callback(cast.close)
        options = {"types": ("u", 3), "persist_mode": ("u", 2)}
        cast.bus.request("SelectSources", "oa{sv}", (cast.session,), options)

        with prompt(desktop, cast) as result:
            with deadline("twelve-window picker did not show a 3×3 grid"):
                initial = desktop.until_frame(
                    lambda frame: grid_captions(frame, 9) and accent(frame, 450, 170)
                )

            export_frame(desktop, "many", initial, grid_tiles(9))

            desktop.step("scroll one row and keep the picker header and actions fixed")
            header = patch(initial, (410, 69, 160, 34))
            footer = patch(initial, (1126, 841, 90, 32))
            scrolled = desktop.until_frame(
                lambda frame: grid_captions(frame, 9) and not accent(frame, 450, 170),
                trigger=lambda: desktop.pointer(
                    f"move {round(552 * SCALE)} {round(298 * SCALE)}", "scroll down"
                ),
            )
            assert patch(scrolled, (410, 69, 160, 34)).max_difference(header) <= 2
            assert patch(scrolled, (1126, 841, 90, 32)).max_difference(footer) <= 2
            second = patch(initial, (406, 572, 85, 16))
            assert patch(scrolled, (406, 351, 85, 16)).max_difference(second) <= 2
            export_frame(desktop, "scrolled", scrolled, grid_tiles(9))

            desktop.step("move selection by whole rows and bring the fourth row fully into view")
            click(desktop, 1282, 175)
            click(desktop, 420, 200)
            selected = desktop.until_frame(
                lambda frame: accent(frame, 450, 612) and accent(frame, 450, 816),
                trigger=lambda: desktop.key("Down", "Down", "Down"),
            )
            export_frame(desktop, "keyboard", selected, [(398, 612)])

            desktop.step("open Options above the footer and toggle both switches")
            popup_rect = (401, 674, 5, 14)
            before_options = patch(selected, popup_rect)
            popup = desktop.until_frame(
                lambda frame: patch(frame, popup_rect).max_difference(before_options) > 10,
                trigger=lambda: click(desktop, 435, 857),
            )
            save(desktop, "options", popup)
            assert not first_option_focused(popup), "mouse-opened Options showed a row focus ring"

            desktop.step("show the first Options focus ring on keyboard input")
            desktop.until_frame(first_option_focused, trigger=lambda: desktop.key("Up"))
            option(desktop, 686, x=651)
            option(desktop, 779, x=651)
            option(desktop, 717, 1, x=651)
            click(desktop, 435, 857)

            desktop.step("open Screens, then enter and dismiss the region tool")
            click(desktop, 432, 138)
            desktop.until_frame(lambda frame: accent(frame, 440, 384))
            click(desktop, 460, 425)
            click(desktop, 553, 352)

            with next_overlay(desktop, "wm-share") as mapped:
                # The region overlay uses the same namespace as the picker.
                click(desktop, 834, 531)
                mapped()

            with next_overlay(desktop, "wm-share") as mapped:
                desktop.key("Escape")
                mapped()

            desktop.step("filter by typing, then share with Enter")
            click(desktop, 460, 352)
            desktop.until_frame(lambda frame: grid_captions(frame, 9))
            desktop.text("filter target")
            filtered = desktop.until_frame(
                lambda frame: grid_captions(frame, 1) and not grid_captions(frame, 2)
            )
            export_frame(desktop, "filter", filtered, [(398, 170)])
            click(desktop, 1110, 138)
            desktop.key("Return")
            ((_, props),) = result.result()["streams"]
            assert props["source_type"] == ("u", 2)


def cancel_picker(desktop, bus):
    desktop.step("cancel a fresh picker from its footer")
    cast = Cast(bus)

    try:
        bus.request("SelectSources", "oa{sv}", (cast.session,), {"types": ("u", 2)})

        with prompt(desktop, cast) as result:
            desktop.until_frame(lambda frame: accent(frame, 440, 384))
            click(desktop, 1221, 643)

            try:
                result.result()
            except PortalError as error:
                assert str(error) == "Start: response 1", error
            else:
                raise AssertionError("Cancel started a stream")
    finally:
        cast.close()
