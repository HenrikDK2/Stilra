"""Processes the RAM bench samples and the release binaries it needs."""

# Release outputs each session spawns; `just bench-ram-snapshot DIR` provides them.
REQUIRED_BINARIES = (
    "wm",
    "wm-bench",
    "wm-portal",
    "wm-calibrate",
    "wallpaper",
    "panel",
    "osd",
    "lock",
    "files",
    "screenshot",
    "stilra-greeter",
    "stilra-polkit",
    "stilra-session",
    "stilra-notify",
    "examples/panel-fixtures",
)

COMPONENTS = {
    "wm",
    "wm-portal",
    "wallpaper",
    "panel",
    "osd",
    "lock",
    "stilra-greeter",
    "stilra-polkit",
    "stilra-session",
    "stilra-notify",
    "files",
    "screenshot",
    "wm-calibrate",
    "Xwayland",
    "dbus-daemon",
    "pipewire",
    "wireplumber",
    "xdg-desktop-portal",
    "xdg-permission-store",
}


def missing_binaries(directory):
    """One-line reason `directory` cannot run the bench, or None."""
    missing = [name for name in REQUIRED_BINARIES if not (directory / name).is_file()]

    if missing:
        return f"{directory} lacks {', '.join(missing)}; run `just bench-ram-snapshot {directory}`"

    return None
