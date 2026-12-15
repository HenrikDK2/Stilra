use stilra_app::{
    ui::interact::PointerHit,
    wl::{BUTTON_LEFT, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

use super::{App, Dialog, Focus, Target, layout::Geometry};

impl App {
    pub(in crate::app) fn network_pointer(&mut self, event: PointerEvent) -> bool {
        if !self.network.open() {
            return false;
        }

        if let Some((x, y)) = event.position() {
            self.input.at = (x as i32, y as i32);
        }

        if self.network.sharing.is_some() {
            self.sharing_pointer(event);
            return true;
        }

        let dialog = self.network.dialog.as_ref().expect("network dialog");
        let geometry = Geometry::for_dialog(self.layout.full, dialog);
        if self.network_scroll(event, &geometry) {
            return true;
        }

        if matches!(event, PointerEvent::Scroll { .. }) {
            let dialog = self.network.dialog.as_mut().expect("network dialog");
            let (x, y) = self.input.at;

            if dialog.enabled(Focus::Entries) && geometry.list.contains(x, y) {
                dialog.scroll.feed(|scroll| {
                    dialog.scroll_feed.apply(scroll, event);
                });
                self.invalidate();
            }

            return true;
        }

        let field = event
            .position()
            .and_then(|(x, y)| self.network.field_at(&geometry, x as i32, y as i32));
        let dialog = self.network.dialog.as_mut().expect("network dialog");
        let hit = if field.is_some() {
            PointerHit::Text
        } else {
            event
                .position()
                .and_then(|(x, y)| dialog.target(&geometry, x as i32, y as i32))
                .map_or(PointerHit::None, PointerHit::Action)
        };
        let now = monotonic_ns();
        let (changed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                if pressed {
                    let focus = field.or_else(|| hit.action().map(Target::focus));
                    dialog.focus.pointer(focus.map(|focus| focus as usize), now);
                    if let Some(Target::Location(index)) = hit.action() {
                        dialog.navigation.select(index);
                    }
                }
                dialog.pointer.button(hit, pressed, now)
            }
            _ => (dialog.pointer.track(hit.action(), now), None),
        };

        if event.position().is_some() {
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                stilra_app::pointer::shape(hit),
            );
        }

        let edited = self.network.field_pointer(&mut self.text, event);

        if let Some(target) = activated {
            self.network_action(target);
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
            Self::Parent | Self::Location(_) => Focus::Location,
            Self::Manual => Focus::Manual,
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
            (geometry.manual, Target::Manual),
            (geometry.refresh, Target::Refresh),
            (geometry.actions[0], Target::Cancel),
            (geometry.actions[1], Target::Open),
        ];

        if let Some((_, target)) = buttons
            .into_iter()
            .find(|(area, target)| self.enabled(target.focus()) && area.contains(x, y))
        {
            return Some(target);
        }

        if let Some(auth) = &self.authentication {
            return (self.enabled(Focus::Guest) && auth.guest_area(geometry).contains(x, y))
                .then_some(Target::Guest);
        }

        if self.manual {
            return (self.enabled(Focus::Location) && geometry.back.contains(x, y))
                .then_some(Target::Parent);
        }
        if self.enabled(Focus::Location)
            && let Some(index) = self.navigation.hit(&self.location, x, y)
        {
            return Some(Target::Location(index));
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
