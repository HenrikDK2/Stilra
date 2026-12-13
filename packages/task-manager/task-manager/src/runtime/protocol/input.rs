use super::Client;
use crate::{Hit, runtime::hover_rows};
use stilra_app::{
    ui::interact::{PointerHit, ResizeCursor},
    wl::{
        self, KeyEvent, KeyMods, PointerEvent, Seat, SeatHandler,
        wayland_client::protocol::wl_surface::WlSurface,
    },
};

impl Client {
    fn title_press(&mut self) {
        let now = self.seat.button_time();
        if self
            .title
            .last_press
            .replace(now)
            .is_some_and(|then| now.wrapping_sub(then) <= 500)
        {
            self.title.last_press = None;
            if self.title.maximized {
                self.window.toplevel().unset_maximized();
            } else {
                self.window.toplevel().set_maximized();
            }
        } else if let Some(seat) = self.seat.wl_seat() {
            self.window.toplevel()._move(seat, self.seat.serial());
        }
    }
}

impl SeatHandler for Client {
    type Key = ();
    fn seat(&mut self) -> &mut Seat<()> {
        &mut self.seat
    }
    fn focus_key(&self, surface: &WlSurface) -> Option<()> {
        (surface == self.window.surface()).then_some(())
    }
    fn pointer_event(&mut self, _: (), event: PointerEvent) {
        if let PointerEvent::Button {
            button: wl::BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
            && self.app.menu.is_none()
            && self.app.dialog.is_none()
            && y < f64::from(self.app.layout.search.center().1 * 2)
            && self.app.hit(x as i32, y as i32) == Hit::None
        {
            self.title_press();
            return;
        }
        if matches!(event, PointerEvent::Button { .. }) {
            self.target.request_input_repaint();
        }
        let row_motion = !self.dirty
            && matches!(
                event,
                PointerEvent::Enter { .. } | PointerEvent::Move { .. } | PointerEvent::Leave
            )
            && !self.app.performance.active
            && self.app.pressed == Hit::None
            && self.app.menu.is_none()
            && self.app.dialog.is_none()
            && !self.app.query.pointer_dragging();
        let hover = self.app.hover;
        let inspected = self.app.performance.inspected;
        self.app.pointer_event(event, &mut self.text);
        if matches!(event, PointerEvent::Move { .. })
            && hover == self.app.hover
            && inspected == self.app.performance.inspected
            && !matches!(self.app.pressed, Hit::Divider(_))
            && !self.app.query.pointer_dragging()
        {
            return;
        }
        self.update_cursor();
        if row_motion && self.app.request.is_none() {
            let rows = hover_rows(&self.app.layout, hover, self.app.hover);
            if !rows.is_empty() {
                self.hover_rows = self.hover_rows.union(rows);
                return;
            }
        }
        self.handle();
    }
    fn key_event(&mut self, _: (), event: KeyEvent) {
        if !event.repeated {
            self.target.request_input_repaint();
        }
        if self.app.focus == Hit::Search
            && !matches!(self.app.pressed, Hit::Divider(_))
            && let Some(clipboard) = &mut self.clipboard
            && clipboard.key(
                &self.shell.queue,
                self.seat.serial(),
                &mut self.app.query,
                event,
                true,
            )
        {
            self.app.open_search();
            self.app.rebuild(true);
            self.dirty = true;
            return;
        }
        self.app.key_event(event);
        self.update_cursor();
        self.handle();
    }
    fn modifiers_changed(&mut self, _: (), mods: KeyMods) {
        self.app.mods = mods;
    }
    fn keyboard_leave(&mut self, _: ()) {
        self.app.mods = KeyMods::NONE;
        self.dirty |= self.app.cancel_press();
        if self.app.menu.is_some() {
            self.dirty = true;
            self.app.dismiss();
        }
        self.update_cursor();
    }
}

impl Client {
    fn update_cursor(&mut self) {
        let hit = match self.app.hover {
            Hit::Divider(_) => PointerHit::Resize(ResizeCursor::Horizontal),
            Hit::Search => PointerHit::Text,
            hit if self.app.enabled(hit) => PointerHit::Action(hit),
            _ => PointerHit::None,
        };
        self.seat.set_pointer_cursor(
            self.cursor.as_ref(),
            &self.shell.queue,
            stilra_app::pointer::shape(hit),
        );
    }
}
