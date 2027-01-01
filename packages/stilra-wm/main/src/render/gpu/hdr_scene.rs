//! Unified 10-bpc Gamma 2.2 HDR compositing (`Kind::HdrScene`, `1.0 = peak_comp`)
//! for pure HDR GPU outputs: mode selection, native HDR surface quads, post-capture
//! veil/pointer/indicator overlays, and scanout + on-demand SDR capture submission.
use super::scene::area;
use super::scene::visible;
use crate::output::output_scale::mixed_hdr;
use crate::render::animated::Placement;
use crate::render::effects::animated::EffectsAnimatedSurface as _;
use crate::render::gpu::capture::CaptureStateOps as _;
use crate::render::hdr_surface;
use crate::render::hdr_surface::shown::hdr_output_copy;
use crate::render::output_color::SceneColor;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::State;
use crate::state::Surface;
use crate::state::access::AccessState as _;
use std::io::Result;
use std::os::fd::OwnedFd;
use stilra_sys_vulkan::vk::Area;
use stilra_sys_vulkan::vk::CapturePlanes;
use stilra_sys_vulkan::vk::ColorQuad;
use stilra_sys_vulkan::vk::HdrPostCapture;
use stilra_sys_vulkan::vk::HdrSceneParams;
use stilra_sys_vulkan::vk::HdrSceneSubmit;
use stilra_sys_vulkan::vk::Paint;
use wayland_server::Resource;
use wm_core::layout::Rect;
use wm_core::sprite::sprite_rect;

/// Re-exports `hdr::shader` for `OutputColor`'s unified HDR transform helpers.
pub(crate) fn shader_color(
    transform: &stilra_color::Transform,
    opaque: bool,
) -> stilra_sys_vulkan::shaders::Color {
    super::hdr::shader(transform, opaque)
}

/// Whether this output supports the unified 10-bpc Gamma 2.2 HDR scene pass
/// (a pure HDR output, not a legacy single-canvas mixed HDR+SDR desktop).
pub(crate) fn supports_unified_hdr(state: &State) -> bool {
    state.render.output_color.is_some() && !mixed_hdr(state) && state.render.sdr_output.is_none()
}

/// Whether this frame on a pure HDR output should composite in the unified
/// 10-bpc Gamma 2.2 HDR scene instead of the single-pass Direct-to-PQ opaque fast path.
pub(crate) fn use_unified_hdr_scene(state: &State) -> bool {
    let Some(output) = state.render.output_color.as_deref() else {
        return false;
    };
    if mixed_hdr(state) || state.render.sdr_output.is_some() {
        return false;
    }

    output.needs_icc_pass()
        || state.render.anim.overview.visible()
        || has_visible_hdr_content(state)
        || has_filtered_backdrop(state)
        || sprite_over_hdr_codes(state)
}

/// Syncs the tracked unified HDR mode with the current frame state. On any
/// transition, updates `*hdr_scene`, dirties `state.drawn_area()` even when
/// `state.dirty` started empty, and returns `true` so callers drop cached layers.
pub(super) fn sync_mode(hdr_scene: &mut bool, state: &mut State) -> bool {
    let active = use_unified_hdr_scene(state);
    if *hdr_scene == active {
        return false;
    }

    *hdr_scene = active;
    state.dirty.add(state.drawn_area());
    true
}

/// Unified HDR scene parameters when this frame uses the unified 10-bpc HDR pass.
pub(super) fn params_if_active(state: &State) -> Option<HdrSceneParams> {
    use_unified_hdr_scene(state)
        .then_some(state.render.output_color.as_deref())
        .flatten()
        .map(crate::render::output_color::OutputColor::hdr_scene_params)
}

