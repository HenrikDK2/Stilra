//! Numeric evidence for scale work. No clocks or image reads off capture.
use stilra_trace::profile::{self, Span};
use wm_output::scale::surface::Placement;
use wm_state::Surface;

pub fn scaling(
    surface: &Surface,
    placement: Placement,
    route: u64,
    size: (i32, i32),
) -> Option<Span> {
    profile::span!("scale-path", {
        use wayland_server::Resource;
        let size = if route == 3 {
            surface
                .dma
                .current
                .as_ref()
                .and_then(|b| b.data::<wm_buffer::dmabuf::Image>())
                .map_or((0, 0), |image| (image.width, image.height))
        } else {
            size
        };
        let (x, y, w, h) = placement.crop;
        let flags = route
            | u64::from(placement.transform.0) << 4
            | u64::from(surface.image.alpha) << 8
            | u64::from(surface.image.ten_bit) << 9;
        let damage = surface
            .damage
            .iter()
            .map(|r| (r.w.max(0) as u64) * (r.h.max(0) as u64))
            .sum::<u64>();
        [
            surface.id.into(),
            pack_pair(size) << 32 | pack_pair(placement.physical),
            pack_pair((x, y)) << 32 | pack_pair((w, h)),
            flags << 48 | damage.min((1 << 48) - 1),
        ]
    })
}

/// A width and height as one trace argument.
pub fn pack_pair((w, h): (i32, i32)) -> u64 {
    (u64::from(w.clamp(0, i32::from(u16::MAX)) as u16) << 16)
        | u64::from(h.clamp(0, i32::from(u16::MAX)) as u16)
}

#[cfg(test)]
mod tests;
