"""Verify Files details rows and tiles through real input and frames."""

from files_fixture import FOLDER_RGB
from visuals import field_caret


SELECTION = (43, 82, 125)
RULE = (113, 90, 139)


def edit_path(desktop, trace, focus):
    desktop.step("see the Files location caret, focus border and selection")
    bounds = (0, 0, 1450, 78)

    def find_caret(frame):
        return field_caret(frame, focus)

    before = desktop.until_frame(
        lambda frame: find_caret(frame.crop(*bounds)) is not None,
        trigger=lambda: desktop.key("Ctrl+l"),
    ).crop(*bounds)
    initial = find_caret(before)
    typed = desktop.until_frame(
        lambda frame: (caret := find_caret(frame.crop(*bounds))) is not None and caret > initial,
        trigger=lambda: desktop.text("W"),
    ).crop(*bounds)
    caret = find_caret(typed)
    desktop.region(
        bounds,
        lambda frame: find_caret(frame) is None and focus * 32 in frame.data,
    )
    trace(b"files-caret-idle")
    desktop.region(bounds, lambda frame: find_caret(frame) == caret)
    desktop.until_frame(
        lambda frame: bytes(SELECTION) * 32 in frame.crop(*bounds).data,
        trigger=lambda: desktop.key("Shift+Home"),
    )

    def cut():
        desktop.key("Ctrl+x")
        trace(b"files-clipboard set")

    desktop.until_frame(
        lambda frame: (
            focus * 32 in (pixels := frame.crop(*bounds).data)
            and bytes(SELECTION) * 32 not in pixels
        ),
        trigger=cut,
    )
    desktop.until_frame(
        lambda frame: find_caret(frame.crop(*bounds)) == caret,
        trigger=lambda: desktop.key("Ctrl+v"),
    )
    desktop.key("Escape")


def inspect_views(desktop, trace):
    def show_grid():
        desktop.key("Ctrl+2", "Home")
        trace(b"files-tile-symbols-ready")

    desktop.step("see selection bands and separators across the details view")
    bounds = (0, 0, 1000, 445)
    list_frame = desktop.until_frame(
        lambda frame: frame.pixel(600, 114) == SELECTION,
        trigger=lambda: desktop.key("Home"),
    ).crop(*bounds)
    row_rules = [y for y in range(124, 245) if list_frame.pixel(600, y) == RULE]

    desktop.step("see one grid highlight behind folder art and filename")
    grid_frame = desktop.until_frame(
        lambda frame: (
            frame.pixel(600, 114) != SELECTION
            and bytes(SELECTION) * 32 in frame.crop(235, 65, 690, 145).data
        ),
        trigger=show_grid,
    ).crop(*bounds)
    top = next(y for y in range(65, 145) if bytes(SELECTION) * 32 in grid_frame.row(y)[705:])
    icon_line = top + 50
    left = next(x for x in range(235, 560) if grid_frame.pixel(x, top + 14) == SELECTION)

    assert len(row_rules) >= 3, row_rules
    assert all(list_frame.pixel(850, y) == RULE for y in row_rules)
    assert list_frame.pixel(850, 114) == SELECTION
    assert grid_frame.pixel(left + 18, icon_line) == SELECTION
    assert grid_frame.pixel(left + 18, top + 124) == SELECTION
    assert grid_frame.pixel(left + 18, top + 154) != SELECTION
    assert bytes(FOLDER_RGB) * 55 in grid_frame.row(icon_line)
    desktop.key("Ctrl+1")