/// Bitwise cache key derived from already-computed unified HDR scene parameters.
pub(super) fn params_key_of(params: Option<HdrSceneParams>) -> Option<[u32; 14]> {
    let params = params?;
    Some([
        params.peak_comp.to_bits(),
        params.sdr_white_g22.to_bits(),
        params.sdr_to_hdr[0][0].to_bits(),
        params.sdr_to_hdr[0][1].to_bits(),
        params.sdr_to_hdr[0][2].to_bits(),
        params.sdr_to_hdr[0][3].to_bits(),
        params.sdr_to_hdr[1][0].to_bits(),
        params.sdr_to_hdr[1][1].to_bits(),
        params.sdr_to_hdr[1][2].to_bits(),
        params.sdr_to_hdr[1][3].to_bits(),
        params.sdr_to_hdr[2][0].to_bits(),
        params.sdr_to_hdr[2][1].to_bits(),
        params.sdr_to_hdr[2][2].to_bits(),
        params.sdr_to_hdr[2][3].to_bits(),
    ])
}

/// Bitwise cache key for blur caches and kept overview layers so tuning, white,
/// temperature, or mode switches rebuild Gamma 2.2 `H` caches automatically.
pub(super) fn params_key(state: &State) -> Option<[u32; 14]> {
    params_key_of(params_if_active(state))
}

/// Whether `surface` carries HDR content whose native texture is painted via `color_quad`.
pub(super) fn is_hdr_surface(surface: &Surface) -> bool {
    surface
        .image
        .hdr
        .as_deref()
        .is_some_and(|image| hdr_surface::hdr_content(image.native().2))
}

