"""Plane planner decisions against the headless fake plane model (`--planes`)."""

from flow_session import line, session


def plans(trace):
    """Each traced plan as a dict: primary, overlays, cursor, composed."""
    return [dict(field.split("=", 1) for field in row[1:]) for row in trace if row[0] == "planes"]


def last_plan(trace):
    return plans(trace)[-1]


def overlay_surfaces(plan):
    """Surface ids on overlay planes, topmost first."""
    if plan["overlays"] == "-":
        return []

    return [entry.split(":")[1] for entry in plan["overlays"].split(",")]


def presents(trace):
    return [row[1] for row in trace if row[0] == "present"]


def planes_scanout():
    """Fullscreen opaque goes to primary scanout with the cursor on its plane; disconnect
    returns the output to composition."""
    with session("--planes", "default") as s:
        game = s.client(95, "fullscreen-initial")
        assert s.pixels() == bytes([95]) * (320 * 240 * 3)
        game.kill()
        game.wait()
        s.client(61)
        trace = s.finish()

    scanned = [plan for plan in plans(trace) if plan["primary"].startswith("scanout:")]
    assert scanned, plans(trace)
    assert scanned[0] == {
        "primary": scanned[0]["primary"],
        "overlays": "-",
        "cursor": "plane",
        "composed": "0",
    }, scanned
    assert "path=direct" in presents(trace)

    game_id = scanned[0]["primary"].split(":")[1]
    final = last_plan(trace)
    assert final["primary"] == "compose", final
    assert game_id not in overlay_surfaces(final), final


def planes_overlay():
    """An opaque window goes to an overlay plane; a popup above it takes the only overlay
    and the window is composed; with no overlay planes both are composed."""
    with session("--planes", "default") as s:
        s.client(95)
        s.pixels((4, 4, 95))
        tiled = last_plan(s.finish())

    assert tiled["primary"] == "compose", tiled
    assert tiled["overlays"].startswith("0:"), tiled
    assert tiled["composed"] == "0", tiled

    for spec, overlays, composed in (("default", 1, "1"), ("overlays=0", 0, "2")):
        with session("--planes", spec) as s:
            window = s.client(95, "popup")
            s.send("Escape")
            line(window.stderr, b"menu entered")
            s.pixels((14, 14, 200))
            plan = last_plan(s.finish())

        assert plan["composed"] == composed, (spec, plan)
        assert len(overlay_surfaces(plan)) == overlays, (spec, plan)


def planes_compose():
    """Translucent windows, fullscreen windows with a hole in their opaque region,
    unsupported formats, an SDR buffer on an HDR output and a missing cursor plane all
    fall back to composition."""
    cases = (
        (("default",), (95, "alpha"), "plane"),
        (("default",), (95, "fullscreen-initial", "region-gap"), "plane"),
        (("primary=XR30",), (95, "fullscreen-initial"), "plane"),
        (("default", "--hdr", "on"), (95, "fullscreen-initial"), "plane"),
        (("cursor=off",), (95, "fullscreen-initial"), "compose"),
    )

    for (spec, *extra), client, cursor in cases:
        with session("--planes", spec, *extra) as s:
            s.client(*client)
            s.frame()
            trace = s.finish()

        plan = last_plan(trace)
        assert plan["primary"] == "compose", (spec, client, plan)
        assert plan["overlays"] == "-", (spec, client, plan)
        assert plan["cursor"] == cursor, (spec, client, plan)
        assert plan["composed"] == "1", (spec, client, plan)
        assert "path=direct" not in presents(trace), (spec, client)
