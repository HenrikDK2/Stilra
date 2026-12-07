"""Exercise screenshot annotation tools on a captured region."""

from pointer_feedback import assert_cursor, check_button_feedback, check_disabled_button
from screenshot_destination import click, crop_for_review, rail_click, rail_point


def live_chip(rail):
    return bytes((242, 85, 90)) * 4 in rail.data


def drag(desktop, x, y, end_x, end_y):
    desktop.pointer(f"move {x} {y}", "button left down", f"move {end_x} {end_y}", "button left up")


def annotations(desktop):
    toolbar = (555, 950, 815, 114)
    check_disabled_button(desktop, rail_point(544, 492), rail_point(244, 492))

    for x in (639, 700, 748):
        check_button_feedback(desktop, rail_point(x, 492), (100, 150))

    check_button_feedback(desktop, rail_point(244, 492), (100, 150))
    rail_click(desktop, 244)
    edge = (699, 270, 7, 170)
    outside = desktop.until_frame(lambda _: True).crop(*edge)
    desktop.until_frame(
        lambda frame: frame.crop(*edge).max_difference(outside) > 24,
        trigger=lambda: desktop.pointer("move 689 230", "button left down", "move 713 230"),
    )
    assert_cursor(desktop, 713, 230, "nesw-resize")
    desktop.pointer("button left up")
    drag(desktop, 713, 230, 690, 230)
    desktop.golden(edge, outside)
    check_button_feedback(desktop, rail_point(212, 492), (100, 150))
    rail_click(desktop, 212)
    tools = (
        ("arrow", 340),
        ("rectangle", 276),
        ("ellipse", 308),
        ("pen", 372),
        ("highlighter", 404),
        ("text", 436),
        ("blur", 468),
        ("pixelate", 500),
    )

    for index, (tool, tool_x) in enumerate(tools):
        desktop.step(f"draw a screenshot {tool}")
        x = 265 + (index % 4) * 100
        y = 266 + (index // 4) * 80

        # Blur and pixelate cross earlier marks on the solid wallpaper.
        if index >= 6:
            x, y = 265 + (index - 6) * 100, 265

        area = (x, y, 65, 40)
        old = desktop.until_frame(lambda _: True).crop(*area)
        check_button_feedback(desktop, rail_point(tool_x, 492), (100, 150))
        rail_click(desktop, tool_x)

        if index == 0:
            desktop.step("use annotation color and width controls")
            swatches = (*rail_point(275, 360), 172, 24)
            desktop.region(swatches, live_chip)

            for swatch in (290, 312, 334, 357, 379, 402):
                px, py = rail_point(swatch, 369)
                check_button_feedback(desktop, (px, py), (100, 150), area=(px - 6, py - 10, 12, 4))
                rail_click(desktop, swatch, 369)

            rail_click(desktop, 307, 369)
            rail_click(desktop, 341, 404)
        elif tool in {"blur", "pixelate"}:
            rail_click(desktop, tool_x + 16, 402)

        if tool == "text":
            prompt = (780, 68, 208, 22)
            idle = desktop.until_frame(lambda _: True).crop(*prompt)
            click(desktop, x, y)
            opened = desktop.region(prompt, lambda frame: frame.max_difference(idle) > 24)

            def type_at_prompt():
                desktop.pointer("move 960 77")
                desktop.text("Wrong")

            desktop.until_frame(
                lambda frame: frame.crop(*prompt).max_difference(opened) > 24,
                trigger=type_at_prompt,
            )
            assert_cursor(desktop, 960, 77, "text")
            desktop.key("Shift+Home")
            desktop.text("Note")
            desktop.region(prompt, lambda frame: frame.max_difference(opened) > 24)
            desktop.key("Return")
        else:
            drag(desktop, x, y, x + 72, y + 53)

        annotated = desktop.region(area, lambda frame: frame.max_difference(old) > 16)

    desktop.step("undo and redo the last annotation")
    check_button_feedback(desktop, rail_point(544, 492), (100, 150))
    desktop.pointer("move %d %d" % rail_point(544, 492))
    tip = (*rail_point(509, 440), 80, 40)
    crop_for_review(
        desktop, "editor-tooltip", toolbar, lambda frame: max(frame.crop(*tip).data) > 175
    )
    rail_click(desktop, 544)
    desktop.golden(area, old)
    check_button_feedback(desktop, rail_point(576, 492), (100, 150))
    rail_click(desktop, 576)
    desktop.golden(area, annotated)
