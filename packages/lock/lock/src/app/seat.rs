//! Wayland seat events for the lock screen.

use super::App;
use stilra_wlclient::{
    KeyEvent, KeyMods, OutputId, Seat, SeatHandler, wayland_client::protocol::wl_surface::WlSurface,
};

impl SeatHandler for App {
    type Key = OutputId;

    fn seat(&mut self) -> &mut Seat<OutputId> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<OutputId> {
        self.screens
            .iter()
            .find(|(_, screen)| screen.surface() == surface)
            .map(|(id, _)| *id)
    }

    fn key_event(&mut self, _: OutputId, event: KeyEvent) {
        self.type_key(event);
    }

    fn modifiers_changed(&mut self, _: OutputId, mods: KeyMods) {
        if self.caps != mods.caps() {
            self.caps = mods.caps();
            self.redraw();
        }
    }
}
