//! Explicit sync for bench dma-buf commits (`WM_BENCH_SYNCOBJ=1`).
//!
//! Each commit publishes an acquire point and a release point on its slot's timeline.
//! A rendered slot publishes a GPU completion fence and waits for its release before reuse.
use std::error::Error;
use std::os::fd::{AsFd, OwnedFd};

use stilra_sys::drm::syncobj::{SyncDevice, Timeline};
use stilra_sys::event::Poll;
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
    releases: [Shared; 2],
    submitted: [u64; 2],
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
            releases: [share(device.create()?)?, share(device.create()?)?],
            submitted: [0; 2],
            point: 0,
        })
    }

    /// Wait only if the previous consumer still holds the selected slot.
    pub(crate) fn wait_release(&self, slot: usize) -> Result<()> {
        let point = self.submitted[slot];
        let timeline = &self.releases[slot].timeline;

        if point != 0 && !timeline.signaled(point)? {
            let poll = Poll::new()?;
            let _event = timeline.watch_point(point, &poll, 1)?;
            poll.wait()?;
        }

        Ok(())
    }

    /// Attach the GPU completion fence, or signal an already finished update.
    pub(crate) fn points(&mut self, slot: usize, fence: Option<OwnedFd>) -> Result<()> {
        self.point += 1;

        match fence {
            Some(fence) => self
                .acquire
                .timeline
                .signal_with(self.point, fence.as_fd())?,
            None => self.acquire.timeline.signal(self.point)?,
        }

        let (high, low) = ((self.point >> 32) as u32, self.point as u32);
        self.surface
            .set_acquire_point(&self.acquire.object, high, low);
        self.surface
            .set_release_point(&self.releases[slot].object, high, low);
        self.submitted[slot] = self.point;

        Ok(())
    }
}
