use stilra_app::{
    ui::interact::PointerHit,
    wl::{BUTTON_LEFT, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

use files_app_state::{App, Host};

use super::{
    Focus, Target, input::NetworkInputImpl, layout::Geometry, scroll::NetworkScrollImpl,
    sharing::SharingImpl,
};
use crate::input::dialog_move::DialogMoveImpl;

pub trait NetworkPointerImpl {
    fn set_network_cursor<T>(&mut self, hit: PointerHit<T>);
    fn refresh_network_cursor(&mut self, now: u64);
    fn network_pointer(&mut self, event: PointerEvent) -> bool;
}

impl<D: Host> NetworkPointerImpl for App<D> {
    fn set_network_cursor<T>(&mut self, hit: PointerHit<T>) {
        let cursor = self
            .modal_cursor()
            .unwrap_or_else(|| stilra_app::pointer::shape(hit));
        self.seat.set_pointer_cursor(
            self.window.cursor_shapes.as_ref(),
            &self.window.shell.queue,
            cursor,
        );
    }

    // Listing, clipboard and validation changes can replace a stationary hit.
    // Re-evaluate without synthesizing input or moving keyboard focus.
    fn refresh_network_cursor(&mut self, now: u64) {
        if self.seat.pointer_focus() != Some(files_app_state::window::Role::Main) {
            return;
        }
        let Some(dialog) = self.network.active.browse() else {
            self.refresh_sharing_cursor();
            return;
        };
        let (x, y) = self.seat.position();
        let geometry = Geometry::for_dialog(self.layout.dialog, dialog);
        let (_, hit) = self.network.hit(&geometry, x as i32, y as i32);
        if let Some(dialog) = self.network.active.browse_mut() {
            dialog.pointer.track(hit.action(), now);
        }
        self.set_network_cursor(hit);
    }

    fn network_pointer(&mut self, event: PointerEvent) -> bool {
        if !self.network.open() {
            return false;
        }

        if let Some((x, y)) = event.position() {
            self.input.at = (x as i32, y as i32);
        }

        if self.network.active.sharing().is_some() {
            self.sharing_pointer(event);
            return true;
        }

        let Some(dialog) = self.network.active.browse() else {
            return true;
        };
        let geometry = Geometry::for_dialog(self.layout.dialog, dialog);
        if self.network_scroll(event, &geometry) {
            return true;
        }

        if matches!(event, PointerEvent::Scroll { .. }) {
            let Some(dialog) = self.network.active.browse_mut() else {
                return true;
            };
            let (x, y) = self.input.at;

            if dialog.enabled(Focus::Entries) && geometry.list.contains(x, y) {
                dialog.scroll.feed(|scroll| {
                    dialog.scroll_feed.apply(scroll, event);
                });
                self.invalidate();
            }

            return true;
        }

        let (focus, hit) = event.position().map_or((None, PointerHit::None), |(x, y)| {
            self.network.hit(&geometry, x as i32, y as i32)
        });
        let Some(dialog) = self.network.active.browse_mut() else {
            return true;
        };
        let now = monotonic_ns();
        let (changed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                if pressed {
                    dialog.focus.pointer(focus.map(|focus| focus as usize), now);
                }
                dialog.pointer.button(hit, pressed, now)
            }
            _ => (dialog.pointer.track(hit.action(), now), None),
        };

        if event.position().is_some() {
            self.set_network_cursor(hit);
        }

        let edited = self.network.field_pointer(&mut self.text, event);

        if let Some(target) = activated {
            let Some(dialog) = self.network.active.browse_mut() else {
                return true;
            };
            if let Target::Entry(index) = target
                && dialog.entries[index].location.is_share()
            {
                dialog.select(index, now);
            } else {
                self.network_action(target);
            }
        }

        if changed
            || edited
            || activated.is_some()
            || matches!(event, PointerEvent::Button { pressed: true, .. })
        {
            self.invalidate();
        }

        true
    }
}
