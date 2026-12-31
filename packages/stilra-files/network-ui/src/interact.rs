use stilra_app::ui::interact::PointerHit;

use super::{Dialog, Focus, Network, Target, layout::Geometry};

impl Network {
    pub fn hit(&self, geometry: &Geometry, x: i32, y: i32) -> (Option<Focus>, PointerHit<Target>) {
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

impl Target {
    pub fn focus(self) -> Focus {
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
    pub fn activation(&self) -> Option<Target> {
        match self.focus() {
            Focus::Location => Some(Target::Parent),
            Focus::Entries => self.selected.map(Target::Entry),
            Focus::Refresh => Some(Target::Refresh),
            Focus::Guest => Some(Target::Guest),
            Focus::Cancel => Some(Target::Cancel),
            _ => Some(Target::Open),
        }
    }

    // Tabbing through the list must not replace a draft with the first folder.
    pub fn focus_row(&mut self, now: u64) {
        if self.enabled(Focus::Entries) {
            let index = *self.selected.get_or_insert(0);
            self.scroll.reveal(index, now);
        }
    }

    pub fn step(&mut self, delta: isize, now: u64) {
        if self.enabled(Focus::Entries) {
            let last = self.entries.len() - 1;
            let index = match self.selected {
                Some(index) => index.saturating_add_signed(delta).min(last),
                None if delta == isize::MAX => last,
                None => 0,
            };
            self.select(index, now);
        }
    }

    pub fn target(&self, geometry: &Geometry, x: i32, y: i32) -> Option<Target> {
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

    pub fn scroll_pointer(
        &mut self,
        event: stilra_app::wl::PointerEvent,
        geometry: &Geometry,
    ) -> bool {
        use stilra_app::{
            ui::{Rect, scroll::thumb::Drag},
            wl::{BUTTON_LEFT, PointerEvent},
        };

        if !self.enabled(Focus::Entries) || self.scroll.max() == 0 {
            self.scrollbar_drag = None;
            return false;
        }
        let track = geometry.track();
        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
        {
            let hit = Rect::new(track.x - 6, track.y, track.width + 12, track.height);
            if hit.contains(x as i32, y as i32) {
                self.scrollbar_drag =
                    Drag::begin(track, self.scroll.offset(), self.scroll.max(), y as i32);
                self.pointer = Default::default();
                self.scroll_feed = Default::default();
            }
        }
        let Some(drag) = self.scrollbar_drag else {
            return false;
        };
        if let Some((_, y)) = event.position() {
            let offset = drag.offset(track, self.scroll.max(), y as i32);
            self.scroll.feed(|s| s.jump(f64::from(offset)));
        }
        if matches!(
            event,
            PointerEvent::Leave
                | PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed: false,
                    ..
                }
        ) {
            self.scrollbar_drag = None;
        }
        true
    }
}
