//! Pointer cursor in captures: the cursor image embedded into output frames and
//! `ext_image_copy_capture_cursor_session_v1` metadata.
//!
//! The image is the one the pointer shows (theme shape or client cursor
//! surface), hotspot included. Every cursor change is read once per loop pass,
//! so pointer motion itself does no capture work and adds no wakeup.

use super::{Content, copy::Source, damage::FrameDamage, policy::Verdict, target::Target};

use crate::backend::sprite::{SPAN_PIXELS, blend_le_span, blend_row};
use crate::cursor_theme::Image;
use crate::handlers::cursor_shape::Cursor;
use crate::state::{State, Surface};

use std::io;
use std::sync::Arc;
use wayland_protocols::ext::image_copy_capture::v1::server::{
    ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1 as CursorObject,
};

use wayland_server::Resource;
use wm_core::layout::Rect;

pub(crate) use wm_capture::cursor::Drawn;

const BYTES_PER_PIXEL: usize = 4;

/// The pointer image placed on a source.
#[derive(Clone)]
pub(crate) struct Placed {
    pub(crate) image: Arc<Image>,
    /// `Cursor::generation` of `image`.
    pub(crate) generation: u64,
    /// Where the image sits in source pixels, unclipped: pointer minus hotspot.
    pub(crate) sprite: Rect,
}

impl Placed {
    /// The hotspot (pointer) position in source pixels.
    pub(crate) fn hotspot_position(&self) -> (i32, i32) {
        (
            self.sprite.x + self.image.hotspot.0 as i32,
            self.sprite.y + self.image.hotspot.1 as i32,
        )
    }

    /// What a presented frame shows of the pointer, unclipped.
    pub(crate) fn drawn(&self) -> Drawn {
        Drawn {
            rect: self.sprite,
            generation: self.generation,
        }
    }
}

/// A sprite draw decided on the main thread.
#[derive(Clone)]
pub(crate) struct Draw {
    pub(crate) placed: Placed,
    /// The part of the sprite the buffer shows.
    pub(crate) clipped: Rect,
}

impl Draw {
    /// What the buffer holds once the draw landed.
    pub(crate) fn drawn(&self) -> Drawn {
        Drawn {
            rect: self.clipped,
            generation: self.placed.generation,
        }
    }
}

/// The cursor image as ARGB8888 bytes: the source of a cursor session's frames.
pub(crate) fn sprite_bytes(image: &Image) -> Vec<u8> {
    image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_le_bytes())
        .collect()
}

fn place(cursor: &Cursor, x: i32, y: i32) -> Placed {
    let image = cursor.shared();
    let sprite = Rect::new(
        x - image.hotspot.0 as i32,
        y - image.hotspot.1 as i32,
        image.width as i32,
        image.height as i32,
    );

    Placed {
        image,
        generation: cursor.generation(),
        sprite,
    }
}

/// Where the image sits on the output for a pointer at `position`, unclipped; `None`
/// unless the pointer is inside `bounds`.
pub(crate) fn sprite_rect(position: (f64, f64), bounds: Rect, cursor: &Cursor) -> Option<Placed> {
    let x = position.0.floor() as i32;
    let y = position.1.floor() as i32;
    let inside = (bounds.x..bounds.x + bounds.w).contains(&x)
        && (bounds.y..bounds.y + bounds.h).contains(&y);

    inside.then(|| place(cursor, x, y))
}

