"""ScreenCast picker interactions inside the WebRTC journey."""

import os
import re
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
from pathlib import Path

from files_cases import click as click_pixels
from pointer_feedback import assert_cursor
from portal_cases import PortalError, next_overlay
from portal_feedback import SCALE, click, portal_button, portal_disabled, region_controls
from share_real_portal import TIMEOUT, Cast
from visuals import deadline

ACCENT = (245, 165, 36)
FOCUS = bytes((247, 181, 74))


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
def prompt(desktop, cast, *, timeout=TIMEOUT):
    desktop.pointer("move 10 54")

    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = worker.submit(
            cast.bus.request, "Start", "osa{sv}", (cast.session, ""), {}, timeout=timeout
        )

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

    if shot and shot.state == "picker":
        shot.save(frame, (340, 310, 1240, 480), left_aligned=True)
        return

    if shot:
        click_pixels(desktop, round(1293 * scale), round(643 * scale))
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

        with prompt(desktop, cast, timeout=3 * TIMEOUT) as result:
            with deadline("twelve-window picker did not show a 3×3 grid"):
                initial = desktop.until_frame(
                    lambda frame: grid_captions(frame, 9) and accent(frame, 450, 170)
                )

            export_frame(desktop, "many", initial, grid_tiles(9))

            desktop.step("check picker card, tab and filter pointer routing")
            portal_button(desktop, 402, 195)
            portal_button(desktop, 432, 138)
            portal_button(desktop, 510, 138)
            portal_button(desktop, 585, 138)
            x, y = round(1110 * SCALE), round(138 * SCALE)
            desktop.pointer(f"move {x} {y}")
            assert_cursor(desktop, x, y, "text", "xterm")
            desktop.pointer("button left down", "move 930 159")
            assert_cursor(desktop, 930, 159, "text", "xterm")
            desktop.pointer("button left up")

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
            desktop.step("hold the scrollbar cursor across the source grid")
            x, y = round(1282 * SCALE), round(175 * SCALE)
            thumb = (x - 1, round(450 * SCALE), 3, 5)
            idle_thumb = scrolled.crop(*thumb)
            desktop.pointer(f"move {x} {y}")
            hovered_thumb = desktop.region(
                thumb, lambda frame: frame.max_difference(idle_thumb) > 3
            )
            assert_cursor(desktop, x, y, "ns-resize", "sb_v_double_arrow")
            desktop.pointer("button left down")
            desktop.region(thumb, lambda frame: frame.max_difference(hovered_thumb) > 3)
            cx, cy = round(420 * SCALE), round(200 * SCALE)
            desktop.pointer(f"move {cx} {cy}")
            assert_cursor(desktop, cx, cy, "ns-resize", "sb_v_double_arrow")
            desktop.pointer("button left up")
            assert_cursor(desktop, cx, cy, "pointer", "hand2", "hand1")
            click(desktop, 1282, 175)
            click(desktop, 420, 200)
            selected = desktop.until_frame(
                lambda frame: accent(frame, 450, 612) and accent(frame, 450, 816),
                trigger=lambda: desktop.key("Down", "Down", "Down"),
            )
            export_frame(desktop, "keyboard", selected, [(398, 612)])

            desktop.step("open Options above the footer and toggle both switches")
            portal_button(desktop, 424, 857)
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
            portal_button(desktop, 430, 686, away=(740, 830))
            option(desktop, 686, x=651)
            portal_button(desktop, 430, 779, away=(740, 830))
            option(desktop, 779, x=651)
            portal_button(desktop, 651, 717, away=(850, 850))
            option_rect = (644, 757, 14, 14)
            before_menu = patch(desktop.until_frame(lambda _: True), option_rect)
            desktop.until_frame(
                lambda frame: patch(frame, option_rect).max_difference(before_menu) > 10,
                trigger=lambda: click(desktop, 651, 717),
            )
            portal_button(desktop, 651, 764, away=(850, 850))
            desktop.until_frame(
                lambda frame: patch(frame, option_rect).max_difference(before_menu) <= 2,
                trigger=lambda: click(desktop, 651, 764),
            )
            portal_button(desktop, 651, 748, away=(850, 850))
            portal_button(desktop, 651, 810, away=(850, 850))
            click(desktop, 435, 857)

            desktop.step("open Screens, then enter and dismiss the region tool")
            click(desktop, 432, 138)
            screen = desktop.until_frame(lambda frame: accent(frame, 440, 384))
            portal_button(desktop, 367, 416)
            stream_rect = (614, 468, 12, 12)
            desktop.until_frame(
                lambda frame: (
                    patch(frame, stream_rect).max_difference(patch(screen, stream_rect)) > 10
                ),
                trigger=lambda: click(desktop, 435, 643),
            )
            portal_button(desktop, 620, 473, away=(850, 600))
            click(desktop, 435, 643)
            click(desktop, 460, 425)
            click(desktop, 553, 352)

            with next_overlay(desktop, "wm-share") as mapped:
                # The region overlay uses the same namespace as the picker.
                portal_button(desktop, 834, 531)
                click(desktop, 834, 531)
                mapped()

            with next_overlay(desktop, "wm-share") as mapped:
                region_controls(desktop)
                click(desktop, 893, 858)
                mapped()

            desktop.step("filter by typing, then share with Enter")
            click(desktop, 460, 352)
            desktop.until_frame(lambda frame: grid_captions(frame, 9))
            desktop.until_frame(
                lambda frame: not grid_captions(frame, 1),
                trigger=lambda: desktop.text("no matching window"),
            )
            portal_disabled(desktop, 1253, 857)

            for x in (621, 775, 929):
                portal_button(desktop, x, 637)

            desktop.until_frame(
                lambda frame: grid_captions(frame, 9),
                trigger=lambda: click(desktop, 621, 637),
            )
            desktop.text("filter target")
            filtered = desktop.until_frame(
                lambda frame: grid_captions(frame, 1) and not grid_captions(frame, 2)
            )
            export_frame(desktop, "filter", filtered, [(398, 170)])
            portal_button(desktop, 1253, 857)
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
            portal_button(desktop, 1210, 644)
            click(desktop, 1221, 643)

            try:
                result.result()
            except PortalError as error:
                assert str(error) == "Start: response 1", error
            else:
                raise AssertionError("Cancel started a stream")
    finally:
        cast.close()
