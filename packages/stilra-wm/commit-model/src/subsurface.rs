//! What a surface keeps while it is a subsurface.
use crate::direct::DirectPresent;
use wayland_server::{
    Resource,
    protocol::{wl_buffer, wl_subsurface, wl_surface::WlSurface},
};
use wm_buffer::staged;
use wm_core_api::{damage::Damage, layout::Rect};
use wm_output::scale::{Scale, surface::Geometry};

pub struct Subsurface {
    pub role: wl_subsurface::WlSubsurface,
    pub parent: WlSurface,
    pub sync: bool,
    pub offset: (i32, i32),
    pub next_offset: Option<(i32, i32)>,
    /// Pending sibling rank relative to the parent (zero), bounded by sibling count.
    pub place: Option<isize>,
    pub place_dirty: bool,
    pub cached: bool,
    pub scale: Geometry,
    pub opaque: Option<stilra_scale::Region>,
    pub input_region: staged::Update<stilra_scale::Region>,
    pub buffer: staged::Update<wl_buffer::WlBuffer>,
    pub lease: Option<DirectPresent>,
    pub damage: Damage,
    pub callbacks: usize,
}

impl Subsurface {
    /// Position relative to the parent surface, as last applied by a parent commit.
    #[inline]
    pub fn offset(&self) -> (i32, i32) {
        self.offset
    }

    /// The buffer the cached commit attaches (a commit moves it here before it applies).
    #[inline]
    pub fn cached_buffer(&self) -> Option<&wl_buffer::WlBuffer> {
        self.buffer.as_set()
    }

    /// Whether a cached commit waiting for the parent attaches `buffer`.
    #[inline]
    pub fn caches(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.buffer.as_set() == Some(buffer)
    }

    #[inline]
    pub fn replace_buffer(&mut self, next: staged::Update<wl_buffer::WlBuffer>) {
        if next.is_preserved() || self.buffer == next {
            return;
        }

        self.lease = next.as_set().and_then(DirectPresent::from_resource);
        if let staged::Update::Set(old) = std::mem::replace(&mut self.buffer, next)
            && old.data::<wm_buffer::dmabuf::Image>().is_some()
            && old.is_alive()
        {
            old.release();
        }
    }
}

impl Subsurface {
    /// Where the subsurface's image of `size` lies inside `parent`.
    #[inline]
    pub fn placed(&self, parent: Rect, scale: Scale, size: (i32, i32)) -> Rect {
        let (x, y) = self.offset();
        Rect::new(
            parent.x.saturating_add(scale.to_physical(x)),
            parent.y.saturating_add(scale.to_physical(y)),
            size.0,
            size.1,
        )
    }

    /// A subsurface that caches `buffer`, without going through the protocol.
    #[cfg(feature = "unit-tests")]
    pub fn caching(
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
