"""Verify the embedded Image Viewer applies its persisted transition after a Files restart."""

from pathlib import Path

from files_menu_restart import verify_menu_restart
from files_viewer_motion import STAGE, is_blend
from files_views import verify_view_restart
from visuals import deadline

FIRST = (235, 21, 161)


def verify_restarts(desktop, env, config, source, file_window):
    verify_view_restart(desktop, env, config, source, file_window)
    verify_viewer_restart(desktop, env, config, source, file_window)
    verify_menu_restart(desktop, env, config, source, file_window)


def verify_viewer_restart(desktop, env, config, source, file_window):
    """Open the first image in freshly started Files processes using one distinct config file."""
    folder = desktop.home / ".viewer-navigation"
    assert (folder / "1.png").exists(), "the viewer navigation fixture is missing"
    # Earlier steps installed an explicit image default, which would bypass the embedded viewer.
    mimeapps = Path(env["XDG_CONFIG_HOME"]) / "mimeapps.list"
    held = mimeapps.with_suffix(".held")
    mimeapps.replace(held)

    for transition in ("fade", "none"):
        desktop.step(f"restart Files with the persisted {transition} image transition")
        config.write_text(f"{source}image-viewer {{\n transition = {transition}\n}}\n")

        with file_window(desktop, folder, env, config) as (process, trace, _):
            trace(b"files-presented")
            seen = []

            def opened(frame):
                row = frame.row(frame.height // 2)
                first, last = row.find(bytes(FIRST)) // 3, (row.rfind(bytes(FIRST)) + 3) // 3
                # Listing thumbnails of the same color are narrow; the viewer image is wide.
                present = row.find(bytes(FIRST)) >= 0 and last - first > 100
                # Settled means equal stage bands on both sides of the image.
                bands = (row.find(bytes(STAGE)) // 3, (row.rfind(bytes(STAGE)) + 3) // 3)
                moving = present and abs((first - bands[0]) - (bands[1] - last)) > 4
                centre = frame.pixel(frame.width // 2, frame.height // 2)
                shown = bands[0] >= 0 and is_blend(centre, FIRST)
                seen.append((moving, shown, first, last, bands, frame.width))

                return present and not moving and centre == FIRST

            try:
                with deadline(f"restarted Files did not open the first image with {transition}"):
                    desktop.until_frame(opened, trigger=lambda: desktop.key("Home", "Return"))
            except AssertionError as error:
                error.add_note(
                    f"last frames (moving, blend, first, last, bands, width): {seen[-4:]}"
                )
                raise

            assert not any(moving for moving, *_ in seen), f"{transition} moved the image sideways"
            blended = any(blend for _, blend, *_ in seen)
            assert blended == (transition == "fade"), (
                f"{transition} blend was {blended}: {seen[-4:]}"
            )
            desktop.key("Escape", "Ctrl+w")
            assert process.wait(timeout=5) == 0

    held.replace(mimeapps)
