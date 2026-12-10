"""The window-interaction journey cases added beside `windows`, by name."""

import device_loss_foreign
import hidden_commit
import window_handle_damage
import window_move_trails

WINDOW_CASES = {
    "device-loss-foreign": device_loss_foreign.foreign,
    "hidden-commit": hidden_commit.hidden_commit,
    "window-handle-damage": window_handle_damage.handle_damage,
    "window-move-trails": window_move_trails.move_trails,
}
