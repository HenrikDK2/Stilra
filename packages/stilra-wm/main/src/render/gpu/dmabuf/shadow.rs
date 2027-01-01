//! SDR shadows of converted dma-bufs (`Sampling::Convert`). Where the copier
//! path reads the buffer back and tone-maps it on the CPU
//! (`render/hdr_surface/mirror.rs`), the renderer draws the shadow on the GPU from the
//! buffer it samples: the same `Transform` to the default SDR description,
//! evaluated by SHADOW into the surface texture the scene draws.
use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::scaled::sampling;
use crate::scale::surface::Placement;
use crate::state::Surface;
use std::collections::HashMap;
use std::io::Result;
use stilra_color::{ColorDescription, Options, Transform};
use stilra_sys_vulkan::shaders;
use stilra_sys_vulkan::vk::{SteppedColor as _, Uploads};
use wm_buffer::dmabuf::Image;

use super::super::scene::area;
use super::Sampling;
use wayland_server::Resource;
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod tests;

/// Per-frame parameters for binding an imported dma-buf.
#[derive(Clone, Copy)]
pub(crate) struct Bind {
    pub(crate) alpha: bool,
    pub(crate) refresh: bool,
    pub(crate) white: f32,
}

/// What a shadow texture holds, besides the buffer contents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Drawn {
    /// The source description it was converted from.
    source: ColorDescription,
    /// Destination SDR reference white in cd/m², encoded as `f32::to_bits`.
    white_bits: u32,
    /// Transparent: a linear-light overlay paints over its SDR backdrop.
    clear: bool,
    alpha: bool,
}

/// Whether `mode` can draw `image` under `placement`.
pub(super) fn places(mode: Sampling, image: &Image, placement: Placement) -> bool {
    match mode {
        Sampling::Gain(_) => sampling::samples_placement(image, placement),
        Sampling::Convert => sampling::converts_placement(image, placement),
    }
}

/// Where the renderer draws the whole buffer it converts for `surface`, whose image is at
/// `origin`, with `color` for the texels it takes there; none for the image itself.
pub(crate) fn converted_area(
    surface: &Surface,
    origin: (i32, i32),
    color: &mut shaders::Color,
) -> Option<Rect> {
    let placement = surface.scaling.placement?;
    let image = surface.dma.current.as_ref()?.data::<Image>()?;
    let rect = sampling::converted_area(image, placement, origin);

    if sampling::steps_texels(image, placement) {
        *color = color.stepped(area(rect));
    }

    Some(rect)
}

/// The description `surface`'s buffer converts from, as `hdr_surface::import` reads it.
pub(super) fn source(surface: &Surface) -> ColorDescription {
    surface
        .image
        .hdr
        .as_deref()
        .map_or(*surface.current_color(), |image| *image.native().2)
}

/// Push constants converting `source` to the SDR shadow, as `hdr_mirror` does.
pub(super) fn transform(
    source: &ColorDescription,
    alpha: bool,
    clear: bool,
    white: f32,
) -> shaders::Color {
    let dst = crate::render::hdr_surface::sdr_description(white);
    let transform = Transform::from_surface(source, &dst, Options::default());
    let mut color = super::super::hdr::shader(&transform, !alpha);

    if clear {
        color.src_tf |= shaders::SHADOW_CLEAR;
    }

    color
}

/// Redraws the shadow of `surface`, whose buffer this frame samples as its
/// native texture, when `bind.refresh`, a new target or a changed source asks for it.
pub(super) fn draw(
    uploads: &mut Uploads<'_>,
    surface: &Surface,
    bind: Bind,
    shadows: &mut HashMap<u32, Drawn>,
) -> Result<()> {
    let (width, height) = (surface.image.w as u32, surface.image.h as u32);
    let clear = surface.image.hdr.as_ref().is_some_and(|image| {
        image.output_path() == Some(crate::render::hdr_surface::Path::Over) && !image.shadow.get()
    });
    // The light pass paints a "direct" or "copy" image over every pixel of the
    // shadow, and no capture or SDR output sees it (`hdr_surface::plan`): the
    // CPU path draws none either, and the scene skips the surface
    // (`lazy::shadowless`). Free it; leaving the path allocates and redraws it.
    if super::super::lazy::shadowless(surface) {
        uploads.release_shadow_target(surface.id);
        shadows.remove(&surface.id);
        return Ok(());
    }

    let _shadow = stilra_trace::profile::span!("shadow");
    let fresh = uploads.shadow_target(surface.id, width, height)?;

    let white = crate::render::hdr_surface::sdr_description(bind.white)
        .luminance
        .reference_white;
    let drawn = Drawn {
        source: source(surface),
        white_bits: white.to_bits(),
        clear,
        alpha: surface.image.alpha,
    };

    // A cleared shadow holds no pixels of the buffer, so new commits keep it.
    let unchanged = shadows.get(&surface.id) == Some(&drawn);

    if !fresh && unchanged && (clear || !bind.refresh) {
        return Ok(());
    }

    let mut color = transform(&drawn.source, drawn.alpha, drawn.clear, white);
    let target = converted_area(surface, (0, 0), &mut color).map(area);
    let native = super::super::hdr::native_texture(surface.id);
    uploads.convert_in(native, surface.id, target, &color)?;
    shadows.insert(surface.id, drawn);

    Ok(())
}
