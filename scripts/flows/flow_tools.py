"""Cargo targets used by interaction flows."""

import subprocess


CORE = (
    ("wm", "--bin", "wm"),
    ("wm-bench", "--bin", "wm-bench"),
    ("wm", "--example", "flow-client"),
    ("stilra-font", "--example", "font_scan"),
)
WALLPAPER = (("wm-wallpaper", "--bin", "wallpaper"),)
PANEL = (("panel", "--bin", "panel"),)
PANEL_FIXTURES = (("panel", "--example", "panel-fixtures"),)
OSD = (("osd", "--bin", "osd"),)
PORTAL = (("wm-portal", "--bin", "wm-portal"),)
FILES = (("files", "--bin", "files"),)
FILES_FIXTURES = (("files", "--example", "files-devices-fixture"),)
FLASH_FIXTURE = (("files", "--example", "files-flash-fixture"),)
LOCK = (("lock", "--bin", "lock"),)
SESSION = (("wm", "--bin", "stilra-session"),)
GREETER = (("stilra-greeter", "--bin", "stilra-greeter"),)
POLKIT = (
    ("stilra-polkit", "--bin", "stilra-polkit"),
    ("stilra-polkit", "--example", "fixture-helper"),
)
CALIBRATE = (("wm-calibrate", "--bin", "wm-calibrate"),)
PORTAL_FRONTEND = (("wm-portal", "--example", "portal-frontend"),)
PANEL_PLAYER = (("panel", "--example", "panel-player"),)
SCREENSHOT = (("screenshot", "--bin", "screenshot"),)
ALL = (
    CORE
    + WALLPAPER
    + PANEL
    + PANEL_FIXTURES
    + OSD
    + PORTAL
    + FILES
    + FILES_FIXTURES
    + FLASH_FIXTURE
    + LOCK
    + SESSION
    + GREETER
    + POLKIT
    + CALIBRATE
    + PORTAL_FRONTEND
    + PANEL_PLAYER
    + SCREENSHOT
)

# These modules use only the common tools. Unlisted modules get the full
# build until their subprocess dependencies are mapped.
CORE_MODULES = set(
    """
    capture_cursor_flow capture_exclude_flow capture_flow capture_hdr_flow
    capture_window_flow client_protocol_flows color_icc_flow color_night_flow
    color_tuning_flow config_flow cursor_leftovers_flow data_control_flow
    animation_flow dmabuf_flow files_flow geometry_flow gesture_flow idle_flow input_flow
    kms_gpu_flow kms_scanout_flow kms_session_flow layout_flow live_session_flow
    logging_flow missing_flow output_color_flow planes_flow policy_flow policy_portal_flow
    primary_flow protocol_batch_flows protocol_flow scale_flow screencopy_flow
    screenshare_config_flow share_border_flow share_cursor_flow share_flow share_shortcuts_flow
    syncobj_flow timing_flows touchpad_flow yuv_flow bench_flow background_effect_flow
""".split()
)
MODULE_EXTRAS = {
    "calibrate_flow": CALIBRATE,
    "color_sdr_flow": PANEL + PANEL_FIXTURES,
    "default_config_flow": PANEL,
    "files_activation_flow": FILES,
    "files_app_flow": FILES,
    "files_compress_flow": FILES,
    "files_dialog_flow": FILES,
    "files_devices_flow": FILES + FILES_FIXTURES,
    "files_flash_flow": FILES + FLASH_FIXTURE,
    "files_ops_flow": FILES,
    "files_extract_flow": FILES,
    "polkit_flow": POLKIT,
    "greeter_flow": GREETER,
    "greeter_accounts_flow": GREETER,
    "lock_flow": LOCK + PANEL + WALLPAPER,
    "multi_output_flow": PANEL + WALLPAPER,
    "multi_output_scale_flow": WALLPAPER,
    "nested_panel_flow": PANEL + WALLPAPER,
    "osd_flow": OSD,
    "panel_app_flow": PANEL,
    "panel_layout_flow": PANEL,
    "panel_menu_flow": PANEL,
    "panel_rail_flow": PANEL,
    "picker_flow": PORTAL + PORTAL_FRONTEND,
    "portal_overlay_flow": PORTAL + PORTAL_FRONTEND,
    "share_live_flow": PANEL,
    "screenshot_flow": SCREENSHOT,
}
PANEL_MODULES = set(
    """
    panel_dashboard_flow panel_devices_flow panel_drawer_flow panel_header_flow
    panel_icons_flow panel_toggle_flow
""".split()
)
NAME_EXTRAS = {
    "session-wrapper": SESSION,
    "log-unmapped-toplevel": FILES,
    "log-file-delete-failure": FILES,
    "gaps": (),
    "neighbors": (),
    "floating": (),
    "tile-drag": (),
    "tile-drag-output": (),
    "float-border": (),
    "nested": (),
    "nested-capture": (),
    "nested-release": (),
    "nested-cursor": (),
    "nested-fallback": (),
    "nested-rotated": (),
    "nested-desktop": (),
    "nested-resize": (),
    "nested-rescale": (),
    "nested-host-scale-150": PANEL + WALLPAPER,
    "nested-host-scale-200": PANEL + WALLPAPER,
    "nested-host-scale-integer": PANEL + WALLPAPER,
    "focus-hover": (),
    "focus-held-button": (),
    "focus-disabled": (),
    "focus-layer": (),
    "focus-close-layer": (),
    "kms-gamma": (),
    "kms-hdr": (),
    "kms-startup-watchdog": (),
    "kms-device-error": (),
    "share-border-vulkan": (),
    "effects-focus": (),
    "effects-subsurface": (),
    "effects-popup": (),
    "default-companions": (),
    "panel-config": (),
    "panel-dashboard-actions": PANEL + PANEL_FIXTURES + OSD,
    "panel-rail-default-files": PANEL + FILES,
}


def extra_targets(name, flow):
    module = flow.__module__

    if module == "multi_output_scale_flow" and name.startswith("picker-"):
        return PORTAL + PORTAL_FRONTEND

    if name in NAME_EXTRAS:
        return NAME_EXTRAS[name]

    if name.startswith("client-scale-panel-"):
        return PANEL

    if name.startswith("hdr-surfaces-"):
        return ()

    if name.startswith(("checker-", "wallpaper", "effects", "client-scale-wallpaper-")):
        return WALLPAPER

    if module in PANEL_MODULES:
        return PANEL + PANEL_FIXTURES

    if module in CORE_MODULES:
        return ()

    return MODULE_EXTRAS.get(module)


def build(targets=None):
    all_bins = targets is None
    targets = sorted(set(ALL if all_bins else targets))
    packages = sorted({package for package, _, _ in targets})
    command = ["cargo", "flow-build", "--quiet", "--locked"]

    for package in packages:
        command.extend(("-p", package))

    if all_bins:
        command.append("--bins")

    for _, kind, name in targets:
        if not all_bins or kind == "--example":
            command.extend((kind, name))

    result = subprocess.run(command, check=False)

    if result.returncode:
        raise SystemExit(result.returncode)


def build_for(flows, names):
    if not names:
        build()
        return

    targets = list(CORE)

    for name in names:
        extras = extra_targets(name, flows[name])

        if extras is None:
            build()
            return

        targets.extend(extras)

    build(targets)


if __name__ == "__main__":
    build()
