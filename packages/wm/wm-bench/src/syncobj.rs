//! Explicit sync for bench dma-buf commits (`WM_BENCH_SYNCOBJ=1`).
//!
//! Each commit carries an acquire point the client signals before the commit, as a GPU
//! that finished rendering would: the row measures wm's per-commit syncobj cost. Release
//! points go to one timeline; buffer reuse still follows `wl_buffer.release`.
use std::error::Error;
use std::os::fd::AsFd;

use stilra_sys::drm::syncobj::{SyncDevice, Timeline};
use wayland_client::{
    Dispatch, QueueHandle, delegate_noop, globals::GlobalList, protocol::wl_surface,
};

use wayland_protocols::wp::linux_drm_syncobj::v1::client::{
    wp_linux_drm_syncobj_manager_v1::WpLinuxDrmSyncobjManagerV1,
    wp_linux_drm_syncobj_surface_v1::WpLinuxDrmSyncobjSurfaceV1,
    wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1,
};

use crate::surface::Surface;

delegate_noop!(Surface: ignore WpLinuxDrmSyncobjManagerV1);
delegate_noop!(Surface: ignore WpLinuxDrmSyncobjSurfaceV1);
delegate_noop!(Surface: ignore WpLinuxDrmSyncobjTimelineV1);

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) fn requested() -> bool {
    std::env::var("WM_BENCH_SYNCOBJ").as_deref() == Ok("1")
}

/// One timeline and the protocol object wm imported it as.
struct Shared {
    timeline: Timeline,
    object: WpLinuxDrmSyncobjTimelineV1,
}

/// Acquire and release timelines of the bench surface.
pub(crate) struct ExplicitSync {
    surface: WpLinuxDrmSyncobjSurfaceV1,
    acquire: Shared,
    release: Shared,
    point: u64,
}

impl ExplicitSync {
    pub(crate) fn new<State>(
        globals: &GlobalList,
        queue_handle: &QueueHandle<State>,
        surface: &wl_surface::WlSurface,
    ) -> Result<Self>
    where
        State: Dispatch<WpLinuxDrmSyncobjManagerV1, ()>
            + Dispatch<WpLinuxDrmSyncobjSurfaceV1, ()>
            + Dispatch<WpLinuxDrmSyncobjTimelineV1, ()>
            + 'static,
    {
        let device = SyncDevice::open().ok_or("no render node with timeline syncobjs")?;
        let manager = globals.bind::<WpLinuxDrmSyncobjManagerV1, _, _>(queue_handle, 1..=1, ())?;

        let share = |timeline: Timeline| -> Result<Shared> {
            let object = manager.import_timeline(timeline.export()?.as_fd(), queue_handle, ());

            Ok(Shared { timeline, object })
        };

        Ok(Self {
            surface: manager.get_surface(surface, queue_handle, ()),
            acquire: share(device.create()?)?,
            release: share(device.create()?)?,
            point: 0,
        })
    }

    /// Signals the next acquire point and sets the points of the commit about to be sent.
    pub(crate) fn points(&mut self) -> Result<()> {
        self.point += 1;
        self.acquire.timeline.signal(self.point)?;

        let (high, low) = ((self.point >> 32) as u32, self.point as u32);
        self.surface
            .set_acquire_point(&self.acquire.object, high, low);
        self.surface
            .set_release_point(&self.release.object, high, low);

        Ok(())
    }
}
