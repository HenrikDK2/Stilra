"""Verify Files zoom and continuity of cached artwork."""

from files_drag_trash import open_path
from files_fixture import FOLDER_RGB, fixture_png
from files_views import row_pitch


def inspect_zoom(desktop, listed):
    desktop.step("zoom details rows by keyboard and wheel and reset the size")
    desktop.until_frame(lambda frame: row_pitch(frame) in (48, 49))
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (59, 60),
        trigger=lambda: desktop.key("Ctrl+="),
    )

    def wheel_out():
        desktop.pointer("move 600 200", "key 29 down", "scroll down", "key 29 up")

    desktop.until_frame(lambda frame: row_pitch(frame) in (48, 49), trigger=wheel_out)
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (43, 44),
        trigger=lambda: desktop.key("Ctrl+-"),
    )

    desktop.step("zoom grid artwork and keep a separate details level")

    def grid_preview(frame, minimum):
        return any(bytes(FOLDER_RGB) * minimum in frame.row(y)[3 * 235 :] for y in range(80, 205))

    desktop.until_frame(
        lambda frame: grid_preview(frame, 65),
        trigger=lambda: desktop.key("Ctrl+2", "Home"),
    )
    desktop.until_frame(
        lambda frame: grid_preview(frame, 115),
        trigger=lambda: desktop.key("Ctrl+="),
    )
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (43, 44),
        trigger=lambda: desktop.key("Ctrl+1"),
    )
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (48, 49),
        trigger=lambda: desktop.key("Ctrl+0"),
    )
    desktop.key("Ctrl+2", "Ctrl+0", "Ctrl+1")

    desktop.step("keep the loaded thumbnail on the first frame after each grid zoom")
    folder = desktop.home / ".zoom-preview"
    folder.mkdir()
    (folder / "Folder").mkdir()
    preview = bytes((51, 185, 140))
    (folder / "photo.png").write_bytes(fixture_png(tuple(preview)))
    open_path(desktop, folder, listed)

    def artwork(frame, color, width):
        return any(color * width in frame.row(y)[3 * 235 :] for y in range(80, 205))

    desktop.until_frame(
        lambda frame: artwork(frame, preview, 70),
        trigger=lambda: desktop.key("Ctrl+2"),
    )
    enlarged = desktop.until_frame(
        lambda frame: artwork(frame, bytes(FOLDER_RGB), 115),
        trigger=lambda: desktop.key("Ctrl+="),
    )
    assert artwork(enlarged, preview, 100), "zoom-in frame replaced the thumbnail"
    restored = desktop.until_frame(
        lambda frame: (
            artwork(frame, bytes(FOLDER_RGB), 75) and not artwork(frame, bytes(FOLDER_RGB), 115)
        ),
        trigger=lambda: desktop.key("Ctrl+0"),
    )
    assert artwork(restored, preview, 70), "zoom reset frame replaced the thumbnail"
    desktop.key("Ctrl+1")
