//! Which buffers the renderer samples in place, in which mode and at which placement.
use stilra_color::ColorDescription;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::dmabuf::Image;
use wm_commit_model::sampling;
use wm_gpu_model::dmabuf::{Imports, Sampling};
use wm_output::scale::surface::Placement;
use wm_state::Surface;

/// `Gain` where `signal_gain` allows it; `Convert` for other packed RGB buffers:
/// ten-bit buffers and those whose description needs a color transform.
#[inline]
pub fn sampling(image: &Image, color: &ColorDescription, adjust: bool) -> Option<Sampling> {
    decide(&image.format, image.yuv.is_some(), color, adjust)
}

/// `sampling` for a buffer of DRM `format`, Y'CbCr or not.
#[inline]
pub fn decide(
    format: &[u8; 4],
    yuv: bool,
    color: &ColorDescription,
    adjust: bool,
) -> Option<Sampling> {
    let packed = !yuv
        && matches!(
            format,
            b"AR24" | b"XR24" | b"AB24" | b"XB24" | b"AR30" | b"XR30" | b"AB30" | b"XB30"
        );
    let ten_bit = !yuv && format[2] == b'3';

    // Half-float RGB is light, never a signal the renderer scales: always converted.
    if !yuv && wm_buffer::dmabuf::is_half_float(format) {
        return Some(Sampling::Convert);
    }

    match signal_gain(format, color, adjust) {
        Some(gain) if !ten_bit => Some(Sampling::Gain(gain)),
        _ if packed => Some(Sampling::Convert),
        _ => None,
    }
}

fn signal_gain(format: &[u8; 4], color: &ColorDescription, adjust: bool) -> Option<f32> {
    if *color == ColorDescription::default() {
        return Some(1.);
    }

    match format {
        b"AB24" | b"XB24" | b"AR24" | b"XR24" if adjust && color.is_sdr_passthrough() => Some(1.),
        _ => None,
    }
}

/// Whether `mode` can draw `image` under `placement`.
#[inline]
pub fn places(mode: Sampling, image: &Image, placement: Placement) -> bool {
    match mode {
        Sampling::Gain(_) => sampling::samples_placement(image, placement),
        Sampling::Convert => sampling::converts_placement(image, placement),
    }
}

pub trait ImportsPlacement {
    /// Whether the imported `buffer` can be drawn in `mode` as `placement` (none: 1:1).
    /// Conversion samples the buffer itself, so an eight-bit one needs a device that filters
    /// it to be scaled as the CPU path does. Ten-bit ones are not filtered.
    fn places(
        &self,
        buffer: (&WlBuffer, &Image),
        mode: Sampling,
        placement: Option<Placement>,
    ) -> bool;
    /// Whether surface `id`, whose sampled `buffer` stays, can be drawn as `placement`.
    fn keeps(&self, id: u32, buffer: (&WlBuffer, &Image), placement: Placement) -> bool;
}

impl ImportsPlacement for Imports {
    #[inline]
    fn places(
        &self,
        (buffer, image): (&WlBuffer, &Image),
        mode: Sampling,
        placement: Option<Placement>,
    ) -> bool {
        placement.is_none_or(|placement| {
            places(mode, image, placement)
                && (mode != Sampling::Convert
                    || image.ten_bit()
                    || placement.physical == (placement.crop.2, placement.crop.3)
                    || matches!(self.buffers.get(buffer),
                        Some((Some(texture), _)) if texture.filters_linear()))
        })
    }

    #[inline]
    fn keeps(&self, id: u32, buffer: (&WlBuffer, &Image), placement: Placement) -> bool {
        self.stale
            .get(&id)
            .is_some_and(|&mode| self.places(buffer, mode, Some(placement)))
    }
}

/// Whether the renderer can keep sampling the buffer `surface` shows as `placement`.
#[inline]
pub fn keeps_sampling(
    gpu: &Option<wm_state::GpuRenderer>,
    surface: &Surface,
    buffer: &WlBuffer,
    placement: Placement,
) -> bool {
    let (Some(gpu), Some(image)) = (gpu, buffer.data::<Image>()) else {
        return false;
    };

    gpu.imports.keeps(surface.id, (buffer, image), placement)
}

#[cfg(test)]
mod tests;
