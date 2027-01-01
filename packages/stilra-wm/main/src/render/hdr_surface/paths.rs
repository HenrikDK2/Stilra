//! How each HDR image reaches the frame: as it is, over the scene, or as its SDR copy.
use crate::commit::hints::HintsSurfaceOps as _;
use crate::render::fill::FillState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::veil::IdleVeilState as _;
use crate::state::access::AccessState as _;
mod shadows;

use super::Path;
use super::foreground;
use super::hdr_content;
use crate::effects::Scene;
use crate::output::output_scale::mixed_hdr;
use crate::render::animated::Placement;
use crate::render::animated::reuse_vec;
use crate::render::hdr_surface::shown::hdr_output_copy;
use crate::render::visibility;
use crate::state::State;
use crate::state::Surface;
use crate::trace::Event;
pub(crate) use shadows::ensure_shadow;
use shadows::has_captured_hdr;
use shadows::prepare_shadows;
#[cfg(feature = "unit-tests")]
use shadows::prepare_shadows_with;
pub(crate) use shadows::release_shadow;
use wm_core::layout::Rect;

thread_local! {
    static ORDER: std::cell::Cell<Vec<&'static Surface>> = Default::default();
}

struct Ordered<'a>(Vec<&'a Surface>);

impl Drop for Ordered<'_> {
    fn drop(&mut self) {
        ORDER.set(reuse_vec(std::mem::take(&mut self.0)));
    }
}

pub(crate) fn plan(state: &mut State, mut gpu: Option<&mut crate::gpu::Renderer>) {
    let unified = gpu.is_some() && crate::gpu::hdr_scene::supports_unified_hdr(state);
    if !prepare(state, gpu.as_deref_mut(), true, unified) {
        // A popup exceeded the partition limit. The regular scene handles it.
        prepare(state, gpu, false, unified);
    }
}

#[cfg(feature = "unit-tests")]
pub(crate) fn plan_unified(state: &mut State) {
    let unified = crate::gpu::hdr_scene::supports_unified_hdr(state);
    if !prepare(state, None, true, unified) {
        prepare(state, None, false, unified);
    }
}

fn prepare(
    state: &mut State,
    mut gpu: Option<&mut crate::gpu::Renderer>,
    textures: bool,
    unified_hdr: bool,
) -> bool {
    let mut foregrounds = std::mem::take(&mut state.hdr.foregrounds);
    foregrounds.clear();
    if (!state.hdr.active && !has_captured_hdr(state)) || state.dirty.is_empty() {
        state.hdr.foregrounds = foregrounds;
        return true;
    }

    super::reread_stale_half_floats(state, |state, index| {
        crate::gpu::dmabuf::pq_read::reread_half_float_on(state, gpu.as_deref_mut(), index)
    });

    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        background: state.desktop_pixel(),
    };

    let mut active = false;
    let drawn = state.drawn_area();
    let several = state.views.several();
    let mut order = Ordered(reuse_vec(ORDER.take()));
    order.0.extend(scene.ordered());

    // Resolve upper paths first so lower HDR images can feed HDR overlays.
    for (i, &surface) in order.0.iter().enumerate().rev() {
        let Some(h) = &surface.image.hdr else {
            continue;
        };

        let Some(place) = Placement::of(surface) else {
            continue;
        };
        if !hdr_content(&h.source) {
            continue;
        }

        active = true;
        let area = place.image.clip(place.content).clip(scene.bounds);

        // The monitor that shows it decides.
        if several && area.clip(drawn).is_empty() {
            continue;
        }

        // Keep the native image under SDR popups. The main scene accumulates
        // their premultiplied pixels over transparent black at this depth.
        let opaque = if surface.visual.is_some() {
            !surface.image.alpha
        } else {
            visibility::opaque_image(surface, area)
        };

        let stretched_gpu = h.is_gpu()
            && surface.visual.is_some()
            && surface
                .scaling
                .placement
                .is_some_and(|p| (place.image.w, place.image.h) != p.physical);

        let resolved = if unified_hdr {
            h.coverage.borrow_mut().clear();
            let direct = !stretched_gpu;
            let over = direct && !opaque;
            let spans_other = several && area.clip(drawn) != area;
            ResolvedPath {
                direct,
                over,
                above: Rect::default(),
                shadow: !direct || spans_other || surface.captured,
            }
        } else {
            let candidate = Candidate {
                surface,
                image: h,
                place: &place,
                area,
                opaque,
            };
            let Some(resolved) =
                resolve_legacy_path(state, &mut foregrounds, &order.0, i, candidate, textures)
            else {
                drop(order);
                state.hdr.foregrounds = foregrounds;
                return false;
            };

            resolved
        };

        let path = path_for(state, surface, h, resolved.direct, resolved.over);

        h.above.set(resolved.above);
        h.shadow.set(resolved.shadow);

        if h.path.replace(Some(path)) != Some(path) {
            state.dirty.add(area);
            state
                .trace
                .push(Event::HdrSurface(surface.id, path.as_str()));
        }
    }

    drop(order);
    state.hdr.foregrounds = foregrounds;
    let captured = prepare_shadows(state, gpu, unified_hdr);

    state.hdr.active = active || captured;
    true
}

