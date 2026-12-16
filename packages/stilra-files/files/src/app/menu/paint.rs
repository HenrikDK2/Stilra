use stilra_app::{
    Size,
    ui::{Rect, Text, Widgets, icon::Icons, interact::PointerHit, widgets::Menu},
    wl::{BUTTON_LEFT, Error, PointerEvent},
};

use super::{
    super::{theme::Settings, window::Window},
    MenuKind, PopupMenu,
};

/// Scroll input state and the motion preference as of the last paint.
#[derive(Default)]
pub(super) struct MenuScroll {
    pub(super) feed: stilra_app::ScrollFeed,
    pub(super) animate: bool,
}

impl PopupMenu {
    pub fn pointer(&mut self, event: PointerEvent, hidden: bool) -> (PointerHit<usize>, bool) {
        if matches!(event, PointerEvent::Scroll { .. }) {
            self.scroll(event, hidden);

            return (PointerHit::None, false);
        }

        self.hover(event.position().map(|(x, y)| (x as i32, y as i32)), hidden);
        let target = self.stack.hit().filter(|&index| {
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
            self.stack.top_mut().feedback.button(hit, pressed, now)
        } else {
            (self.stack.top_mut().feedback.track(target, now), None)
        };

        if changed {
            self.damage.add(self.area);
        }

        (hit, activated.is_some())
    }

    /// Wheel or touchpad frame over a menu taller than its surface. The glide starts at the
    /// next paint, which this requests by damaging the menu.
    fn scroll(&mut self, event: PointerEvent, hidden: bool) {
        self.stack
            .view()
            .set_frame(stilra_sys::time::monotonic_ns(), self.scroll.animate);
        let feed = &mut self.scroll.feed;
        let apply = |scroller: &mut stilra_app::ui::scroll::Scroller| {
            feed.apply(scroller, event);
        };

        let moved = if matches!(self.data.kind, MenuKind::OpenWith) {
            let count = self.open_with.items(self.keyboard_focus.is_some()).len();
            self.stack
                .view()
                .scroll_list(self.area.inset(Menu::POPUP_ROW_INSET), count, apply)
        } else {
            let rows = self.data.declaration(hidden).rows();
            self.stack
                .view()
                .scroll_popup(self.area, rows.len(), |index| rows.at(index).1, apply)
        };

        if moved || self.stack.view().scroll_animating() {
            self.damage.add(self.area);
        }
    }

    pub fn hover(&mut self, at: Option<(i32, i32)>, hidden: bool) {
        let changed = if matches!(self.data.kind, MenuKind::OpenWith) {
            {
                let area = self.rows();
                self.stack.view().hover_item(area, at)
            }
        } else {
            let rows = self.data.declaration(hidden).rows();
            self.stack
                .view()
                .hover_popup(self.area, at, rows.len(), |index| rows.at(index).1)
        };

        if changed {
            self.damage.add(self.area);
        }
    }

    pub(super) fn rows(&self) -> Rect {
        self.area.inset(Menu::POPUP_ROW_INSET)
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

        let now = stilra_sys::time::monotonic_ns();
        self.scroll.animate = settings.animations == super::super::theme::Animations::On;
        self.stack.view().set_frame(now, self.scroll.animate);
        let (scrolled, scrolling) = self.stack.view().scroll_tick();

        if scrolled {
            self.damage.add(self.area);
        }

        if self.configured && !self.damage.is_empty() {
            let area = self.area;
            let size = Size::new(area.width as u32, area.height as u32);
            let sample = self.motion.sample(now);
            let stack = &mut self.stack;
            let feedback = stack.top().feedback;
            stack.view().pointer_feedback(feedback, sample);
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
                        &stack.top().feedback,
                        now,
                        self.role.surface(),
                        &window.shell.queue,
                    );
                    // A glide asks for frames until it settles; a resting menu asks for none.
                    self.motion
                        .keep(scrolling, self.role.surface(), &window.shell.queue);

                    if let Some(chooser) = chooser.as_deref() {
                        stack
                            .view()
                            .paint_context(brush, area, chooser, Some(icons));
                    } else {
                        stack.paint(brush, area, Some(icons), &rows, sample);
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
