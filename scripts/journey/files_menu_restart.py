"""Verify Files restores a configured background menu order after a full restart."""

from files_drag_trash import click
from files_views import CARD
from visuals import deadline

CLICK = (900, 600)
SCALE = 1.15


def verify_menu_restart(desktop, env, config, source, file_window):
    """Start Files twice with one explicit config that lists the same actions in opposite order."""
    folder = desktop.home / ".viewer-navigation"
    rows = {}

    for order in (("new-folder", "terminal"), ("terminal", "new-folder")):
        desktop.step(f"restart Files with the background menu ordered {' then '.join(order)}")
        menu = f"files {{\n menu {{\n  background = {' '.join(order)}\n }}\n"
        config.write_text(source.replace("files {\n", menu, 1))

        with file_window(desktop, folder, env, config) as (process, trace, _):
            trace(b"files-presented")
            x, y = CLICK
            click(desktop, x, y, "right")
            line = trace(b"files-menu-ready", b"child=false")
            logical_width = int(line.split(b"width=")[1].split()[0])
            logical_height = int(line.split(b"height=")[1].split()[0])
            sample = (x + 22, y + 55)

            with deadline("Files background menu did not render after the restart"):
                frame = desktop.until_frame(lambda shot: shot.pixel(*sample) == CARD)

            # Two rows: 8 px of shadow, 16 px of insets and a separator before Open in terminal.
            gap = 8 * (order[1] == "terminal")
            pitch = (logical_height - 24 - gap) // 2
            tops = {order[0]: 12, order[1]: 12 + pitch + gap}

            for name, top in tops.items():
                rect = (x + 16, y + round(top * SCALE), round((logical_width - 32) * SCALE))
                rows.setdefault(name, []).append(frame.crop(*rect, round(pitch * SCALE)))

            desktop.key("Escape", "Ctrl+w")
            assert process.wait(timeout=5) == 0

    config.write_text(source)
    (folder_a, folder_b), (terminal_a, terminal_b) = rows["new-folder"], rows["terminal"]
    same = max(folder_a.max_difference(folder_b), terminal_a.max_difference(terminal_b))
    cross = min(folder_a.max_difference(terminal_a), folder_b.max_difference(terminal_b))
    assert same < cross, f"restored order moved the rows: same {same}, different {cross}"
    assert cross > 40, f"menu rows look alike: {cross}"
