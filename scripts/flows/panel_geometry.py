"""Rail status group positions, mirroring `widgets/status.rs` (docs/design/panel/dashboard.md)."""

# Clock (48 px, 12 px from the bottom), 8 px gap, 6 px card padding, 24 px chevron row.
CLOCK_TOP_FROM_BOTTOM = 12 + 48
CARD_PADDING = 6
CHEVRON_HEIGHT = 24
# Chevron separator: 4 px above the chevron row, 3 px below the cell above it.
CHEVRON_SEPARATOR = 7
CELL = 28
CELL_PITCH = 30
# Divider between the network and level groups, on top of the cell gap.
GROUP_DIVIDER = 5
CENTER_X = 36


def chevron_center(height):
    """Center of the dashboard chevron row."""
    top = height - CLOCK_TOP_FROM_BOTTOM - 8 - CARD_PADDING - CHEVRON_HEIGHT

    return CENTER_X, top + CHEVRON_HEIGHT // 2


def level_center(height, index):
    """Center of the `index`-th cell above the chevron, counting from 0.

    Level cells (volume, brightness, media, battery, notifications) sit directly above
    the chevron row; the network group lies above them behind one divider.
    """
    chevron_top = chevron_center(height)[1] - CHEVRON_HEIGHT // 2
    bottom = chevron_top - CHEVRON_SEPARATOR - CELL_PITCH * index

    return CENTER_X, bottom - CELL // 2


def network_center(height, levels, index):
    """Center of the `index`-th network cell above the divider; `levels` level cells exist."""
    chevron_top = chevron_center(height)[1] - CHEVRON_HEIGHT // 2
    bottom = chevron_top - CHEVRON_SEPARATOR - CELL_PITCH * levels - GROUP_DIVIDER
    bottom -= CELL_PITCH * index

    return CENTER_X, bottom - CELL // 2
