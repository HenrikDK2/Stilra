//! Underlay save: the composed pixels under hidden content, kept so captures
//! can restore them (`stilra-wm`'s `capture/exclude.rs` decides what is hidden).

use crate::exclusions::Exclusions;
use wm_capture::overlay::Overlay;

/// Marker for capture underlay state: Vulkan readback already carries the
/// underlay in `frame`, and CPU copies fill zeroed pixels on the fly without
/// retaining a full-screen 33 MiB buffer.
#[derive(Default)]
pub struct Underlay;

const BYTES_PER_PIXEL: usize = 4;

/// What captures draw over a copy of `frame`; `None` without exclusions. A
/// Vulkan (`gpu`) readback in `frame` already holds the underlay (render/gpu/underlay.rs).
pub fn overlay<'a>(
    exclude: &'a Exclusions,
    (_underlay, gpu): (&'a Underlay, bool),
    frame: &'a [u8],
    width: i32,
    mask: [u8; 4],
) -> Option<Overlay<'a>> {
    if !exclude.has_overlay() {
        return None;
    }

    Some(Overlay {
        restored: &exclude.layout.restored,
        covered: &exclude.layout.covered,
        mask,
        underlay: if gpu { frame } else { &[] },
        frame,
        stride: width as usize * BYTES_PER_PIXEL,
    })
}
