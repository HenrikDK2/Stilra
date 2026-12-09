"""Shot environment: panel states, light palette and VPN states for owner review."""

# Light palette (`STILRA_SHOT_THEME=light`): dark ink on light glass.
LIGHT_THEME = """
theme {
 glass = #f2f3f6d9
 popover = #f6f7f9f2
 text-1 = #1b1e25ff
 text-2 = #4b5260ff
 text-3 = #7b8290ff
 card = #00000010
 hover = #0000001a
 separator = #00000018
 border = #00000022
 toggle-off = #00000012
 slider-track = #00000026
 ws-empty = #0000000c
 ws-occupied = #0000001e
 accent-text = #b86e00ff
}
"""

VPN_STATES = {"connecting", "on"}


def vpn_state(state):
    """Split `rail-vpn-on` into (`rail`, `on`); other states keep an `off` VPN."""
    for suffix in VPN_STATES:
        if state.endswith(f"-vpn-{suffix}"):
            return state.removesuffix(f"-vpn-{suffix}"), suffix

    return state, None


def panel_environment(env, state):
    state, vpn = vpn_state(state)

    if vpn:
        env["WM_TEST_PANEL_VPN"] = vpn

    if state == "sound-motion":
        env.update(WM_TEST_ANIMATIONS="on", WM_TEST_TIME_SCALE="1")

    if state.startswith("brightness"):
        levels = {"brightness-half": "050", "brightness-full": "100", "brightness-min": "000"}
        env["WM_TEST_PANEL_DEFAULT_BRIGHTNESS"] = levels.get(state, "056")

    if state == "rail-sparse":
        env["WM_TEST_PANEL_SPARSE"] = "yes"

    if state == "mic-muted":
        env.update(WM_TEST_PANEL_AUDIO_INPUTS="yes", WM_TEST_PANEL_MIC_MUTED="yes")

    if state in (
        "sound-details",
        "sound-applications",
        "sound-no-applications",
        "sound-usb-input",
        "drawer-sound",
        "drawer-sound-applications",
        "drawer-mic",
        "drawer-sound-long",
    ):
        env["WM_TEST_PANEL_AUDIO_INPUTS"] = "yes"
        presets = {
            "drawer-sound-long": "long-names",
            "sound-details": "four-outputs",
            "sound-no-applications": "silent",
            "sound-usb-input": "usb",
        }
        env["WM_TEST_PANEL_AUDIO_PREVIEW"] = presets.get(state, "playing")
