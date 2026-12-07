"""Exercise screenshot annotation tools on a captured region."""

from screenshot_destination import click, crop_for_review, rail_click, rail_point


def live_chip(rail):
    return bytes((242, 85, 90)) * 4 in rail.data


def drag(desktop, x, y, end_x, end_y):
    desktop.pointer(f"move {x} {y}", "button left down", f"move {end_x} {end_y}", "button left up")


def annotations(desktop):
    toolbar = (555, 950, 815, 114)
    rail_click(desktop, 244)
    edge = (699, 270, 7, 170)
    outside = desktop.until_frame(lambda _: True).crop(*edge)
    drag(desktop, 689, 230, 713, 230)
    desktop.region(edge, lambda frame: frame.max_difference(outside) > 24)
    drag(desktop, 713, 230, 690, 230)
    desktop.golden(edge, outside)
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
        rail_click(desktop, tool_x)

        if index == 0:
            desktop.step("use annotation color and width controls")
            swatches = (*rail_point(275, 360), 172, 24)
            desktop.region(swatches, live_chip)

            for swatch in (289, 307, 325, 342, 360, 378, 307):
                rail_click(desktop, swatch, 369)

            rail_click(desktop, 341, 404)
        elif tool in {"blur", "pixelate"}:
            rail_click(desktop, tool_x + 16, 402)

        if tool == "text":
            prompt = (780, 68, 208, 22)
            idle = desktop.until_frame(lambda _: True).crop(*prompt)
            click(desktop, x, y)
            opened = desktop.region(prompt, lambda frame: frame.max_difference(idle) > 24)
            desktop.text("Wrong")
            desktop.key("Shift+Home")
            desktop.text("Note")
            desktop.region(prompt, lambda frame: frame.max_difference(opened) > 24)
            desktop.key("Return")
        else:
            drag(desktop, x, y, x + 72, y + 53)

        annotated = desktop.region(area, lambda frame: frame.max_difference(old) > 16)

    desktop.step("undo and redo the last annotation")
    desktop.pointer("move %d %d" % rail_point(544, 492))
    tip = (*rail_point(509, 440), 80, 40)
    crop_for_review(
        desktop, "editor-tooltip", toolbar, lambda frame: max(frame.crop(*tip).data) > 175
    )
    rail_click(desktop, 544)
    desktop.golden(area, old)
    rail_click(desktop, 576)
    desktop.golden(area, annotated)
