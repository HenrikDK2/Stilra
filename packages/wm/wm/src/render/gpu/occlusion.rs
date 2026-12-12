//! Front-to-back visibility of one damage rectangle: which part of each
//! surface can still show, and which part nothing opaque covers.
use crate::render::visibility;
use crate::state::{State, Surface};
use std::ops::Range;
use wm_core::layout::Rect;

/// Pieces beyond this count stop shrinking: more pieces cost more draws than
/// the overdraw they save.
const OPEN_LIMIT: usize = 8;

#[derive(Default)]
pub(super) struct Visible {
    pieces: Vec<Rect>,
    spans: Vec<Range<usize>>,
    /// Damage no opaque surface covers: the background shows here.
    pub open: Vec<Rect>,
    scratch: Vec<Rect>,
}

impl Visible {
    /// Splits `damage` for `stack`, bottom to top: each surface keeps the
    /// damage not covered by an opaque surface above it.
    pub fn compute(&mut self, state: &State, stack: &[(i8, &Surface)], damage: Rect) {
        self.pieces.clear();
        self.spans.clear();
        self.spans.resize(stack.len(), 0..0);
        self.open.clear();
        self.open.push(damage);

        for (index, (_, surface)) in stack.iter().enumerate().rev() {
            // Lower surfaces already have empty spans.
            if self.open.is_empty() {
                break;
            }

            // A static surface draws and occludes only inside its tile.
            // Animated surfaces can be elsewhere, even without a layout tile.
            if surface.visual.is_none()
                && let Some(tile) = surface.rect
                && tile.clip(damage).is_empty()
            {
                continue;
            }

            let start = self.pieces.len();
            self.pieces.extend_from_slice(&self.open);
            self.spans[index] = start..self.pieces.len();

            if self.open.len() >= OPEN_LIMIT {
                continue;
            }

            let Some(cover) =
                visibility::occluder(state, surface, damage, state.render.effects_enabled)
            else {
                continue;
            };

            self.scratch.clear();

            for piece in &self.open {
                self.scratch.extend(piece.subtract(cover));
            }

            std::mem::swap(&mut self.open, &mut self.scratch);
        }
    }

    /// Parts of the damage where stack entry `index` may draw.
    pub fn of(&self, index: usize) -> &[Rect] {
        &self.pieces[self.spans[index].clone()]
    }
}

pub(super) fn pixels(rect: Rect) -> u64 {
    u64::from(rect.w.max(0) as u32) * u64::from(rect.h.max(0) as u32)
}

/// Records how much of the frame was painted against how much was damaged.
pub(super) fn paint_area(state: &State, painted: u64, damaged: u64) {
    stilra_trace::profile::instant!(
        "frame-paint-area",
        [state.seq.wrapping_add(1), painted, damaged, 0]
    );
}
