//! Software cursor for captured input. The host pointer is locked and hidden then, so the
//! wm draws its own cursor over the host-visible buffers only: the composed frame stays
//! clean, and a move damages just the old and the new sprite rectangle.

use crate::backend::sprite::{blend_row, sprite_rect};
use crate::state::State;
use stilra_sys::memory::OutputMemory;
use wm_core::layout::Rect;

#[derive(Default)]
pub(super) struct Overlay {
    /// Visible part of the sprite last put into the damage; `None` while hidden.
    shown: Option<Rect>,
    /// Cursor image generation `shown` was made for.
    generation: u64,
    /// One sprite row while blending; grows only when a larger image appears.
    row: Vec<u32>,
}

impl Overlay {
    /// Forgets the shown sprite; the whole output is damaged after a resize anyway.
    pub(super) fn reset(&mut self) {
        self.shown = None;
    }

    /// Damages the old and the new sprite rectangle when the cursor appeared, moved,
    /// changed image or disappeared. Returns whether anything was damaged.
    pub(super) fn damage(&mut self, state: &mut State, captured: bool) -> bool {
        let wanted = captured
            .then(|| visible(state))
            .filter(|rect| !rect.is_empty());
        let generation = state.cursor.generation();

        if wanted == self.shown && generation == self.generation {
            return false;
        }

        for rect in [self.shown, wanted].into_iter().flatten() {
            state.dirty.add(rect);
        }

        self.shown = wanted;
        self.generation = generation;

        true
    }

    /// Blends the cursor over `memory`, a host buffer holding `state.frame`. Only the
    /// pixels under the sprite are written.
    pub(super) fn paint(&mut self, state: &State, memory: &mut OutputMemory, pq: bool) {
        let Some(shown) = self.shown else {
            return;
        };

        let image = state.cursor.image();
        let sprite = sprite_rect(pointer(state), image);
        let width = shown.w as usize;
        let column = (shown.x - sprite.x) as usize;
        self.row.resize(width, 0);

        if pq {
            let output = state.output_color.as_ref().expect("PQ output");
            let white = output.cursor_white();

            for y in shown.y..shown.y + shown.h {
                let start = (y * state.w + shown.x) as usize;
                let source = (y - sprite.y) as usize * image.width as usize + column;
                let colors = &image.pixels[source..source + width];
                let background = &output.pixels[start..start + width];

                for ((pixel, &under), &over) in self.row.iter_mut().zip(background).zip(colors) {
                    let alpha = over >> 24;
                    *pixel =
                        [0, 10, 20]
                            .into_iter()
                            .zip([0, 8, 16])
                            .fold(0, |packed, (dst, src)| {
                                let top = (over >> src) & 255;
                                let base = (under >> dst) & 1023;
                                let maximum = (white >> dst) & 1023;
                                packed | ((base * (255 - alpha) + top * maximum + 127) / 255) << dst
                            });
                }

                memory.copy_pixels(start, &self.row);
            }

            return;
        }

        for y in shown.y..shown.y + shown.h {
            let start = (y * state.w + shown.x) as usize;
            let frame = &state.frame[start * 4..(start + width) * 4];

            for (pixel, bytes) in self.row.iter_mut().zip(frame.as_chunks::<4>().0) {
                *pixel = u32::from_le_bytes(*bytes);
            }

            blend_row(image, (y - sprite.y) as usize, column, &mut self.row);
            memory.copy_pixels(start, &self.row);
        }
    }
}

/// The pointer as a one-pixel rectangle.
fn pointer(state: &State) -> Rect {
    let (x, y) = state.host.position;

    Rect::new(x.floor() as i32, y.floor() as i32, 1, 1)
}

/// The part of the sprite inside the output.
fn visible(state: &State) -> Rect {
    sprite_rect(pointer(state), state.cursor.image()).clip(state.bounds())
}
