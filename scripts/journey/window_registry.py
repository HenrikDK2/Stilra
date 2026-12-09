"""The window-interaction journey cases added beside `windows`, by name."""

import window_handle_damage
import window_move_trails

WINDOW_CASES = {
    "window-handle-damage": window_handle_damage.handle_damage,
    "window-move-trails": window_move_trails.move_trails,
}
