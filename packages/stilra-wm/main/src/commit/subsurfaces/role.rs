//! What a surface keeps while it is a subsurface.
use crate::render::Damage;
use wayland_server::{
    Resource,
    protocol::{wl_buffer, wl_subsurface, wl_surface::WlSurface},
};
use wm_buffer::staged;

pub struct Subsurface {
    pub role: wl_subsurface::WlSubsurface,
    pub parent: WlSurface,
    pub(crate) sync: bool,
    pub(crate) offset: (i32, i32),
    pub(crate) next_offset: Option<(i32, i32)>,
    /// Pending sibling rank relative to the parent (zero), bounded by sibling count.
    pub(crate) place: Option<isize>,
    pub(crate) place_dirty: bool,
    pub(crate) cached: bool,
    pub(crate) scale: crate::scale::surface::Geometry,
    pub(crate) opaque: Option<crate::effects::Region>,
    pub(crate) input_region: crate::state::InputRegionUpdate,
    pub(crate) buffer: staged::Update<wl_buffer::WlBuffer>,
    pub(crate) lease: Option<crate::render::direct::DirectPresent>,
    pub(crate) damage: Damage,
    pub(crate) callbacks: usize,
}

impl Subsurface {
    /// Position relative to the parent surface, as last applied by a parent commit.
    pub(crate) fn offset(&self) -> (i32, i32) {
        self.offset
    }

    /// The buffer the cached commit attaches (a commit moves it here before it applies).
    pub(crate) fn cached_buffer(&self) -> Option<&wl_buffer::WlBuffer> {
        self.buffer.as_set()
    }

    /// Whether a cached commit waiting for the parent attaches `buffer`.
    pub(crate) fn caches(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.buffer.as_set() == Some(buffer)
    }

    pub(crate) fn replace_buffer(&mut self, next: staged::Update<wl_buffer::WlBuffer>) {
        if next.is_preserved() || self.buffer == next {
            return;
        }

        self.lease = next
            .as_set()
            .and_then(crate::render::direct::DirectPresent::from_resource);
        if let staged::Update::Set(old) = std::mem::replace(&mut self.buffer, next)
            && old.data::<wm_buffer::dmabuf::Image>().is_some()
            && old.is_alive()
        {
            old.release();
        }
    }
}
