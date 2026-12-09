//! `wp_linux_drm_syncobj_manager_v1`: explicit sync for dma-buf surfaces.
//!
//! A surface with a syncobj object commits each buffer with an acquire and a release
//! timeline point. The acquire point replaces the dma-buf's implicit write fence
//! (`State::defer_dma` asks `State::take_acquire`); release points signal once the
//! buffer is no longer used (`State::signal_release_points`).
use crate::handlers::*;
use crate::state::Surface;
use wayland_server::protocol::wl_surface::WlSurface;

use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::Arc;

use super::linux_dmabuf::Image;
use stilra_sys::dmabuf::{Access, import_sync_file};
use stilra_sys::drm::syncobj::{PointState, SyncDevice, Timeline};
use wayland_protocols::wp::linux_drm_syncobj::v1::server::{
    wp_linux_drm_syncobj_manager_v1 as manager, wp_linux_drm_syncobj_surface_v1 as surface,
    wp_linux_drm_syncobj_timeline_v1 as timeline,
};

#[path = "linux_drm_syncobj_release.rs"]
mod release;
pub(crate) use release::Releases;

/// One timeline point named by a client.
#[derive(Clone)]
pub(crate) struct Point {
    timeline: Arc<Timeline>,
    value: u64,
}

impl Point {
    fn new(timeline: &timeline::WpLinuxDrmSyncobjTimelineV1, high: u32, low: u32) -> Option<Self> {
        Some(Self {
            timeline: timeline.data::<Option<Arc<Timeline>>>()?.clone()?,
            value: (u64::from(high) << 32) | u64::from(low),
        })
    }
}

/// The acquire and release points of one commit.
#[derive(Default)]
pub(crate) struct Points {
    pub(crate) acquire: Option<Point>,
    release: Option<Point>,
}

/// Explicit sync state of one surface.
#[derive(Default)]
pub(crate) struct SurfaceSync {
    /// The live `wp_linux_drm_syncobj_surface_v1`, if any.
    object: Option<surface::WpLinuxDrmSyncobjSurfaceV1>,
    pub(crate) pending: Points,
    /// A synchronized subsurface's commit waiting for its parent.
    pub(crate) cached: Points,
    shown: ShownAcquire<OwnedFd>,
}

/// How KMS and Vulkan synchronize with the shown buffer.
#[derive(Default)]
pub(crate) enum ShownAcquire<F> {
    #[default]
    Implicit,
    Signaled,
    Fence(F),
}

/// How a commit's buffer synchronizes with the client's rendering.
pub(crate) enum Acquire {
    /// No acquire point: implicit dma-buf fences.
    Implicit,
    /// The acquire point already signaled.
    Signaled,
    /// The acquire point has an unsignaled fence: its sync_file.
    Fence(OwnedFd),
    /// No fence was submitted for the point yet: an eventfd that fires once it signals.
    Unsubmitted(OwnedFd),
}

/// Fences of one explicit commit: what wm waits on before applying it, and the
/// acquire fence it shows with (`Surface::show_acquire`).
pub(crate) struct ExplicitWait {
    pub(crate) wait: Option<OwnedFd>,
    pub(crate) shown: ShownAcquire<OwnedFd>,
}

pub(crate) enum FenceWaiter {
    Compositor,
    Reader,
}

impl Acquire {
    /// Splits an explicit acquire into its CPU wait and the fence the reader takes.
    /// With `Reader`, the commit applies now and KMS or Vulkan waits on its fence.
    /// A pending fence wm waits on is watched by `poll`. `None` for implicit sync.
    pub(crate) fn wait(
        self,
        waiter: FenceWaiter,
        poll: &stilra_sys::event::Poll,
    ) -> std::io::Result<Option<ExplicitWait>> {
        let (wait, shown) = match self {
            Self::Implicit => return Ok(None),
            Self::Signaled => (None, ShownAcquire::Signaled),
            Self::Fence(fence) if matches!(waiter, FenceWaiter::Reader) => {
                (None, ShownAcquire::Fence(fence))
            }
            Self::Fence(fence) => {
                poll.watch(fence.as_fd(), super::linux_dmabuf::fence::TOKEN)?;
                (Some(fence), ShownAcquire::Signaled)
            }
            Self::Unsubmitted(eventfd) => (Some(eventfd), ShownAcquire::Signaled),
        };

        Ok(Some(ExplicitWait { wait, shown }))
    }
}

pub(in crate::handlers) fn register(display: &DisplayHandle) {
    // Advertised only when a render node can import timeline syncobjs.
    if let Some(device) = SyncDevice::open() {
        display.create_global::<State, manager::WpLinuxDrmSyncobjManagerV1, _>(1, device);
    }
}

impl GlobalDispatch<manager::WpLinuxDrmSyncobjManagerV1, SyncDevice> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<manager::WpLinuxDrmSyncobjManagerV1>,
        device: &SyncDevice,
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, device.clone());
    }
}

