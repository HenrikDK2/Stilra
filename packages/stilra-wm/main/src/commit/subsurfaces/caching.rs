//! Test constructor for a subsurface with a cached buffer.

use super::*;
use crate::render::Damage;
use wayland_server::protocol::{wl_buffer, wl_subsurface};
use wm_buffer::staged;

impl Subsurface {
    /// A subsurface that caches `buffer`, without going through the protocol.
    #[cfg(feature = "unit-tests")]
    pub(crate) fn caching(
        role: wl_subsurface::WlSubsurface,
        parent: WlSurface,
        buffer: wl_buffer::WlBuffer,
    ) -> Self {
        Self {
            role,
            parent,
            sync: true,
            offset: (0, 0),
            next_offset: None,
            place: None,
            place_dirty: false,
            cached: true,
            scale: Default::default(),
            opaque: None,
            input_region: Default::default(),
            buffer: staged::Update::Set(buffer),
            lease: None,
            damage: Damage::new(1, 1),
            callbacks: 0,
        }
    }
}
