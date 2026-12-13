//! Front-to-back visibility of one damage rectangle: which part of each
//! surface can still show, and which part nothing opaque covers.
use super::lazy;
use crate::render::{animated::Placement, visibility};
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
    /// Lowest surface needed when it and the surfaces above cover all damage.
    pub first: Option<usize>,
}

impl Visible {
    /// Splits `damage` for `stack`, bottom to top: each surface keeps the
    /// damage not covered by an opaque surface above it.
    pub fn compute(&mut self, state: &State, stack: &[(i8, &Surface)], damage: Rect) {
        self.pieces.clear();
        self.spans.clear();
        self.spans.resize(stack.len(), 0..0);
        self.open.clear();
        self.first = None;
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

            let Some(cover) = cover(state, surface, damage) else {
                continue;
            };

            self.scratch.clear();

            for piece in &self.open {
                self.scratch.extend(piece.subtract(cover));
            }

            // Even at the limit, let a surface consume existing pieces.
            if self.open.len() < OPEN_LIMIT || self.scratch.len() <= self.open.len() {
                std::mem::swap(&mut self.open, &mut self.scratch);
            }

            if self.open.is_empty() {
                self.first = Some(index);
            }
        }
    }

    /// Parts of the damage where stack entry `index` may draw.
    pub fn of(&self, index: usize) -> &[Rect] {
        &self.pieces[self.spans[index].clone()]
    }
}

fn cover(state: &State, surface: &Surface, damage: Rect) -> Option<Rect> {
    let effects = state.render.effects_enabled;
    if surface.visual.is_none() {
        return visibility::occluder(state, surface, damage, effects);
    }

    // This cover is used only while recording the Vulkan scene. Damage and
    // callback visibility still use the conservative committed geometry.
    if state.capture.exclude.hides(surface.id)
        || state.overlay_shows(surface.id)
        || effects && !surface.full_opacity()
    {
        return None;
    }

    let place = Placement::of(surface)?;
    let opaque = surface.solid_pixel.map_or_else(
        || !surface.alpha && !lazy::without_texture(surface),
        |pixel| pixel[3] == 255,
    );
    if !opaque || place.opacity != 1.0 {
        return None;
    }

    // This is the same rectangular scissor as the image draw. The rounded
    // outline leaves the image untouched and can only add to it.
    let image = place.image.clip(place.content).clip(place.tile);
    let cover = if place.border.is_some_and(|color| color[3] == 1.0)
        && !place.outline.rounded()
        && image == place.tile.inset_by(place.outline.width())
    {
        place.tile
    } else {
        image
    };
    let part = cover.clip(damage);
    (!part.is_empty()).then_some(part)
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

#[cfg(test)]
mod tests;
