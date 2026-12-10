"""Global shortcuts bound to a pointer button through the private portal."""

from concurrent.futures import ThreadPoolExecutor

SHORTCUTS = "org.freedesktop.portal.GlobalShortcuts"
BTN_EXTRA = 276
# One shortcut, search hidden: trigger 867-1027 x 437-469, Allow 903-1027 x 525-557 (logical).
ALLOW = (1110, 622)
TRIGGER = (1089, 521)


def bind_button_shortcut(desktop, bus):
    # Imported here: portal_cases imports this module.
    from portal_cases import next_overlay, signals

    desktop.step("bind a global shortcut to the extra mouse button")
    token = {"session_handle_token": ("s", bus.token("buttons"))}
    session = bus.request("CreateSession", "a{sv}", (), token, SHORTCUTS)["session_handle"]

    def bind(worker, identifier, trigger):
        options = {"description": ("s", "Push to talk"), "preferred_trigger": ("s", trigger)}

        return worker.submit(
            bus.request,
            "BindShortcuts",
            "oa(sa{sv})sa{sv}",
            (session, [(identifier, options)], ""),
            {},
            SHORTCUTS,
        )

    def allow():
        desktop.pointer(f"move {ALLOW[0]} {ALLOW[1]}", "button left down", "button left up")

    # A bare left button would take over the pointer: wm refuses it, so the dialog
    # shows the shortcut as conflicting and the answer leaves it out.
    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = bind(worker, "bare-left", "BTN_LEFT")
        mapped()
        allow()
        assert result.result()["shortcuts"] == []

    # The recorder takes a mouse button as the trigger, as it takes a key.
    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = bind(worker, "push-to-talk", "")
        mapped()
        desktop.pointer(f"move {TRIGGER[0]} {TRIGGER[1]}", "button left down", "button left up")
        desktop.pointer(f"button {BTN_EXTRA} down", f"button {BTN_EXTRA} up")
        allow()
        ((shortcut, properties),) = result.result()["shortcuts"]

    assert shortcut == "push-to-talk"
    assert properties["trigger_description"][1] == "Extra Button", properties

    # One pointer session for both edges: its virtual device releases held buttons on exit.
    with (
        signals(bus, SHORTCUTS, "Activated") as activated,
        signals(bus, SHORTCUTS, "Deactivated") as deactivated,
    ):
        desktop.pointer(f"button {BTN_EXTRA} down", f"button {BTN_EXTRA} up")

        for signal in (activated, deactivated):
            handle, identifier, _, _ = signal()
            assert (handle, identifier) == (session, shortcut)