/// Where the image sits in a toplevel's capture image (its buffer at the
/// origin), unclipped; `None` unless the window is on screen with the hotspot over it.
pub(crate) fn window_sprite(
    position: (f64, f64),
    toplevel: &Surface,
    cursor: &Cursor,
) -> Option<Placed> {
    toplevel.rect?;

    // Compose shows the buffer only inside the window's content area.
    let origin = toplevel.buffer_rect();
    let shown = origin.clip(toplevel.content());
    let pointer = (position.0.floor() as i32, position.1.floor() as i32);
    let inside = (shown.x..shown.x + shown.w).contains(&pointer.0)
        && (shown.y..shown.y + shown.h).contains(&pointer.1);

    inside.then(|| place(cursor, pointer.0 - origin.x, pointer.1 - origin.y))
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
/// `drawn` is what the buffer last received, `wanted` what it gets now. A move
/// or a new image damages old and new rectangles, so the copy restores the pixels
/// under the old sprite from the composed frame. Composed damage touching the
/// sprite re-copies its whole rectangle, so the sprite is drawn over clean pixels.
pub(crate) fn track(damage: &mut FrameDamage, drawn: Option<Drawn>, wanted: Option<Drawn>) {
    if drawn != wanted {
        damage.add(drawn.map(|d| d.rect).unwrap_or_default());
        damage.add(wanted.map(|d| d.rect).unwrap_or_default());
        return;
    }

    let Some(wanted) = wanted else {
        return;
    };

    let touched = damage
        .rects()
        .iter()
        .any(|rect| !rect.clip(wanted.rect).is_empty());

    if touched {
        damage.add(wanted.rect);
    }
}

/// Blend the image over the source pixels inside `draw.clipped` and write the
/// result. The target already holds the clean source pixels there; the source
/// supplies what the translucent parts cover.
pub(crate) fn draw(source: &Source<'_>, target: &Target, draw: &Draw) -> io::Result<()> {
    let image = &draw.placed.image;
    let sprite = draw.placed.sprite;
    let clipped = draw.clipped;

    for y in clipped.y..clipped.y + clipped.h {
        let row = (y - sprite.y) as usize;
        let mut x = clipped.x;

        while x < clipped.x + clipped.w {
            let count = ((clipped.x + clipped.w - x) as usize).min(SPAN_PIXELS);
            let mut bytes = [0u8; SPAN_PIXELS * BYTES_PER_PIXEL];
            let span = &mut bytes[..count * BYTES_PER_PIXEL];
            let start = y as usize * source.stride + x as usize * BYTES_PER_PIXEL;
            let under = &source.frame[start..start + span.len()];

            blend_le_span(span, Some(under), |pixels| {
                blend_row(image, row, (x - sprite.x) as usize, pixels);
            });

            target.write_span(x, y, span)?;
            x += count as i32;
        }
    }

    Ok(())
}

/// Where the sprite was at the last flush, and when it got there.
#[derive(Default)]
pub(crate) struct Pointer {
    drawn: Option<Drawn>,
    /// CLOCK_MONOTONIC time of the flush that first saw the sprite at `drawn`.
    moved_ns: u64,
}

impl Pointer {
    /// Record the sprite; returns when it got there, for presentation times.
    pub(crate) fn update(&mut self, placed: Option<&Placed>) -> u64 {
        let drawn = placed.map(Placed::drawn);

        if drawn != self.drawn {
            self.drawn = drawn;
            self.moved_ns = stilra_sys::time::monotonic_ns();
        }

        self.moved_ns
    }
}

/// What a cursor session last told its client.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Sent {
    position: (i32, i32),
    hotspot: (u32, u32),
}

/// One `ext_image_copy_capture_cursor_session_v1` of the output source.
pub(crate) struct CursorSession {
    pub(crate) id: u32,
    pub(crate) object: CursorObject,
    source: super::Source,
    /// Last report; `None` until `enter`.
    sent: Option<Sent>,
    /// Cached policy verdict keyed by `(policy_gen, denied, conn_allowed, has_portal)`.
    cached_verdict: Option<((u64, bool, bool, bool), Verdict)>,
}

impl CursorSession {
    pub(crate) fn new(id: u32, object: CursorObject, source: super::Source) -> Self {
        Self {
            id,
            object,
            source,
            sent: None,
            cached_verdict: None,
        }
    }

