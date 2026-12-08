"""Reach the key Files Details states at any output scale and capture each one.

`just journey --captures DIR files-trash` runs this tour at scale 1.15, 1 and 2.
The tour finds the heading rule, sidebar edge and first heading divider from the
frame, scaling the 1.15 search bands, so the same states render at every scale.
"""

from captures import capture, scale
from files_drive_layout import stroke_groups
from files_views import RULE
from visuals import deadline

BASE = 1.15


def tour(desktop, env, config, file_window):
    factor = scale() / BASE

    def at(value):
        return round(value * factor)

    folder = desktop.home / ".capture-tour"
    folder.mkdir()

    for name in ("A.txt", "B.txt", "C.txt"):
        (folder / name).write_bytes(bytes(1100))

    def rule_row(frame):
        """The heading rule: the first rule line one row pitch above the next."""
        x = at(600)
        lines = [
            y
            for y in range(1, frame.height // 2)
            if frame.pixel(x, y) == RULE and frame.pixel(x, y - 1) != RULE
        ]

        return next(
            (top for top, below in zip(lines, lines[1:]) if abs(below - top - at(48)) <= 2), None
        )

    with file_window(desktop, folder, env, config) as (process, trace, _):
        desktop.step("capture Details at rest, header hover, sidebar drag and Grid")

        with deadline("Details did not draw its heading rule"):
            desktop.until_frame(lambda frame: rule_row(frame) is not None)

        # Metadata columns fill in after the rule; idle marks the settled frame.
        trace(b"files-idle")
        rest = desktop.until_frame(lambda frame: rule_row(frame) is not None)

        rule_y = rule_row(rest)
        edge = next(x for x in range(at(200), at(600)) if rest.pixel(x, rule_y) == RULE)
        strokes = {
            y: groups
            for y in range(rule_y - at(40), rule_y - at(4))
            if (groups := stroke_groups(rest, RULE, edge + at(112), y))
        }
        rows = sorted(strokes)
        heading_y = rows[len(rows) // 2]
        divider = strokes[heading_y][0][0]
        capture(rest, "details-rest")

        def changed(rect, baseline):
            region = baseline.crop(*rect)

            return lambda frame: frame.crop(*rect).max_difference(region) > 8

        header = (divider - at(6), heading_y - at(4), at(12), at(8))

        with deadline("the Details divider did not show hover feedback"):
            hovered = desktop.until_frame(
                changed(header, rest),
                rect=header,
                trigger=lambda: desktop.pointer(f"move {divider} {heading_y}"),
            )

        capture(hovered, "details-header-hover")
        desktop.pointer(f"move {edge} {at(300)}")
        trace(b"files-details-cursor EwResize")
        low = rest.height - at(60)
        assert rest.pixel(edge, low) == RULE, f"no sidebar outline at ({edge}, {low})"
        moved = (edge + at(60) - 3, low, 7, 1)

        with deadline("the sidebar did not follow the drag"):
            dragged = desktop.until_frame(
                lambda frame: RULE in (frame.pixel(x, low) for x in range(moved[0], moved[0] + 7)),
                rect=moved,
                trigger=lambda: desktop.pointer(
                    "button left down", f"move {edge + at(60)} {at(300)}"
                ),
            )

        capture(dragged, "details-sidebar-drag")
        desktop.pointer("button left up", f"move {at(1000)} {at(300)}")
        trace(b"files-details-cursor Default")
        content = (edge + at(80), rule_y - at(40), at(400), at(200))
        settled = desktop.until_frame(lambda _: True)

        with deadline("Files did not switch to Grid"):
            grid = desktop.until_frame(
                changed(content, settled), rect=content, trigger=lambda: desktop.key("Ctrl+2")
            )

        capture(grid, "grid")
        desktop.key("Ctrl+w")
        assert process.wait(timeout=5) == 0
