use stilra_app::{
    ui::interact::PointerHit,
    wl::{BUTTON_LEFT, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

use super::{App, Dialog, Focus, Network, Target, layout::Geometry};

impl Network {
    pub(super) fn hit(
        &self,
        geometry: &Geometry,
        x: i32,
        y: i32,
    ) -> (Option<Focus>, PointerHit<Target>) {
        let Some(dialog) = self.active.browse() else {
            return (None, PointerHit::None);
        };
        if dialog.scrollbar_drag.is_some() {
            return (None, PointerHit::Grabbing);
        }
        if let Some(field) = self.field_at(geometry, x, y) {
            return (Some(field), PointerHit::Text);
        }
        let target = dialog.target(geometry, x, y);
        (
            target.map(Target::focus),
            target.map_or(PointerHit::None, PointerHit::Action),
        )
    }
}

impl App {
    pub(in crate::app::network) fn set_network_cursor<T>(&mut self, hit: PointerHit<T>) {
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
    pub(in crate::app) fn refresh_network_cursor(&mut self, now: u64) {
        if self.seat.pointer_focus() != Some(crate::app::window::Role::Main) {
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

    pub(in crate::app) fn network_pointer(&mut self, event: PointerEvent) -> bool {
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

        let dialog = self.network.active.browse().expect("network dialog");
        let geometry = Geometry::for_dialog(self.layout.dialog, dialog);
        if self.network_scroll(event, &geometry) {
            return true;
        }

        if matches!(event, PointerEvent::Scroll { .. }) {
            let dialog = self.network.active.browse_mut().expect("network dialog");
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
        let dialog = self.network.active.browse_mut().expect("network dialog");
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
            let dialog = self.network.active.browse_mut().expect("network dialog");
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

impl Target {
    fn focus(self) -> Focus {
        match self {
            Self::Parent => Focus::Location,
            Self::Refresh => Focus::Refresh,
            Self::Entry(_) => Focus::Entries,
            Self::Guest => Focus::Guest,
            Self::Cancel => Focus::Cancel,
            Self::Open => Focus::Open,
        }
    }
}

impl Dialog {
    pub(super) fn target(&self, geometry: &Geometry, x: i32, y: i32) -> Option<Target> {
        let buttons = [
            (geometry.back, Target::Parent),
            (geometry.refresh, Target::Refresh),
            (geometry.actions[0], Target::Cancel),
            (geometry.actions[1], Target::Open),
        ];

        if let Some((_, target)) = buttons
            .into_iter()
            .find(|(area, target)| area.contains(x, y) && self.enabled(target.focus()))
        {
            return Some(target);
        }

        if let Some(auth) = &self.authentication {
            return (self.enabled(Focus::Guest) && auth.guest_area(geometry).contains(x, y))
                .then_some(Target::Guest);
        }

        if !self.enabled(Focus::Entries) || !geometry.list.contains(x, y) {
            return None;
        }

        self.scroll
            .row_at(y - geometry.list.y)
            .filter(|&index| geometry.row(self.scroll.row_top(index)).contains(x, y))
            .map(Target::Entry)
    }
}
