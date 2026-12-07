use stilra_app::{
    Size,
    ui::{Rect, Text, Widgets, icon::Icons, interact::PointerHit},
    wl::{BUTTON_LEFT, Error, PointerEvent},
};

use super::{
    super::{theme::Settings, window::Window},
    MenuKind, PopupMenu,
};

impl PopupMenu {
    pub fn pointer(&mut self, event: PointerEvent, hidden: bool) -> (PointerHit<usize>, bool) {
        if matches!(event, PointerEvent::Scroll { .. }) {
            return (PointerHit::None, false);
        }

        self.hover(event.position().map(|(x, y)| (x as i32, y as i32)), hidden);
        let target = self.model.hovered_action().filter(|&index| {
            !matches!(self.data.kind, MenuKind::OpenWith) || self.open_with.row_is_action(index)
        });
        let hit = target.map_or(PointerHit::None, PointerHit::Action);
        let now = stilra_sys::time::monotonic_ns();

        let (changed, activated) = if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            ..
        } = event
        {
            self.feedback.button(hit, pressed, now)
        } else {
            (self.feedback.track(target, now), None)
        };

        if changed {
            self.damage.add(self.area);
        }

        (hit, activated.is_some())
    }

    pub fn hover(&mut self, at: Option<(i32, i32)>, hidden: bool) {
        let changed = if matches!(self.data.kind, MenuKind::OpenWith) {
            self.model.hover_item(self.rows(), at)
        } else {
            let rows = self.data.declaration(hidden).rows();
            self.model
                .hover_popup(self.area, at, rows.len(), |index| rows.at(index).1)
        };

        if changed {
            self.damage.add(self.area);
        }
    }

    pub(super) fn rows(&self) -> Rect {
        self.area.inset(8)
    }

    pub fn paint(
        &mut self,
        window: &Window,
        text: &mut Text,
        settings: &Settings,
        icons: &mut Icons,
    ) -> Result<(), Error> {
        if self.motion.frame_due() {
            self.damage.add(self.area);
        }

        if self.configured && !self.damage.is_empty() {
            let area = self.area;
            let size = Size::new(area.width as u32, area.height as u32);
            let model = &mut self.model;
            let now = stilra_sys::time::monotonic_ns();
            model.pointer_feedback(self.feedback, self.motion.sample(now));
            let chooser = matches!(self.data.kind, MenuKind::OpenWith)
                .then(|| self.open_with.items(self.keyboard_focus.is_some()));
            let rows = self.data.declaration(settings.hidden).rows();
            self.buffer.paint_frosted_widgets(
                (self.role.surface(), size),
                (&window.shell.shm, &window.shell.queue),
                (
                    &mut self.damage,
                    Widgets::new(text, &settings.look.theme, &mut self.shapes),
                ),
                (&window.frost, &mut self.frost_region),
                |brush| {
                    self.motion.present(
                        &self.feedback,
                        now,
                        self.role.surface(),
                        &window.shell.queue,
                    );

                    if let Some(chooser) = chooser.as_deref() {
                        brush.popover(area, 12, false);
                        model.paint(brush, area.inset(8), chooser);
                    } else {
                        model.paint_popup(brush, area, Some(icons), rows.len(), |index| {
                            rows.at(index).1
                        });
                    }
                },
            )?;
        }

        if let Some(child) = self.child.as_mut() {
            child.paint(window, text, settings, icons)?;
        }

        Ok(())
    }
}
