"""Check AppImage artwork through the grid and the real Properties window."""

from files_fixture import APPIMAGE_RGB, EXECUTABLE_RGB
from files_properties_window import open_properties
from visuals import deadline


def preview_has_color(frame, color):
    # The fixture theme uses this opaque color for the dialog above the translucent Files window.
    background = bytes.fromhex("493366") * 540

    for top in range(frame.height):
        x = frame.row(top).find(background)

        if x >= 0:
            return color in frame.crop(x // 3 + 15, top + 44, 104, 100).data

    return False


def inspect_appimage_properties(desktop, trace):
    desktop.step("see the embedded AppImage icon and malformed AppImage fallback")
    desktop.region((240, 97, 360, 48), lambda shot: bytes(APPIMAGE_RGB) * 8 in shot.data)
    desktop.region((240, 145, 360, 48), lambda shot: bytes(EXECUTABLE_RGB) * 8 in shot.data)

    desktop.step("see the embedded AppImage artwork in Grid and Properties")
    color = bytes(APPIMAGE_RGB) * 12
    desktop.key("Ctrl+2", "Home")

    with deadline("Grid did not draw embedded AppImage artwork"):
        desktop.region((240, 90, 800, 240), lambda shot: color in shot.data)

    open_properties(desktop, "Home")
    trace(b"files-properties-frame tab=General")

    with deadline("Properties did not draw the AppImage artwork shown by Grid"):
        desktop.until_frame(lambda frame: preview_has_color(frame, color))

    desktop.key("Escape")
    trace(b"files-keyboard-main")
    desktop.key("Ctrl+1")
