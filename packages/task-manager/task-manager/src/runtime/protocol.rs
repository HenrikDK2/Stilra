use super::{Client, Repair};
use crate::{Hit, paint};
use std::io;
use stilra_app::{
    Size,
    text_field::{Clipboard, ClipboardClient, Paste},
    ui::{
        Rect, Widgets,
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
            || (!self.dirty
                && self.hover_rows.is_empty()
                && self.next_graph.is_none_or(|due| now < due))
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
        let rows = if self.dirty {
            Rect::default()
        } else {
            self.hover_rows
        };
        let old_tooltip = self.tooltip;
        // Drawing advances each trend, including its final frame.
        let mut graphs = paint::graph_regions(&self.app);
        let cards = graphs[0];
        if self.dirty {
            frame.update_history(|slot| *slot = None);
        }
        let (target, slot) = frame.pixels();
        let mut band = layout.bounds;
        if let Some(repair) = slot {
            graphs[0] = graphs[0].union(repair.cards);
            band = repair.rows.union(rows);
            if !band.is_empty() {
                let anchor = if self.app.hover == Hit::None {
                    self.app.focus
                } else {
                    self.app.hover
                };
                band = band.union(super::hover_rows(&layout, Hit::None, anchor));
                band = super::hover_damage(layout.bounds, band, old_tooltip, Rect::default());
                if band.y <= layout.cards[0].bottom() {
                    band = layout.bounds;
                }
            }
        }
        self.frost.paint(
            (&mut self.region, surface, queue),
            &mut self.shapes,
            band == layout.bounds,
            |shapes| {
                let mut widgets = Widgets::new(&mut self.text, &self.theme, shapes);
                while !band.is_empty() {
                    let physical = band.scaled(scale);
                    self.canvas
                        .resize(physical.width as usize * physical.height as usize, 0);
                    self.canvas.fill(0);
                    self.tooltip = widgets.draw(&mut self.canvas, band, scale, |brush| {
                        paint::draw(brush, &mut self.app, &layout)
                    });
                    // A newly wrapped tooltip may extend beyond this slot's
                    // previous footprint. Repaint before submitting any pixels.
                    if band != layout.bounds
                        && !self.tooltip.is_empty()
                        && self.tooltip.intersection(band) != self.tooltip
                    {
                        band = layout.bounds;
                        continue;
                    }
                    target.copy_pixels(physical.y as usize * physical.width as usize, &self.canvas);
                    break;
                }
                if band != layout.bounds {
                    for region in graphs.into_iter().filter(|r| !r.is_empty()) {
                        let physical = region.scaled(scale);
                        self.canvas
                            .resize(physical.width as usize * physical.height as usize, 0);
                        paint::graph_frame(
                            &mut widgets,
                            &mut self.canvas,
                            region,
                            scale,
                            &mut self.app,
                        );
                        target.copy_pixels(
                            physical.y as usize * physical.width as usize,
                            &self.canvas,
                        );
                    }
                }
            },
        );
        let partial = !rows.is_empty();
        let damage = if partial {
            super::hover_damage(layout.bounds, rows, old_tooltip, self.tooltip)
        } else if band == layout.bounds {
            layout.bounds
        } else {
            graphs[0].union(graphs[1])
        };
        if !self.app.performance.active {
            frame.update_history(|slot| {
                if let Some(repair) = slot {
                    repair.cards = repair.cards.union(cards);
                    if partial {
                        repair.rows = repair.rows.union(damage);
                    }
                }
            });
        }
        *frame.pixels().1 = Some(Repair::default());
        frame.present_with(stilra_app::buffer_damage(damage, scale), true, |surface| {
            // Damage the moving plot separately so the toolbar between the two
            // bands stays untouched. This request uses surface coordinates.
            if partial && !cards.is_empty() {
                let r = cards.inset(-1).intersection(layout.bounds);
                surface.damage(r.x, r.y, r.width, r.height);
            }
        });
        // Pace slow trends separately from interactive transitions and wait
        // for the compositor callback before arming another timer.
        let graph = self.app.motion.graphs_only;
        let follow = moving && !graph;
        self.hover_rows = self.app.motion.row_fades;
        self.dirty = follow && self.hover_rows.is_empty();
        self.next_graph = (graph
            && paint::graph_regions(&self.app)
                .iter()
                .any(|region| !region.is_empty()))
        .then(|| next_graph_frame(now, self.next_graph));
        Ok(())
    }
}
// Keep the 30 Hz cadence anchored when a callback arrives slightly late.
// Skip missed ticks after a stall without a burst of catch-up requests.
fn next_graph_frame(now: u64, previous: Option<u64>) -> u64 {
    const FRAME: u64 = 1_000_000_000 / 30;
    match previous {
        Some(due) if due > now => due,
        Some(due) => now + FRAME - (now - due) % FRAME,
        None => now + FRAME,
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
        // The protocol layer acknowledged this configure. Activation alone
        // does not change any widgets in the client.
        let maximized = config.states.contains(wl::xdg::State::Maximized);
        self.dirty |= !self.configured || maximized != self.title.maximized;
        self.title.maximized = maximized;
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
            self.dirty = true;
        }
        self.configured = true;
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
            let rows = super::hover_rows(&self.app.layout, hover, self.app.hover);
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

#[test]
fn graph_deadlines_resume_in_phase_without_replaying_missed_frames() {
    let first = next_graph_frame(0, None);
    let next = next_graph_frame(first, Some(first));
    assert_eq!(next_graph_frame(first + 3_000_000, Some(first)), next);
    let late = first * 100 + 5_000_000;
    let resumed = next_graph_frame(late, Some(first));
    assert!(resumed > late && resumed <= late + first);
    assert_eq!(resumed % first, 0);
    assert_eq!(next_graph_frame(late, Some(resumed)), resumed);
}