    /// Report the cursor; nothing when unchanged. `enter` carries the hotspot,
    /// a new image with another hotspot sends it again.
    pub(crate) fn report(&mut self, placed: Option<&Placed>) {
        if !self.object.is_alive() {
            return;
        }

        let now = placed.map(|placed| Sent {
            position: placed.hotspot_position(),
            hotspot: placed.image.hotspot,
        });

        if now == self.sent {
            return;
        }

        match (self.sent, now) {
            (None, Some(now)) => {
                self.object.enter();
                self.send_hotspot(now);
                self.object.position(now.position.0, now.position.1);
            }
            (Some(before), Some(now)) => {
                if before.hotspot != now.hotspot {
                    self.send_hotspot(now);
                }

                if before.position != now.position {
                    self.object.position(now.position.0, now.position.1);
                }
            }
            (Some(_), None) => self.object.leave(),
            (None, None) => {}
        }

        self.sent = now;
    }

    fn send_hotspot(&self, sent: Sent) {
        self.object
            .hotspot(sent.hotspot.0 as i32, sent.hotspot.1 as i32);
    }
}

impl State {
    /// Send cursor sessions the pointer position: `pointer` is the image on
    /// the output; toplevel sources get it relative to their window.
    pub(crate) fn report_cursors(&mut self, pointer: Option<&Placed>) {
        let has_portal = self.ready_bind().is_some();

        for index in 0..self.capture.cursors.len() {
            let allowed = self.cursor_allowed(index, has_portal);
            let source = self.capture.cursors[index].source;

            let placed = match source {
                _ if !allowed || self.session.lock.locked() => None,
                super::Source::Output(id) => self
                    .outputs
                    .iter()
                    .find(|output| output.id == id)
                    .and_then(|output| local_pointer(pointer?, output.canvas)),
                super::Source::Toplevel {
                    surface,
                    generation,
                } => find_toplevel(&self.surfaces, (surface, generation)).and_then(|toplevel| {
                    window_sprite(self.pointer.hover.position, toplevel, &self.pointer.cursor)
                }),
            };

            self.capture.cursors[index].report(placed.as_ref());
        }
    }

    /// Whether the client of cursor session `index` may follow the pointer:
    /// allowed by policy, or under `ask` while it holds a session the user let through.
    fn cursor_allowed(&mut self, index: usize, has_portal: bool) -> bool {
        let Some(client) = self.capture.cursors[index].object.client() else {
            return false;
        };

        let key = self.consent.policy.cursor_cache_key(&client, has_portal);
        let verdict = match self.capture.cursors[index].cached_verdict {
            Some((cached_key, verdict)) if cached_key == key => verdict,
            _ => {
                let verdict = self.admit_for(&client, super::policy::Grant::Cursor);
                self.capture.cursors[index].cached_verdict = Some((key, verdict));
                verdict
            }
        };

        match verdict {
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

    /// The pointer image changed: cursor-session frames show the new pixels, at the
    /// new size when it differs (new constraints; a pending frame of the old size fails).
    pub(crate) fn refresh_cursor_sprite(&mut self) {
        let generation = self.pointer.cursor.generation();

        if self.capture.sprite_generation == Some(generation) {
            return;
        }

        self.capture.sprite_generation = Some(generation);
        let image = self.pointer.cursor.image();
        let size = Rect::new(0, 0, image.width as i32, image.height as i32);
        let resized = self.capture.sprite_size != (size.w, size.h);
        self.capture.sprite = sprite_bytes(image);

        if self.session.lock.locked() {
            self.capture.sprite.fill(0);
        }

        self.capture.sprite_size = (size.w, size.h);

        for session in &mut self.capture.sessions {
            if session.content != Content::Cursor {
                continue;
            }

            session.damage(size);

            if let Some(object) = session.object.as_ref().filter(|_| resized) {
                let size = (size.w, size.h);
                super::lifecycle::send_constraints(object, size, session.content, false);
            }
        }
    }
}

pub(super) fn on_output(pointer: &Placed, bounds: Rect) -> bool {
    let (x, y) = pointer.hotspot_position();
    (bounds.x..bounds.x + bounds.w).contains(&x) && (bounds.y..bounds.y + bounds.h).contains(&y)
}

fn local_pointer(pointer: &Placed, bounds: Rect) -> Option<Placed> {
    if !on_output(pointer, bounds) {
        return None;
    }

    let mut placed = pointer.clone();
    placed.sprite.x -= bounds.x;
    placed.sprite.y -= bounds.y;

    Some(placed)
}
