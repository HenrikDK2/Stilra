//! Right click and scroll: delegates to `panel-input`.

use super::SurfaceKey;
use crate::State;

impl State {
    pub(super) fn secondary_click(&mut self, key: SurfaceKey) {
        if let Some(screen) = self.screens.get_mut(key.output) {
            panel_input::pointer::secondary_click(screen, key.popup);
        }
    }

    pub(super) fn scroll(&mut self, key: SurfaceKey, event: stilra_wlclient::PointerEvent) {
        if let Some(screen) = self.screens.get_mut(key.output) {
            panel_input::pointer::scroll(
                screen,
                key.popup,
                self.seat.position(),
                &mut self.live,
                event,
            );
        }
    }
}
