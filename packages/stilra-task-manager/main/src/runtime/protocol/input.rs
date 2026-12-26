use super::Client;
use crate::{Hit, runtime::hover_rows};
use stilra_app::{
    text_field::Paste,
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
        let memory = self.app.memory_tooltip();
        let hover = self.app.hover;
        let inspected = self.app.performance.inspected;
        self.app.pointer_event(event, &mut self.text);
        if matches!(event, PointerEvent::Move { .. })
            && hover == self.app.hover
            && memory == self.app.memory_tooltip()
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
            && self.app.pressed == Hit::None
            && let Some(clipboard) = &mut self.clipboard
            && clipboard.key(
                &self.shell.queue,
                self.seat.serial(),
                &mut self.app.query,
                event,
                true,
            )
        {
            self.refresh_clipboard_query(None);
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
    // A clipboard key may edit immediately or start an asynchronous receive.
    pub(super) fn refresh_clipboard_query(&mut self, received: Option<&Paste>) {
        if self.app.refresh_clipboard_query(received) {
            self.update_cursor();
            self.dirty = true;
        }
    }

    fn update_cursor(&mut self) {
        self.seat.set_pointer_cursor(
            self.cursor.as_ref(),
            &self.shell.queue,
            stilra_app::pointer::shape(self.app.cursor_hit()),
        );
    }
}

impl crate::App {
    fn refresh_clipboard_query(&mut self, received: Option<&Paste>) -> bool {
        if self.focus != Hit::Search
            || self.pressed != Hit::None
            || received.is_some_and(|paste| !paste.apply_if(&mut self.query, |_| true, 4096))
        {
            return false;
        }
        self.open_search();
        self.rebuild(true);
        true
    }

    pub(crate) fn memory_tooltip(&self) -> bool {
        let Hit::Row(index) = self.hover else {
            return false;
        };

        self.visible.get(index).is_some_and(|row| row.group())
            && self.pointer.is_some_and(|(x, _)| {
                let cell = self.layout.columns[4];
                (cell.x..cell.right()).contains(&x)
            })
    }
    fn cursor_hit(&self) -> PointerHit<Hit> {
        if matches!(self.pressed, Hit::Divider(_)) {
            return PointerHit::Resize(ResizeCursor::Horizontal);
        }
        if self.query.pointer_dragging() {
            return PointerHit::Text;
        }
        match self.hover {
            Hit::Divider(_) => PointerHit::Resize(ResizeCursor::Horizontal),
            Hit::Search => PointerHit::Text,
            hit if self.enabled(hit) => PointerHit::Action(hit),
            _ => PointerHit::None,
        }
    }
}

#[test]
fn query_edits_retarget_clear_without_pointer_motion() {
    let mut app = crate::tests::fixture();
    app.pointer = Some(app.layout.clear.center());
    app.track_pointer();
    assert!(app.cursor_hit() == PointerHit::Text);
    app.query.insert('x');
    app.rebuild(true);
    assert!(app.cursor_hit() == PointerHit::Action(Hit::Clear));
    app.query.clear();
    app.rebuild(true);
    assert!(app.cursor_hit() == PointerHit::Text);
    app.hover = Hit::End;
    assert!(app.cursor_hit() == PointerHit::None);
    app.pressed = Hit::Divider(1);
    assert!(app.cursor_hit() == PointerHit::Resize(ResizeCursor::Horizontal));
}

#[test]
fn async_paste_retargets_the_stationary_cursor_only_for_current_requests() {
    let mut app = crate::tests::fixture();
    app.open_search();
    app.pointer = Some(app.layout.clear.center());
    app.track_pointer();
    let stale = Paste::new(app.query.begin_paste(), b"old".to_vec());
    let latest = Paste::new(app.query.begin_paste(), b"Worker".to_vec());
    assert!(!app.refresh_clipboard_query(Some(&stale)));
    assert!(app.cursor_hit() == PointerHit::Text);
    assert!(app.refresh_clipboard_query(Some(&latest)));
    assert!(app.cursor_hit() == PointerHit::Action(Hit::Clear));
    assert_eq!(app.query.value(), "Worker");
    let late = Paste::new(app.query.begin_paste(), b"late".to_vec());
    app.focus = Hit::Processes;
    assert!(!app.refresh_clipboard_query(Some(&late)));
    assert_eq!(app.query.value(), "Worker");
}

#[test]
fn held_row_rejects_pending_paste() {
    let mut app = crate::tests::fixture();
    app.open_search();
    let paste = Paste::new(app.query.begin_paste(), b"Worker-2".to_vec());
    app.pressed = Hit::Row(1);
    assert!(!app.refresh_clipboard_query(Some(&paste)));
    assert!(app.query.is_empty());
}

#[test]
fn crossing_memory_boundary_changes_group_tooltip() {
    let mut app = crate::tests::fixture();
    app.filter = 1;
    app.snapshot.processes[1].parent_pid = app.snapshot.processes[0].key.pid;
    app.snapshot.processes[1].scope = crate::Scope::Background;
    app.rebuild(true);
    app.hover = Hit::Row(0);
    app.pointer = Some((
        app.layout.columns[0].center().0,
        app.layout.row(0).center().1,
    ));
    assert!(!app.memory_tooltip());
    app.pointer = Some((
        app.layout.columns[4].center().0,
        app.layout.row(0).center().1,
    ));
    assert!(app.memory_tooltip());
}