requests!(
    manager::WpLinuxDrmSyncobjManagerV1,
    SyncDevice,
    |s, obj, req, device, init| {
        match req {
            manager::Request::GetSurface { id, surface } => {
                let sync = init.init(id, surface.clone());

                let Some(target) = s.surface_mut(&surface) else {
                    return;
                };

                let state = target.sync.get_or_insert_with(Default::default);

                if state.object.is_some() {
                    obj.post_error(
                        manager::Error::SurfaceExists,
                        "surface already has a syncobj object",
                    );
                    return;
                }

                state.object = Some(sync);
            }
            manager::Request::ImportTimeline { id, fd } => match device.import(fd.as_fd()) {
                Ok(timeline) => {
                    init.init(id, Some(Arc::new(timeline)));
                }
                Err(_) => {
                    // The object exists only to be named by the fatal error.
                    init.init(id, None);
                    obj.post_error(
                        manager::Error::InvalidTimeline,
                        "cannot import the syncobj timeline",
                    );
                }
            },
            _ => {}
        }
    }
);

requests!(
    timeline::WpLinuxDrmSyncobjTimelineV1,
    Option<Arc<Timeline>>,
    |_s, _obj, _req, _data, _init| {}
);

impl Dispatch<surface::WpLinuxDrmSyncobjSurfaceV1, WlSurface> for State {
    fn request(
        wm: &mut Self,
        _: &Client,
        obj: &surface::WpLinuxDrmSyncobjSurfaceV1,
        req: surface::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let state = wm
            .surface_mut(wl)
            .filter(|target| target.obj.is_alive())
            .and_then(|target| target.sync.as_mut())
            .filter(|state| state.object.as_ref() == Some(obj));

        let Some(state) = state else {
            if !matches!(req, surface::Request::Destroy) {
                obj.post_error(surface::Error::NoSurface, "the surface was destroyed");
            }

            return;
        };

        match req {
            surface::Request::SetAcquirePoint {
                timeline,
                point_hi,
                point_lo,
            } => state.pending.acquire = Point::new(&timeline, point_hi, point_lo),
            surface::Request::SetReleasePoint {
                timeline,
                point_hi,
                point_lo,
            } => state.pending.release = Point::new(&timeline, point_hi, point_lo),
            surface::Request::Destroy => state.forget(),
            _ => {}
        }
    }

    fn destroyed(
        wm: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &surface::WpLinuxDrmSyncobjSurfaceV1,
        wl: &WlSurface,
    ) {
        if let Some(state) = wm
            .surface_mut(wl)
            .and_then(|target| target.sync.as_mut())
            .filter(|state| state.object.as_ref() == Some(obj))
        {
            state.forget();
        }
    }
}

impl SurfaceSync {
    /// The object went away: points set since the last commit are discarded.
    fn forget(&mut self) {
        self.object = None;
        self.pending = Points::default();
    }
}

impl Surface {
    /// Checks the pending syncobj points against the pending buffer at commit, posting
    /// the protocol error that applies. On success the release point is registered and
    /// a subsurface caches its points with its buffer. False after an error.
    pub(crate) fn commit_sync(&mut self, releases: &mut Releases) -> bool {
        let Some(sync) = self.sync.as_mut().filter(|sync| sync.object.is_some()) else {
            return true;
        };

        let object = sync.object.as_ref().unwrap();
        let buffer = self.pending.as_set();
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
            return true;
        };

        let points = std::mem::take(&mut sync.pending);
        releases.add(buffer, points.release.clone().unwrap());

        if self.sub.is_some() {
            // A cached commit replaced before it applied never used its buffer.
            let replaced = std::mem::replace(&mut sync.cached, points);
            releases.signal_now(replaced.release);
        } else {
            sync.pending = points;
        }

        true
    }

    pub(crate) fn shown_acquire(&self) -> ShownAcquire<BorrowedFd<'_>> {
        match self.sync.as_ref().map(|sync| &sync.shown) {
            None | Some(ShownAcquire::Implicit) => ShownAcquire::Implicit,
            Some(ShownAcquire::Signaled) => ShownAcquire::Signaled,
            Some(ShownAcquire::Fence(fence)) => ShownAcquire::Fence(fence.as_fd()),
        }
    }

    /// Records how the buffer of the commit being applied synchronizes; commits that
    /// keep the shown buffer change nothing.
    pub(crate) fn show_acquire(&mut self, acquire: ShownAcquire<OwnedFd>) {
        if let Some(buffer) = self.pending.as_set() {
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

impl State {
    /// Takes the acquire point of the commit being applied to `index` and reports how
    /// far it got. An unsubmitted point gets an eventfd watched by `dma_poll`; a
    /// pending fence is not watched here. Posts an error and returns `Err` when the
    /// kernel refuses.
    pub(crate) fn take_acquire(&mut self, index: usize) -> Result<Acquire, ()> {
        let surface = &mut self.surfaces[index];
        let is_sub = surface.sub.is_some();

        let Some(sync) = surface.sync.as_mut() else {
            return Ok(Acquire::Implicit);
        };

        let points = if is_sub {
            &mut sync.cached
        } else {
            &mut sync.pending
        };

        let Some(point) = points.acquire.take() else {
            return Ok(Acquire::Implicit);
        };

        points.release = None;

        let state = point.timeline.state(point.value).and_then(|state| {
            Ok(match state {
                PointState::Signaled => Acquire::Signaled,
                PointState::Pending(fence) => Acquire::Fence(fence),
                PointState::Unsubmitted => Acquire::Unsubmitted(point.timeline.watch_point(
                    point.value,
                    &self.dma_poll,
                    super::linux_dmabuf::fence::TOKEN,
                )?),
            })
        });

        state.map_err(|_| {
            self.surfaces[index]
                .obj
                .post_error(0u32, "cannot wait on the acquire point");
        })
    }
}
