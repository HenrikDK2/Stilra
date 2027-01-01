//! `wp_linux_drm_syncobj_manager_v1`: explicit sync for dma-buf surfaces.
//!
//! A surface with a syncobj object commits each buffer with an acquire and a release
//! timeline point. The acquire point replaces the dma-buf's implicit write fence
//! (`State::defer_dma` asks `State::take_acquire`); release points signal once the
//! buffer is no longer used (`State::signal_release_points`).

use super::{State, Surface, dmabuf::fence::gate_passed};
use crate::user_data::Data;
use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::Arc,
};
use stilra_sys_display::drm::syncobj::Timeline;
use stilra_sys_dmabuf::dmabuf::{Access, import_sync_file};
use wayland_protocols::wp::linux_drm_syncobj::v1::server::{
    wp_linux_drm_syncobj_surface_v1 as surface, wp_linux_drm_syncobj_timeline_v1 as timeline,
};
use wayland_server::Resource;
use wm_buffer::{dmabuf::Image, staged};

pub(crate) mod acquire;
pub(crate) mod release;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_model::syncobj::SurfaceSync;
pub(crate) use wm_commit_model::syncobj::{
    Acquire, FenceWaiter, MAX_RELEASE_POINTS_PER_CLIENT, Point, Points, Releases, ShownAcquire,
};

/// `Surface` operations of this module.
pub(crate) trait SyncobjSurfaceOps {
    /// Checks the pending syncobj points against the pending buffer at commit, posting
    /// the protocol error that applies. On success the release point is registered and
    /// a subsurface caches its points with its buffer. False after an error.
    fn commit_sync(&mut self, releases: &mut Releases) -> bool;

    fn shown_acquire(&self) -> ShownAcquire<BorrowedFd<'_>>;

    /// Records how the buffer of the commit being applied synchronizes; commits that
    /// keep the shown buffer change nothing.
    fn show_acquire(&mut self, acquire: ShownAcquire<OwnedFd>);
}

impl SyncobjSurfaceOps for Surface {
    fn commit_sync(&mut self, releases: &mut Releases) -> bool {
        let Some(sync) = self.sync.as_mut() else {
            return true;
        };

        if sync.object.is_none() {
            if self.sub.is_some() && !self.staged.buffer.is_preserved() {
                let cleared = std::mem::take(&mut sync.cached);
                releases.signal_now(cleared.release);
            }
            return true;
        }

        let object = sync.object.as_ref().unwrap();
        let buffer = self.staged.buffer.as_set();
        let points = &sync.pending;

        let error = match buffer {
            None if points.acquire.is_some() || points.release.is_some() => {
                Some((surface::Error::NoBuffer, "points set without a buffer"))
            }
            None => None,
            Some(buffer) if buffer.data::<Image>().is_none() => Some((
                surface::Error::UnsupportedBuffer,
                "explicit sync needs a dma-buf",
            )),
            Some(_) => conflict(points),
        };

        if let Some((code, message)) = error {
            object.post_error(code, message);
            return false;
        }

        let Some(buffer) = buffer else {
            if self.sub.is_some() && matches!(self.staged.buffer, staged::Update::Clear) {
                let cleared = std::mem::take(&mut sync.cached);
                releases.signal_now(cleared.release);
            }
            return true;
        };

        let replaces_cached = self.sub.is_some()
            && sync
                .cached
                .release
                .as_ref()
                .is_some_and(|point| releases.contains(point));
        if !replaces_cached && releases.count_for_client(buffer) >= MAX_RELEASE_POINTS_PER_CLIENT {
            object.post_error(0u32, "too many pending release points");
            return false;
        }

        let points = std::mem::take(&mut sync.pending);

        if self.sub.is_some() {
            // A cached commit replaced before it applied never used its buffer.
            let replaced = std::mem::replace(&mut sync.cached, points);
            releases.signal_now(replaced.release);
            releases.add(buffer, sync.cached.release.clone().unwrap());
        } else {
            releases.add(buffer, points.release.clone().unwrap());
            sync.pending = points;
        }

        true
    }

    fn shown_acquire(&self) -> ShownAcquire<BorrowedFd<'_>> {
        match self.sync.as_ref().map(|sync| &sync.shown) {
            _ if self.dma.writes_dropped => ShownAcquire::Signaled,
            None | Some(ShownAcquire::Implicit) => ShownAcquire::Implicit,
            Some(ShownAcquire::Signaled) => ShownAcquire::Signaled,
            Some(ShownAcquire::Fence(fence)) => ShownAcquire::Fence(fence.as_fd()),
        }
    }

    fn show_acquire(&mut self, acquire: ShownAcquire<OwnedFd>) {
        if let Some(buffer) = self.staged.buffer.as_set() {
            // Gated GPU buffers are never waited on again, explicit or implicit.
            self.dma.writes_dropped = buffer
                .data::<Image>()
                .is_some_and(|image| image.map.is_none())
                && gate_passed();

            // Readers that only know implicit fences (the copier after the buffer leaves
            // a plane) then wait on the acquire fence too. Best effort, like
            // `DmabufFrame::publish`: KMS and Vulkan get the fence directly.
            if let (ShownAcquire::Fence(fence), Some(image)) = (&acquire, buffer.data::<Image>()) {
                for (fd, _, _) in image.memory_planes() {
                    let _ = import_sync_file(fd, Access::Write, fence.as_fd());
                }
            }

            if let Some(sync) = self.sync.as_mut() {
                sync.shown = acquire;
            }
        }
    }
}

/// The missing or conflicting point of a commit with a dma-buf, if any.
fn conflict(points: &Points) -> Option<(surface::Error, &'static str)> {
    let Some(acquire) = &points.acquire else {
        return Some((surface::Error::NoAcquirePoint, "no acquire point"));
    };

    let Some(release) = &points.release else {
        return Some((surface::Error::NoReleasePoint, "no release point"));
    };

    let same = Arc::ptr_eq(&acquire.timeline, &release.timeline);

    (same && acquire.value >= release.value).then_some((
        surface::Error::ConflictingPoints,
        "acquire point not before release point",
    ))
}

/// The point a client names on one of its imported timelines.
pub(crate) fn client_point(
    timeline: &timeline::WpLinuxDrmSyncobjTimelineV1,
    high: u32,
    low: u32,
) -> Option<Point> {
    let timeline = timeline.data::<Data<Option<Arc<Timeline>>>>()?.0.clone()?;

    Some(Point::new(
        timeline,
        (u64::from(high) << 32) | u64::from(low),
    ))
}
