use super::State;
use stilra_wlclient::{
    KeyEvent, Scale, ScaleHandler, Seat, SeatHandler, XdgHandler, xdg::Configure,
};

use wayland_client::protocol::wl_surface::WlSurface;

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_registry!(State);
stilra_wlclient::delegate_xdg!(State);
stilra_wlclient::delegate_scaling!(State);
stilra_wlclient::delegate_seat!(State);

impl ScaleHandler for State {
    type Key = ();

    fn scale_changed(&mut self, _: (), _: Scale) {
        self.dirty = true;
    }
}

impl XdgHandler for State {
    type Key = ();

    /// Zero on an axis keeps the current size.
    fn xdg_configure(&mut self, _: (), configure: Configure) {
        if configure.size.width > 0 {
            self.size.0 = configure.size.width as usize;
        }

        if configure.size.height > 0 {
            self.size.1 = configure.size.height as usize;
        }

        self.configured = true;
        self.dirty = true;
    }

    fn xdg_close(&mut self, _: ()) {
        self.done = Some(false);
    }
}

impl SeatHandler for State {
    type Key = ();

    fn seat(&mut self) -> &mut Seat<()> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<()> {
        (surface == self.window.surface()).then_some(())
    }

    fn key_event(&mut self, _: (), event: KeyEvent) {
        self.key(event.key);
    }
}
