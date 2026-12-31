//! Rail pointer input: delegates to `panel-input`.

use super::SurfaceKey;
use crate::State;
pub(super) use panel_input::rail::{activate_rail, middle_click};
use stilra_wlclient::PointerEvent;

impl State {
    pub(super) fn dock_origin(&mut self, key: SurfaceKey, event: PointerEvent) -> Option<u64> {
        let screen = self.screens.get_mut(key.output)?;
        panel_input::rail::dock_origin(screen, key.popup, event, &self.desktop)
    }

    pub(super) fn rail_pointer(&mut self, key: SurfaceKey, event: PointerEvent) -> bool {
        let position = self.seat.position();
        let serial = self.seat.serial();
        let press_serial = self.seat.press_serial();
        let Some(screen) = self.screens.get_mut(key.output) else {
            return false;
        };
        panel_input::rail::rail_pointer(screen, key.popup, position, serial, press_serial, event)
    }
}
