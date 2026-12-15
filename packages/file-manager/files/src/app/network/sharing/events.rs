//! Route Files' keyboard and pointer events to the popover.
use super::Hit;
use crate::app::App;
use stilra_app::{
    ui::interact::PointerHit,
    wl::{KeyEvent, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

fn cursor(hit: PointerHit<Hit>) -> PointerHit<()> {
    match hit {
        PointerHit::Text => PointerHit::Text,
        PointerHit::Action(Hit::Outside) | PointerHit::None => PointerHit::None,
        PointerHit::Action(_) => PointerHit::Action(()),
        _ => PointerHit::None,
    }
}

impl App {
    pub(in crate::app::network) fn refresh_sharing_cursor(&mut self) {
        if self.seat.pointer_focus() != Some(crate::app::window::Role::Main) {
            return;
        }
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let (x, y) = self.seat.position();
        let hit = dialog.hit(
            &mut self.text,
            scale,
            self.layout.dialog,
            (x as i32, y as i32),
        );
        dialog.pointer.track(hit.action(), monotonic_ns());
        self.set_network_cursor(cursor(hit));
    }

    pub(in crate::app::network) fn sharing_key(&mut self, event: KeyEvent) {
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let effect = dialog.key(&mut self.text, scale, self.layout.dialog, event);
        self.sharing_effect(effect);
        self.refresh_sharing_cursor();
    }

    pub(in crate::app::network) fn sharing_pointer(&mut self, event: PointerEvent) {
        let scale = self.window.target.scale();
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let (hit, changed, effect) =
            dialog.pointer(&mut self.text, scale, self.layout.dialog, event);
        if event.position().is_some() {
            self.set_network_cursor(cursor(hit));
        }
        if changed || effect.is_some() {
            self.sharing_effect(effect);
            self.refresh_sharing_cursor();
        }
    }
}
