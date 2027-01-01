use super::{Damage, Surface, image_rect};
use crate::commit::hints::HintsSurfaceOps as _;
use crate::render::hdr_surface::shown::HdrShownState;
use crate::state::State;
use crate::window_management::window::WindowSurface as _;
use wm_core::layout::Rect;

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
        .find(|part| !part.is_empty() && covers(state, surface, *part, effects))
}

fn opaque_border(surface: &Surface, effects: bool) -> bool {
    // A backdrop uses the inactive outline, even on a focused window.
    // Shared coverage must also hold for the visible frame and callbacks.
    !surface.decoration.border
        || surface.decoration.border_color[3] == 255
            && !super::uses_rounded_outline(surface)
            && (!effects || surface.outline_color(false)[3] == 255)
}

fn covers(state: &State, surface: &Surface, area: Rect, effects: bool) -> bool {
    // Pixels under content hidden from captures must be composed.
    if state.capture.exclude.hides(surface.id) || state.overlay_shows(surface.id) {
        return false;
    }

    // Animated windows blend and move; they never cover.
    if surface.visual.is_some() || super::uses_rounded_outline(surface) {
        return false;
    }

    let opaque_border = opaque_border(surface, effects);

    if !effects
        && surface.order.root.is_some()
        && let Some(tile) = surface.rect
    {
        let inside = area.clip(surface.content());
        return tile.clip(area) == area
            && (opaque_border || inside == area)
            && (inside.w == 0
                || inside.h == 0
                || image_rect(surface).clip(inside) == inside && opaque_image(surface, inside));
    }

    let opaque = !surface.image.alpha && (!effects || surface.full_opacity());
    opaque
        && surface.rect.is_some_and(|tile| {
            let image = image_rect(surface);
            image.clip(area) == area
                || surface.decoration.border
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

    super::animated::project_damage(source, |rect| {
        if source.order.layer == -2
            || has_floats && source.order.root.is_none() && source.order.layer <= 0
        {
            let occluders = Occluders { surfaces, hidden };
            visible(dirty, rect, occluders, 0, source.order.layer == -2);
        } else {
            dirty.add(rect);
        }
    });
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
                s.order.layer > -2
            } else {
                s.order.root.is_some()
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

            let opaque = if image == s.content() && opaque_border(s, false) {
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

pub(super) fn opaque_image(surface: &Surface, image: Rect) -> bool {
    if !surface.image.alpha {
        return true;
    }

    let b = surface.buffer_rect();

    surface
        .regions
        .opaque
        .covers(Rect::new(image.x - b.x, image.y - b.y, image.w, image.h))
}
