//! Front-to-back visibility of one damage rectangle: which part of each
//! surface can still show, and which part nothing opaque covers.
use super::{effects, lazy};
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
    pub fn compute(
        &mut self,
        state: &State,
        stack: &[(i8, &Surface)],
        damage: Rect,
        backdrops: &effects::Backdrops,
    ) {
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

            // Animated surfaces can draw outside their layout tile, or
            // without a layout tile when they are leaving the workspace.
            let Some(tile) = surface
                .visual
                .map(crate::animation::Visual::visible)
                .or(surface.rect)
            else {
                continue;
            };
            if tile.clip(damage).is_empty() {
                continue;
            }

            let start = self.pieces.len();
            self.pieces.extend(
                self.open
                    .iter()
                    .map(|piece| piece.clip(tile))
                    .filter(|piece| !piece.is_empty()),
            );
            if start == self.pieces.len() {
                continue;
            }
            self.spans[index] = start..self.pieces.len();

            let Some(cover) = cover(state, surface, damage, backdrops) else {
                continue;
            };

            if cover == damage {
                self.open.clear();
                self.first = Some(index);
                break;
            }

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

fn cover(
    state: &State,
    surface: &Surface,
    damage: Rect,
    backdrops: &effects::Backdrops,
) -> Option<Rect> {
    // This cover is used only while recording the Vulkan scene. Damage and
    // callback visibility still use the conservative committed geometry.
    if state.capture.exclude.hides(surface.id) || state.overlay_shows(surface.id) {
        return None;
    }

    let enabled = state.render.effects_enabled;
    let place = Placement::of(surface)?;
    let clip = place.tile.clip(damage);
    if clip.is_empty() {
        return None;
    }

    // The matte and the prepared blur draw replace their destination, even
    // when the surface image blends. Use the same clips as scene::draw.
    if enabled && surface.material.force_opaque {
        return opaque_content(&place, place.content, clip);
    }
    let opaque = surface.image.solid_pixel.map_or_else(
        || {
            (!surface.image.alpha || declared_opaque_child(surface, &place))
                && !lazy::without_texture(surface)
        },
        |pixel| pixel[3] == 255,
    );
    // The rounded outline leaves the image untouched and can only add to it.
    let image = place.image.clip(place.content).clip(place.tile);
    if opaque
        && place.opacity == 1.0
        && (!enabled || surface.full_opacity())
        && let Some(cover) = opaque_content(&place, image, clip)
    {
        return Some(cover);
    }

    if effects::filtered(enabled, surface)
        && backdrops.contains_key(&surface.id)
        && (!surface.material.backdrop.smooth() || place.opacity == 1.0)
    {
        return effects::pieces(surface, clip).max_by_key(|part| pixels(*part));
    }

    // Keep using the committed alpha declaration for the static floating
    // surfaces for which the shared visibility path already trusts it.
    if surface.visual.is_none()
        && !enabled
        && surface.order.root.is_some()
        && (surface.image.solid_pixel.is_some() || !lazy::without_texture(surface))
    {
        return visibility::occluder(state, surface, clip, enabled);
    }
    None
}

/// Only trust a static child whose whole logical surface is opaque. An
/// identity import can still use a logical viewport at fractional scale,
/// so compare the declaration with its destination, never the pixel size.
fn declared_opaque_child(surface: &Surface, place: &Placement) -> bool {
    let size = (surface.image.w, surface.image.h);
    let geometry = &surface.scaling.current;
    let logical = geometry.destination.unwrap_or(size);
    surface.sub.is_some()
        && !surface.regions.opaque.is_empty()
        && surface.mapped
        && surface.visual.is_none()
        && surface.full_opacity()
        && surface.material.effects.blur == 0
        && surface.material.effects.frost == 0
        && !surface.scaling.resample
        && surface.scaling.placement.is_none()
        && geometry.buffer_scale == 1
        && geometry.transform.is_normal()
        && geometry.source.is_none()
        && surface.scale.size_to_physical(logical) == size
        && (place.image.w, place.image.h) == size
        && surface
            .regions
            .opaque
            .covers(Rect::new(0, 0, logical.0, logical.1))
}

fn opaque_content(place: &Placement, content: Rect, clip: Rect) -> Option<Rect> {
    let cover = if place.border.is_some_and(|color| color[3] == 1.0)
        && !place.outline.rounded()
        && content == place.tile.inset_by(place.outline.width())
    {
        place.tile
    } else {
        content
    };
    let part = cover.clip(clip);
    (!part.is_empty()).then_some(part)
}

pub(super) fn pixels(rect: Rect) -> u64 {
    u64::from(rect.w.max(0) as u32) * u64::from(rect.h.max(0) as u32)
}

/// Records how much of the frame was painted against how much was damaged.
pub(super) fn paint_area(state: &State, painted: u64, damaged: u64) {
    stilra_trace::profile::instant!(
        "frame-paint-area",
        [state.clock.seq.wrapping_add(1), painted, damaged, 0]
    );
}

#[cfg(feature = "unit-tests")]
mod tests;
