//! Pointer cursor in captures: the sprite embedded into output frames and
//! `ext_image_copy_capture_cursor_session_v1` metadata.
//!
//! Every cursor change is read from the pointer position once per loop pass,
//! so pointer motion itself does no capture work and adds no wakeup.

use super::{Content, damage::FrameDamage, policy::Verdict, target::Target};

use crate::state::{State, Surface};

use std::io;
use wayland_protocols::ext::image_copy_capture::v1::server::{
    ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1 as CursorObject,
};

use wayland_server::Resource;
use wm_core::layout::Rect;

/// Sprite size in pixels: the arrow the KMS cursor plane shows, tip at the top-left corner.
pub(crate) const WIDTH: i32 = 10;
pub(crate) const HEIGHT: i32 = 20;

const BYTES_PER_PIXEL: usize = 4;

/// Bytes per sprite row.
pub(crate) const STRIDE: usize = WIDTH as usize * BYTES_PER_PIXEL;

/// The arrow as little-endian ARGB8888 rows: black outline, white fill, transparent outside.
/// Opaque pixels of each row form one run starting at column 0.
pub(crate) static SPRITE: [u8; STRIDE * HEIGHT as usize] = sprite();

const fn sprite() -> [u8; STRIDE * HEIGHT as usize] {
    let mut pixels = [0; STRIDE * HEIGHT as usize];
    let mut y = 0;

    while y < HEIGHT as usize {
        let last = y / 2;
        let mut x = 0;

        while x <= last {
            let value = if x == 0 || x == last { 0 } else { 255 };
            let at = y * STRIDE + x * BYTES_PER_PIXEL;
            pixels[at] = value;
            pixels[at + 1] = value;
            pixels[at + 2] = value;
            pixels[at + 3] = 255;
            x += 1;
        }

        y += 1;
    }

    pixels
}

/// Opaque pixels at the start of sprite row `row`.
fn run_length(row: i32) -> i32 {
    row / 2 + 1
}

/// Where the sprite sits on the output for a pointer at `position`, clipped to `bounds`.
///
/// The hotspot is the sprite's top-left pixel, so the unclipped origin is the
/// clipped rectangle's origin while the pointer stays inside `bounds`.
pub(crate) fn sprite_rect(position: (f64, f64), bounds: Rect) -> Option<Rect> {
    let x = position.0.floor() as i32;
    let y = position.1.floor() as i32;
    let rect = Rect::new(x, y, WIDTH, HEIGHT).clip(bounds);

    (!rect.is_empty() && rect.x == x && rect.y == y).then_some(rect)
}

/// Where the sprite sits in a toplevel's capture image (its buffer at the
/// origin), unclipped; `None` unless the window is on screen with the hotspot over it.
pub(crate) fn window_sprite(position: (f64, f64), toplevel: &Surface) -> Option<Rect> {
    toplevel.rect?;

    // Compose shows the buffer only inside the window's content area.
    let origin = toplevel.buffer_rect();
    let shown = origin.clip(toplevel.content());
    let pointer = (position.0.floor() as i32, position.1.floor() as i32);
    let inside = (shown.x..shown.x + shown.w).contains(&pointer.0)
        && (shown.y..shown.y + shown.h).contains(&pointer.1);

    let x = pointer.0 - origin.x;
    let y = pointer.1 - origin.y;

    inside.then(|| Rect::new(x, y, WIDTH, HEIGHT))
}

/// The mapped toplevel `surface` as mapped at `generation`.
pub(crate) fn find_toplevel(surfaces: &[Surface], window: (u32, u64)) -> Option<&Surface> {
    let (surface, generation) = window;

    surfaces
        .iter()
        .find(|s| s.id == surface && s.map_generation == generation && s.mapped)
}

/// Add the cursor's share of a buffer's damage.
///
/// `drawn` is where the buffer last received the sprite, `wanted` where it goes
/// now. A move damages old and new rectangles, so the copy restores the pixels
/// under the old sprite from the composed frame. Composed damage touching the
/// sprite re-copies its whole rectangle, so the sprite is drawn over clean pixels.
pub(crate) fn track(damage: &mut FrameDamage, drawn: Option<Rect>, wanted: Option<Rect>) {
    if drawn != wanted {
        damage.add(drawn.unwrap_or_default());
        damage.add(wanted.unwrap_or_default());
        return;
    }

    let Some(wanted) = wanted else {
        return;
    };

    let touched = damage
        .rects()
        .iter()
        .any(|rect| !rect.clip(wanted).is_empty());

    if touched {
        damage.add(wanted);
    }
}

