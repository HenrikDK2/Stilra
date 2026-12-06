//! Wayland seat events for the lock screen.

use super::{App, Stage};
use stilra_wlclient::{
    KeyEvent, KeyMods, OutputId, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

impl SeatHandler for App {
    type Key = OutputId;

    fn seat(&mut self) -> &mut Seat<OutputId> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<OutputId> {
        self.screens.hit(surface)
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

    fn pointer_event(&mut self, output: OutputId, event: PointerEvent) {
        if self.stage == Stage::Ready
            && self.seat.keyboard_focus() == Some(output)
            && self.painting.text_pointer(&mut self.secret, event)
        {
            self.redraw();
        }
    }

    fn keyboard_leave(&mut self, _: OutputId) {
        self.secret.stop_caret();
        self.redraw();
    }
}
