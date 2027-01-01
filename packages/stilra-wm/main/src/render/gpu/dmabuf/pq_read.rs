//! Host pixels of half-float dma-bufs. No CPU reader decodes FP16: the frame
//! that samples the buffer renders it into a ten-bit PQ copy
//! (`Uploads::read_pq`), which lands in `surface.pixels` once that frame
//! completes (`State::land_half_float`), described as PQ BT.2020.
use super::{Imports, Sampling, shadow};
use crate::capture::WindowIntake as _;
#[cfg(feature = "unit-tests")]
pub(crate) use crate::commit::dmabuf::sampled::half_float::reread_half_float_with;
pub(crate) use crate::commit::dmabuf::sampled::half_float::{
    reread_half_float, reread_half_float_on,
};
use crate::{
    commit::{color::ColorSurfaceOps as _, dmabuf::half::DmabufHalfStateOps as _},
    state::{State, Surface},
};
use std::{io::Result, sync::LazyLock};
use stilra_color::{ColorDescription, Options, Primaries, Transfer, Transform};
use stilra_sys_vulkan::{shaders, vk::Uploads};
use wayland_server::Resource;
use wm_buffer::dmabuf::Image;

#[cfg(feature = "unit-tests")]
mod tests;

static PQ_COPY: LazyLock<ColorDescription> = LazyLock::new(|| {
    let mut pq = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..ColorDescription::default()
    };
    pq.luminance.max = 10000.;
    pq
});

/// What the PQ copy holds: absolute light as BT.2020 PQ codes.
pub(super) fn pq_copy() -> &'static ColorDescription {
    &PQ_COPY
}

/// BT.2020 PQ copy description anchoring relative sources (scRGB) to `white` cd/m².
pub(super) fn pq_copy_at(white: f32) -> ColorDescription {
    let mut pq = *pq_copy();
    pq.luminance.reference_white = crate::render::hdr_surface::sdr_description(white)
        .luminance
        .reference_white;
    pq
}

/// What `surface.pixels` hold: the PQ copy of a half-float buffer
/// (`State::land_half_float`), otherwise the current description.
pub(crate) fn pixels_color(surface: &Surface) -> &ColorDescription {
    let half_float = surface
        .dma
        .current
        .as_ref()
        .and_then(|buffer| buffer.data::<Image>());

    if surface.x.client.is_none() && half_float.is_some_and(Image::half_float) {
        &PQ_COPY
    } else {
        surface.current_color()
    }
}

pub(in crate::render::gpu) trait ImportsReads {
    /// Records the PQ copy of `surface`, whose buffer this frame binds under
    /// its native texture, when a reader asked for it.
    fn record_read(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        white: f32,
    ) -> Result<()>;
}

impl ImportsReads for Imports {
    fn record_read(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        white: f32,
    ) -> Result<()> {
        if self.stale.get(&surface.id) != Some(&Sampling::Convert)
            || !self.reads.wanted.remove(&surface.id)
        {
            return Ok(());
        }

        let Some(buffer) = surface.dma.current.clone() else {
            return Ok(());
        };

        let white = crate::render::hdr_surface::sdr_description(white)
            .luminance
            .reference_white;
        let color = read_color(&shadow::source(surface), surface.image.alpha, white);
        let native = super::super::hdr::native_texture(surface.id);
        // Readers resample the copy as they would the buffer, which may be shown scaled.
        let Some(size) = buffer
            .data::<Image>()
            .map(|image| (image.width as u32, image.height as u32))
        else {
            return Ok(());
        };
        uploads.read_pq((native, surface.id), size, &color)?;
        self.reads.recorded.insert(surface.id, (buffer, white));

        Ok(())
    }
}

/// Push constants rendering a buffer of description `source` into its PQ copy.
fn read_color(source: &ColorDescription, alpha: bool, white: f32) -> shaders::Color {
    let dst = if matches!(
        source.transfer,
        Transfer::Linear | Transfer::Gamma22 | Transfer::Srgb
    ) {
        pq_copy_at(white)
    } else {
        *pq_copy()
    };

    let transform = Transform::from_surface(source, &dst, Options::default());
    super::super::hdr::shader(&transform, !alpha)
}

/// Lands the reads of the frame that just completed; one not yet readable
/// waits for the next frame that binds its buffer.
pub(crate) fn land_reads(state: &mut State) {
    let Some(gpu) = state.render.gpu.as_mut() else {
        return;
    };

    if gpu.imports.reads.recorded.is_empty() {
        return;
    }

    let recorded: Vec<_> = gpu.imports.reads.recorded.drain().collect();

    for (id, (buffer, white)) in recorded {
        let gpu = state.render.gpu.as_mut().expect("renderer landing reads");

        let pixels = match gpu.core.canvas.take_pq(id) {
            Ok(Some(pixels)) => pixels.to_vec(),
            Ok(None) => {
                gpu.imports.reads.wanted.insert(id);
                continue;
            }
            Err(_) => continue,
        };

        let index = state.surfaces.iter().position(|surface| surface.id == id);
        let half_float = buffer.data::<Image>().is_some_and(Image::half_float);

        if let Some(index) = index.filter(|_| half_float) {
            state.land_half_float(index, &buffer, &pixels, white, State::capture_commit);
        }
    }
}
