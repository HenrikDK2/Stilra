"""The window-interaction journey cases added beside `windows`, by name."""

import device_loss_foreign
import window_handle_damage
import window_move_trails

WINDOW_CASES = {
    "device-loss-foreign": device_loss_foreign.foreign,
    "window-handle-damage": window_handle_damage.handle_damage,
    "window-move-trails": window_move_trails.move_trails,
}