/// Draws a color-managed or HDR surface directly into the active unified Gamma 2.2 HDR
/// pass via `Paint::color_quad` when its native texture is live. Returns `true` if handled.
pub(super) fn draw_native_surface(
    state: &State,
    frame: &mut Paint<'_>,
    surface: &Surface,
    place: &Placement,
    clip: Rect,
    opacity: f32,
) -> Result<bool> {
    let Some(output) = state.render.output_color.as_deref() else {
        return Ok(false);
    };
    let Some(image) = surface.image.hdr.as_deref() else {
        return Ok(false);
    };
    if !hdr_surface::hdr_content(image.native().2) {
        return Ok(false);
    }

    let native_ready = image.is_gpu() || {
        let expected = (surface.image.w.max(0) as usize)
            .checked_mul(surface.image.h.max(0) as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        expected.is_some_and(|bytes| bytes > 0 && image.native().0.len() == bytes)
    };
    let has_native = native_ready
        && (image.output_path().is_some()
            || (state.render.anim.overview.visible() && supports_unified_hdr(state)));
    if !has_native {
        return Ok(false);
    }

    let scissor = place.image.clip(place.content).clip(clip);
    if !visible(scissor) {
        return Ok(true);
    }

    let (_, _, source) = image.native();
    let opaque = (state.render.effects_enabled && surface.material.force_opaque)
        || !surface.image.alpha
        || (surface.visual.is_none()
            && place.image == surface.buffer_rect()
            && crate::render::visibility::opaque_image(surface, scissor));
    let copy = hdr_output_copy(state, surface, source, opaque);

    let mut color = output.hdr_quad_color(source, copy, opaque);
    let viewport = if image.is_gpu() {
        native_viewport(surface, place.image, &mut color)
    } else {
        place.image
    };

    frame.color_quad(
        super::hdr::native_texture(surface.id),
        ColorQuad {
            viewport: area(viewport),
            clip: area(scissor),
            color: &color,
            opacity,
            opaque,
        },
    )?;

    Ok(true)
}

fn native_viewport(
    surface: &Surface,
    place_image: Rect,
    color: &mut stilra_sys_vulkan::shaders::Color,
) -> Rect {
    let Some(placement) = surface.scaling.placement else {
        return place_image;
    };

    if (place_image.w, place_image.h) == placement.physical {
        return super::dmabuf::converted_area(surface, (place_image.x, place_image.y), color)
            .unwrap_or(place_image);
    }

    let Some(buffer) = surface
        .dma
        .current
        .as_ref()
        .and_then(Resource::data::<wm_buffer::dmabuf::Image>)
    else {
        return place_image;
    };

    scale_crop_viewport((buffer.width, buffer.height), placement.crop, place_image)
}

/// Scales a cropped buffer's full viewport so `crop` inside `buffer` lands on `place`.
pub(super) fn scale_crop_viewport(
    buffer: (i32, i32),
    crop: (i32, i32, i32, i32),
    place: Rect,
) -> Rect {
    let (cx, cy, cw, ch) = crop;
    if cw <= 0 || ch <= 0 || (cx, cy, cw, ch) == (0, 0, buffer.0, buffer.1) {
        return place;
    }

    let scale_i32 = |num: i32, mul: i32, den: i32| -> i32 {
        let value = (f64::from(num) * f64::from(mul) / f64::from(den)).round();
        value.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    };
    Rect::new(
        place.x.saturating_sub(scale_i32(cx, place.w, cw)),
        place.y.saturating_sub(scale_i32(cy, place.h, ch)),
        scale_i32(buffer.0, place.w, cw).max(1),
        scale_i32(buffer.1, place.h, ch).max(1),
    )
}

/// Ends the unified Gamma 2.2 HDR pass, converts active SDR captures via `HDR_TO_SDR`,
/// PQ-encodes damaged rects (with optional 3D ICC cube), applies display-only veil,
/// software pointer and PQ share indicators, and submits the frame.
pub(super) fn submit(state: &State, paint: Paint<'_>) -> Result<OwnedFd> {
    let output = state
        .render
        .output_color
        .as_deref()
        .expect("HDR scene requires output_color");
    let drawn = state.drawn_area();
    let bounds = state.bounds();
    let damage: Vec<Area> = state
        .dirty
        .iter()
        .map(|rect| rect.clip(drawn).clip(bounds))
        .filter(|rect| visible(*rect))
        .map(area)
        .collect();

    let icc = output.icc_grid().map(|_| super::color::HDR_LUT);
    let sdr_capture = matches!(
        state.gpu_capture_planes(),
        CapturePlanes::Scene | CapturePlanes::SceneAndPq
    )
    .then(|| output.sdr_capture_color());

    let shade = super::display::sdr_shade(state);
    let sprites = super::cursor::sdr_sprites(state);
    let overlay: Vec<(Area, [f32; 4])> = super::scene::indicator(state, true).collect();

    paint.submit_hdr_scene(
        damage,
        HdrSceneSubmit {
            icc,
            sdr_capture: sdr_capture.as_ref(),
            post_capture: HdrPostCapture {
                shade: &shade,
                sprites: &sprites,
                overlay: &overlay,
            },
            dither: true,
        },
    )
}

fn has_visible_hdr_content(state: &State) -> bool {
    let drawn = state.drawn_area();
    let several = state.views.several();
    let bounds = state.bounds();
    state.surfaces.iter().any(|surface| {
        if !is_hdr_surface(surface) {
            return false;
        }

        let Some(place) = Placement::of(surface) else {
            return false;
        };

        let rect = place.image.clip(place.content).clip(bounds);
        visible(rect) && (!several || visible(rect.clip(drawn)))
    })
}

fn has_filtered_backdrop(state: &State) -> bool {
    if !state.render.effects_enabled {
        return false;
    }

    let drawn = state.drawn_area();
    let several = state.views.several();
    state.surfaces.iter().any(|surface| {
        super::effects::filtered(true, surface)
            && surface.backdrop_shown().is_some_and(|rect| {
                let clipped = if several { rect.clip(drawn) } else { rect };
                visible(clipped) && super::effects::pieces(surface, clipped).next().is_some()
            })
    })
}

fn sprite_over_hdr_codes(state: &State) -> bool {
    let Some(pointer) = state.pointer.cursor.pass else {
        return false;
    };

    let sprite = sprite_rect(pointer, state.pointer.cursor.image()).clip(state.drawn_area());
    visible(sprite) && !crate::render::sprite::sdr_under(state, sprite)
}

#[cfg(feature = "unit-tests")]
mod tests;
