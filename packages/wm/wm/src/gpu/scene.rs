use super::effects::{self, Backdrops};
use crate::state::{State, Surface};
use std::io::{Error, Result};
use stilra_sys::vk::{Area, Paint};
use wm_core::layout::Rect;

const BACKGROUND: [f32; 4] = [21.0 / 255.0, 24.0 / 255.0, 30.0 / 255.0, 1.0];
/// Border color effects/sample.rs gives every window in a backdrop.
const INACTIVE_BORDER: [f32; 4] = [54.0 / 255.0, 62.0 / 255.0, 68.0 / 255.0, 1.0];

pub(super) fn area(rect: Rect) -> Area {
    Area {
        x: rect.x,
        y: rect.y,
        width: rect.w as u32,
        height: rect.h as u32,
    }
}

pub(super) fn visible(rect: Rect) -> bool {
    rect.w > 0 && rect.h > 0
}

pub(super) fn software(state: &State) -> bool {
    state.hdr_active
        || state.capture.reads_frame()
        || state.output_color.is_some()
        || state.banner.is_some()
        || state.anim.needs_software()
        || state.surfaces.iter().any(|surface| {
            surface.rect.is_some()
                && (surface.hdr.is_some() || surface.ten_bit || surface.color.is_some())
        })
}

pub(super) fn paint(state: &State, frame: &mut Paint<'_>, backdrops: &Backdrops) -> Result<()> {
    let scene = effects::scene(state);

    for damage in state.dirty.iter() {
        let damage = damage.clip(scene.bounds);

        if !visible(damage) {
            continue;
        }

        frame.fill(area(damage), BACKGROUND)?;

        for surface in scene.ordered() {
            draw(state, frame, surface, damage, backdrops, true)?;
        }
    }

    Ok(())
}

/// Paints what lies below `target` inside `source` the way effects/sample.rs
/// samples it: borders in the inactive color, filtered surfaces over their
/// own backdrops.
pub(super) fn paint_below(
    state: &State,
    frame: &mut Paint<'_>,
    target: &Surface,
    source: Rect,
    backdrops: &Backdrops,
) -> Result<()> {
    frame.fill(area(source), BACKGROUND)?;

    let lower = effects::scene(state)
        .ordered()
        .take_while(|surface| surface.id != target.id);

    for surface in lower {
        draw(state, frame, surface, source, backdrops, false)?;
    }

    Ok(())
}

fn draw(
    state: &State,
    frame: &mut Paint<'_>,
    surface: &Surface,
    damage: Rect,
    backdrops: &Backdrops,
    focus: bool,
) -> Result<()> {
    // Animated windows draw at their animated rectangle and opacity.
    let Some(place) = crate::render::animated::Placement::of(surface) else {
        return Ok(());
    };

    let tile = place.tile;
    let clip = tile.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    // Backdrops show every border in the inactive color.
    let border = place
        .border
        .map(|color| if focus { color } else { INACTIVE_BORDER });

    if let Some(color) = border {
        for strip in crate::render::strips(tile) {
            let rect = strip.clip(clip);

            if visible(rect) {
                frame.fill(area(rect), color)?;
            }
        }
    }

    let content = place.content.clip(clip);

    if state.effects_enabled && surface.force_opaque && visible(content) {
        frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
    }

    if effects::filtered(state.effects_enabled, surface) {
        for rect in effects::pieces(surface, clip) {
            let blurred = backdrops
                .get(&effects::key(surface, rect))
                .ok_or_else(|| Error::other("backdrop not prepared"))?;
            frame.blurred(blurred, area(rect))?;
        }
    }

    let image = place.image;
    let scissor = image.clip(content);

    if visible(scissor) {
        let opacity = if state.effects_enabled {
            place.opacity * f32::from(surface.effects.opacity) / 100.0
        } else {
            place.opacity
        };
        frame.blit(surface.id, area(image), area(scissor), opacity)?;
    }

    Ok(())
}
