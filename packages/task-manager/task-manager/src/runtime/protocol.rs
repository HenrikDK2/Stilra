use super::Client;
use crate::{Hit, paint};
use std::io;
use stilra_app::{
    Size,
    text_field::{Clipboard, ClipboardClient, Paste},
    ui::{
        Widgets,
        interact::{PointerHit, ResizeCursor},
    },
    wl::{
        self, Configure, KeyEvent, KeyMods, PointerEvent, Scale, ScaleHandler, Seat, SeatHandler,
        XdgHandler,
        cursor_shapes::{
            wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
        wayland_client::{delegate_noop, protocol::wl_surface::WlSurface},
    },
};
#[derive(Default)]
pub(super) struct Titlebar {
    last_press: Option<u32>,
    maximized: bool,
}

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

    pub(super) fn copy(&mut self, value: String) {
        let Some(clipboard) = &mut self.clipboard else {
            self.app.notify("Clipboard unavailable".into());
            return;
        };
        let mut edit = stilra_ui::TextEdit::new(value, 0);
        edit.select_all();
        clipboard.key_parts(
            &self.shell.queue,
            self.seat.serial(),
            &mut edit,
            (u32::from(b'c'), KeyMods::CTRL),
            true,
        );
        self.app
            .notify(format!("Copied details · {}", self.app.count()));
    }

    pub(super) fn draw(&mut self, now: u64) -> io::Result<()> {
        if !self.configured
            || !self.target.can_repaint(self.size)
            || (!self.dirty && self.next_graph.is_none_or(|due| now < due))
        {
            return Ok(());
        }
        let surface = self.window.surface();
        let queue = &self.shell.queue;
        let scale = self.target.scale();
        let Some(mut frame) = self
            .target
            .acquire(surface, self.size, &self.shell.shm, queue)?
        else {
            return Ok(());
        };
        let moving = self.app.animate(now);
        let layout = self.app.layout;
        // A non-graph event invalidates the static content in *all* slots.
        // Repaint each stale or newly allocated buffer once before reusing it.
        if self.dirty {
            frame.update_history(|valid| *valid = false);
        }
        let (target, valid) = frame.pixels();
        let region = if *valid {
            paint::graph_region(&self.app)
        } else {
            layout.bounds
        };
        let physical = region.scaled(scale);
        self.canvas
            .resize(physical.width as usize * physical.height as usize, 0);
        self.canvas.fill(0);
        self.frost.paint(
            (&mut self.region, surface, queue),
            &mut self.shapes,
            !*valid,
            |shapes| {
                Widgets::new(&mut self.text, &self.theme, shapes).draw(
                    &mut self.canvas,
                    region,
                    scale,
                    |brush| paint::draw(brush, &mut self.app, &layout),
                );
            },
        );
        // Both regions span the buffer width, so this is one packed copy.
        target.copy_pixels(physical.y as usize * physical.width as usize, &self.canvas);
        *valid = true;
        frame.present_with(stilra_app::buffer_damage(region, scale), true, |_| {});
        // Pace slow trends separately from interactive transitions and wait
        // for the compositor callback before arming another timer.
        let graph = self.app.motion.graphs_only;
        self.dirty = moving && !graph;
        self.next_graph = (graph
            && (self.app.performance.active
                || self.app.performance.trends.iter().any(|t| t.moving())))
        .then_some(now + 1_000_000_000 / 30);
        Ok(())
    }
}
wl::delegate_core!(Client);
wl::delegate_registry!(Client);
wl::delegate_scaling!(Client);
wl::delegate_xdg!(Client);
wl::delegate_seat!(Client);
stilra_app::delegate_frost!(Client);
stilra_app::delegate_text_clipboard!(Client);
delegate_noop!(Client: ignore WpCursorShapeManagerV1);
delegate_noop!(Client: ignore WpCursorShapeDeviceV1);

impl ScaleHandler for Client {
    type Key = ();
    fn scale_changed(&mut self, _: (), _: Scale) {
        self.dirty = true;
    }
}
impl XdgHandler for Client {
    type Key = ();
    fn xdg_configure(&mut self, _: (), config: Configure) {
        self.title.maximized = config.states.contains(wl::xdg::State::Maximized);
        let size = config.size;
        if size.width != 0 {
            self.size.width = size.width;
        }
        if size.height != 0 {
            self.size.height = size.height;
        }
        if self.size
            != Size::new(
                self.app.layout.bounds.width as u32,
                self.app.layout.bounds.height as u32,
            )
        {
            self.app.resize(self.size);
        }
        self.configured = true;
        self.dirty = true;
    }
    fn xdg_close(&mut self, _: ()) {
        self.closed = true;
    }
}
impl ClipboardClient for Client {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard> {
        self.clipboard.as_mut()
    }
    fn text_paste(&mut self, paste: Paste) {
        if self.app.focus == Hit::Search && paste.apply_if(&mut self.app.query, |_| true, 4096) {
            self.app.open_search();
            self.app.rebuild(true);
            self.dirty = true;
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
        self.app.cancel_press();
        if self.app.menu.is_some() {
            self.app.dismiss();
        }
        self.update_cursor();
        self.dirty = true;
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
