use super::{Input, Overlay};
use crate::NamedView;
use stilra_wlclient::{
    BUTTON_LEFT, KeyEvent, KeyMods, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

impl SeatHandler for Overlay {
    type Key = ();

    fn seat(&mut self) -> &mut Seat<()> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<()> {
        self.view.as_ref()?.hit(surface)
    }

    fn pointer_event(&mut self, _: (), event: PointerEvent) {
        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
            && self
                .dialog
                .is_some_and(|dialog| dialog.drag.contains(x as i32, y as i32))
            && let Some(window) = self.view.as_ref().and_then(NamedView::window)
            && let Some(seat) = self.seat.wl_seat()
        {
            window.toplevel()._move(seat, self.seat.serial());
            return;
        }

        self.input.push(Input::Pointer(event));
    }

    fn modifiers_changed(&mut self, _: (), mods: KeyMods) {
        self.modifiers = mods;
    }

    fn keyboard_leave(&mut self, _: ()) {
        self.modifiers = KeyMods::NONE;
    }

    fn key_event(&mut self, _: (), event: KeyEvent) {
        self.input.push(Input::Key(event));
    }
}