struct Candidate<'a> {
    surface: &'a Surface,
    image: &'a super::Image,
    place: &'a Placement,
    area: Rect,
    opaque: bool,
}

struct ResolvedPath {
    direct: bool,
    over: bool,
    above: Rect,
    shadow: bool,
}

fn resolve_legacy_path(
    state: &State,
    foregrounds: &mut super::Foregrounds,
    order: &[&Surface],
    index: usize,
    candidate: Candidate<'_>,
    textures: bool,
) -> Option<ResolvedPath> {
    let Candidate {
        surface,
        image: h,
        place,
        area,
        opaque,
    } = candidate;
    let uppers = &order[index + 1..];
    let mut coverage = h.coverage.borrow_mut();
    coverage.clear();
    let foreground::Stack {
        above,
        fits,
        filtered,
        replay,
    } = foreground::stack(
        state,
        surface,
        area,
        uppers.iter().copied(),
        (!opaque).then_some(&mut coverage),
        textures,
    );
    let direct = fits
        && place.opacity == 1.
        && !(h.is_gpu() && surface.visual.is_some() && surface.scaling.placement.is_some())
        && eligible(state, &order[..index], surface, area);
    let over = direct && !opaque;
    if over && replay {
        let native = if above.is_empty() {
            std::slice::from_ref(&area)
        } else {
            coverage.native.as_slice()
        };

        record_foregrounds(state, foregrounds, uppers, native)?;
    }

    let shadow = !direct || filtered || (over && !above.is_empty()) || surface.captured;
    Some(ResolvedPath {
        direct,
        over,
        above: if direct { above } else { Rect::default() },
        shadow,
    })
}

fn record_foregrounds(
    state: &State,
    foregrounds: &mut super::Foregrounds,
    uppers: &[&Surface],
    native: &[Rect],
) -> Option<()> {
    for upper in uppers.iter().copied().filter(|s| foreground::texture(s)) {
        if state.overlay_shows(upper.id) {
            continue;
        }

        for &piece in native {
            if !foregrounds.add(upper.id, super::image_rect(upper), piece) {
                return None;
            }
        }
    }

    Some(())
}

fn eligible(state: &State, below: &[&Surface], surface: &Surface, area: Rect) -> bool {
    let effects_below = state.render.effects_enabled
        && below.iter().any(|w| {
            w.visual
                .map(crate::animation::Visual::visible)
                .or(w.rect)
                .is_some_and(|r| !r.clip(area).is_empty())
                && (w.material.effects.blur > 0 || w.material.effects.frost > 0)
        });
    // One across several monitors takes the path all of them have.
    state.render.output_color.is_some()
        && area.clip(state.drawn_area()) == area
        && !state.render.anim.scene_overlay()
        && (!mixed_hdr(state)
            || state
                .outputs
                .iter()
                .any(|output| output.hdr && area.clip(output.canvas) == area))
        && !effects_below
        && surface.full_opacity()
        && surface.material.effects.blur == 0
        && surface.material.effects.frost == 0
        && !state.veil_active()
        && !state.capture.covers(area)
}

fn path_for(
    state: &State,
    surface: &crate::state::Surface,
    image: &super::Image,
    direct: bool,
    over: bool,
) -> Path {
    if !direct {
        return Path::Fallback;
    }
    if over {
        return Path::Over;
    }

    if hdr_output_copy(state, surface, &image.source, true) {
        Path::Copy
    } else {
        Path::Direct
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