/// Write the sprite's opaque pixels inside `clipped`, the part of `sprite`
/// (from `sprite_rect`) the buffer shows.
pub(crate) fn draw(target: &Target, sprite: Rect, clipped: Rect) -> io::Result<()> {
    for y in clipped.y..clipped.y + clipped.h {
        let row = y - sprite.y;

        // The row's opaque run, in output columns, limited to the visible part.
        let run_end = sprite.x + run_length(row).min(sprite.w);
        let first = clipped.x;
        let last = run_end.min(clipped.x + clipped.w);

        if last <= first {
            continue;
        }

        let start = row as usize * STRIDE + (first - sprite.x) as usize * BYTES_PER_PIXEL;
        let end = start + (last - first) as usize * BYTES_PER_PIXEL;
        target.write_span(first, y, &SPRITE[start..end])?;
    }

    Ok(())
}

/// Where the sprite was at the last flush, and when it got there.
#[derive(Default)]
pub(crate) struct Pointer {
    rect: Option<Rect>,
    /// CLOCK_MONOTONIC time of the flush that first saw the sprite at `rect`.
    moved_ns: u64,
}

impl Pointer {
    /// Record the sprite at `rect`; returns when it got there, for presentation times.
    pub(crate) fn update(&mut self, rect: Option<Rect>) -> u64 {
        if rect != self.rect {
            self.rect = rect;
            self.moved_ns = stilra_sys::time::monotonic_ns();
        }

        self.moved_ns
    }
}

/// One `ext_image_copy_capture_cursor_session_v1` of the output source.
pub(crate) struct CursorSession {
    pub(crate) id: u32,
    pub(crate) object: CursorObject,
    /// Toplevel source (surface id, map generation); `None` for the output.
    window: Option<(u32, u64)>,
    /// Hotspot position last sent; `None` until `enter`.
    sent: Option<(i32, i32)>,
}

impl CursorSession {
    pub(crate) fn new(id: u32, object: CursorObject, window: Option<(u32, u64)>) -> Self {
        Self {
            id,
            object,
            window,
            sent: None,
        }
    }

    /// Report the cursor at `rect` (its origin is the hotspot); nothing when unchanged.
    ///
    /// The sprite never changes, so the hotspot goes out once, with `enter`.
    pub(crate) fn report(&mut self, rect: Option<Rect>) {
        if !self.object.is_alive() {
            return;
        }

        let position = rect.map(|rect| (rect.x, rect.y));

        if position == self.sent {
            return;
        }

        match (self.sent, position) {
            (None, Some((x, y))) => {
                self.object.enter();
                self.object.hotspot(0, 0);
                self.object.position(x, y);
            }
            (Some(_), Some((x, y))) => self.object.position(x, y),
            (Some(_), None) => self.object.leave(),
            (None, None) => {}
        }

        self.sent = position;
    }
}

impl State {
    /// Send cursor sessions the pointer position: `pointer` is the sprite on
    /// the output; toplevel sources get it relative to their window.
    pub(crate) fn report_cursors(&mut self, pointer: Option<Rect>) {
        for index in 0..self.capture.cursors.len() {
            let cursor = &self.capture.cursors[index];
            let allowed = self.cursor_allowed(&cursor.object);

            let rect = match cursor.window {
                _ if !allowed => None,
                None => pointer,
                Some(window) => find_toplevel(&self.surfaces, window)
                    .and_then(|toplevel| window_sprite(self.host.position, toplevel)),
            };

            self.capture.cursors[index].report(rect);
        }
    }

    /// Whether the client of `object` may follow the pointer: allowed by
    /// policy, or under `ask` while it holds a session the user let through.
    fn cursor_allowed(&self, object: &CursorObject) -> bool {
        let Some(client) = object.client() else {
            return false;
        };

        match self.admit(&client) {
            Verdict::Allow => true,
            Verdict::Deny => false,
            Verdict::Ask => self.capture.sessions.iter().any(|session| {
                let owned = session
                    .object
                    .as_ref()
                    .is_some_and(|other| other.client().is_some_and(|c| c.id() == client.id()));

                owned && !session.held && session.content != Content::Cursor
            }),
        }
    }
}
