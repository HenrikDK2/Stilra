//! Underlay save: the composed pixels under hidden content, kept so captures
//! can restore them. The overlay itself is built by `stilra-wm`'s `capture/underlay.rs`.

/// Marker for capture underlay state: Vulkan readback already carries the
/// underlay in `frame`, and CPU copies fill zeroed pixels on the fly without
/// retaining a full-screen 33 MiB buffer.
#[derive(Default)]
pub struct Underlay;
