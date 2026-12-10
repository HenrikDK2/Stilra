use super::image_rect;
use super::{Damage, Surface};
use crate::state::State;
use wm_core::layout::Rect;

/// Id of the highest surface in bottom-to-top `ordered` that supplies every
/// pixel of `area`, so composition can skip the background and all lower content.
/// `cached_blur` lets a surface whose blur cache fills `area` count as cover.
pub(crate) fn top_cover<'a>(
    state: &State,
    ordered: impl Iterator<Item = &'a Surface>,
    area: Rect,
    effects: bool,
    cached_blur: bool,
) -> Option<u32> {
    ordered
        .filter(|surface| covers(state, surface, area, effects, cached_blur))
        .last()
        .map(|surface| surface.id)
}

/// Part of `area` that `surface` fully supplies with opaque pixels, if any:
/// everything lower can be skipped there.
pub(crate) fn occluder(
    state: &State,
    surface: &Surface,
    area: Rect,
    effects: bool,
) -> Option<Rect> {
    let tile = surface.rect?;

    [tile, image_rect(surface)]
        .into_iter()
        .map(|candidate| candidate.clip(area))
        .find(|part| part.w > 0 && part.h > 0 && covers(state, surface, *part, effects, false))
}

fn covers(state: &State, surface: &Surface, area: Rect, effects: bool, cached_blur: bool) -> bool {
    // Pixels under content hidden from captures must be composed.
    if state.capture.exclude.hides(surface.id) || state.overlay_shows(surface.id) {
        return false;
    }

    // Animated windows blend and move; they never cover.
    if surface.visual.is_some() || super::uses_rounded_outline(surface) {
        return false;
    }

    let opaque_border = !surface.border || surface.border_color[3] == 255;

    if !effects
        && surface.stack_root.is_some()
        && let Some(tile) = surface.rect
    {
        let inside = area.clip(surface.content());
        return tile.clip(area) == area
            && (opaque_border || inside == area)
            && (inside.w == 0
                || inside.h == 0
                || image_rect(surface).clip(inside) == inside && opaque_image(surface, inside));
    }

    let opaque = !surface.alpha && (!effects || surface.full_opacity());
    let cached = cached_blur
        && (surface.effects.blur != 0 || surface.effects.frost != 0)
        && surface.blur_covers(area);

    (opaque || cached)
        && surface.rect.is_some_and(|tile| {
            let image = image_rect(surface);
            image.clip(area) == area
                || surface.border
                    && opaque_border
                    && tile.clip(area) == area
                    && image == tile.inset_by(surface.border_width())
        })
}

/// Only exposed pixels need repainting. Keep the entire surface's
/// cached pixels so exposing a covered region needs no client round trip.
/// Surfaces in `hidden` (hidden from captures, which show what lies under
/// them) cover nothing.
pub(crate) fn project(
    dirty: &mut Damage,
    surfaces: &[Surface],
    index: usize,
    has_floats: bool,
    hidden: &[u32],
) {
    let source = &surfaces[index];

    if source.rect.is_none() {
        return;
    }

    let buffer = source.buffer_rect();
    let content = source.content();

    for local in source.damage.iter() {
        let rect = Rect::new(
            buffer.x.saturating_add(local.x),
            buffer.y.saturating_add(local.y),
            local.w,
            local.h,
        )
        .clip(content);

        if source.stack == -2 || has_floats && source.stack_root.is_none() && source.stack <= 0 {
            let occluders = Occluders { surfaces, hidden };
            visible(dirty, rect, occluders, 0, source.stack == -2);
        } else {
            dirty.add(rect);
        }
    }
}

/// Surfaces that may cover damage, minus those hidden from captures.
#[derive(Clone, Copy)]
struct Occluders<'a> {
    surfaces: &'a [Surface],
    hidden: &'a [u32],
}

fn visible(
    dirty: &mut Damage,
    rect: Rect,
    occluders: Occluders<'_>,
    depth: usize,
    background: bool,
) {
    let surfaces = occluders.surfaces;

    // Bound stack use for adversarial layer arrangements. Excess fragments
    // fall back to ordinary composition.
    if depth < 16 {
        for (i, s) in surfaces.iter().enumerate() {
            let above = if background {
                s.stack > -2
            } else {
                s.stack_root.is_some()
            };

            // Animated and peek-faded windows blend; they never cover (see `covers`).
            if !above
                || !s.mapped
                || s.rect.is_none()
                || s.visual.is_some()
                || occluders.hidden.contains(&s.id)
            {
                continue;
            }

            let image = s.buffer_rect().clip(s.content());

            if !opaque_image(s, image) {
                continue;
            }

            let opaque = if image == s.content() {
                s.rect.unwrap()
            } else {
                image
            };
            let cover = rect.clip(opaque);

            if cover.w == 0 || cover.h == 0 {
                continue;
            }

            let right = cover.x + cover.w;
            let bottom = cover.y + cover.h;

            for gap in [
                Rect::new(rect.x, rect.y, rect.w, cover.y - rect.y),
                Rect::new(rect.x, bottom, rect.w, rect.y + rect.h - bottom),
                Rect::new(rect.x, cover.y, cover.x - rect.x, cover.h),
                Rect::new(right, cover.y, rect.x + rect.w - right, cover.h),
            ] {
                if gap.w > 0 && gap.h > 0 {
                    let higher = Occluders {
                        surfaces: &surfaces[i + 1..],
                        ..occluders
                    };

                    visible(dirty, gap, higher, depth + 1, background);
                }
            }
            return;
        }
    }

    dirty.add(rect);
}

pub(super) fn opaque_image(s: &Surface, image: Rect) -> bool {
    if !s.alpha {
        return true;
    }

    let b = s.buffer_rect();

    s.opaque
        .covers(Rect::new(image.x - b.x, image.y - b.y, image.w, image.h))
}
