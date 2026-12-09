"""Toast design states: no action button for `default`, real action labels, captures."""

from captures import capture, from_physical, scale as capture_scale
from notification_cases import HISTORY, call, notify, signal

LONG = (
    "A long body that keeps going well past the card width so it must wrap and end in an ellipsis. "
) * 4
STATES = (
    ("plain", "Plain", "Only a summary and a body", {}, ()),
    ("default-only", "Default only", "Only a summary and a body", {}, ("default", "Activate")),
    (
        "two-actions",
        "Two actions",
        "Only a summary and a body",
        {},
        ("open", "Open", "later", "Later"),
    ),
    ("long-body", "Long body", LONG, {}, ()),
    ("critical", "Critical", "Needs attention now", {"urgency": ("y", 2)}, ()),
)


def card_bottom(frame, backdrop, scale):
    """Lowest toast pixel of the card column, in physical pixels."""
    baseline = backdrop.pixel(0, 0)
    x = frame.width - round(252 * scale)

    return max(
        y for y in range(round(18 * scale), round(300 * scale)) if frame.pixel(x, y) != baseline
    )


def toast_states(desktop, bus, backdrop, area, scale):
    """Show each state at `scale`; return card bottoms by name."""
    probe = (1920 - round(252 * scale), round(50 * scale))
    idle = desktop.until_frame(lambda frame: frame.pixel(*probe) == backdrop.pixel(0, 0))
    bottoms = {}

    for name, title, body, hints, actions in STATES:
        item = notify(bus, title, body, actions=actions, hints=hints)
        frame = desktop.until_frame(lambda shot: shot.pixel(*probe) != idle.pixel(*probe))
        desktop.step(f"show the {name} toast")
        capture(
            frame,
            f"toast-{name}-{scale}x",
            crop=from_physical((1920 - 350 * scale, 0, 350 * scale, 300 * scale), capture_scale()),
        )
        bottoms[name] = card_bottom(frame, backdrop, scale)

        if name == "default-only":
            desktop.step("click the toast body to invoke the default action")
            desktop.pointer(f"move {1920 - round(150 * scale)} {round(45 * scale)}")
            desktop.pointer("button left down", "button left up")
            assert signal(bus, "ActionInvoked", item) == (item, "default")
        else:
            call(bus, HISTORY, "Dismiss", "u", (item,))

        desktop.pointer("move 900 500")
        desktop.until_frame(lambda shot: shot.pixel(*probe) == idle.pixel(*probe))

    assert bottoms["default-only"] == bottoms["plain"], "default action rendered a button row"
    row = round(40 * scale)
    assert abs(bottoms["two-actions"] - bottoms["plain"] - row) <= 2, "real actions lost button row"
    assert bottoms["long-body"] > bottoms["plain"]

    return bottoms
