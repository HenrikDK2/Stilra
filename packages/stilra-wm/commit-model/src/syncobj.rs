//! The values of explicit sync (`wp_linux_drm_syncobj_v1`): timeline points, the state of a
//! surface and the release points that still wait for their buffer.

mod releases;

pub(crate) use releases::signal;
pub use releases::{MAX_RELEASE_POINTS_PER_CLIENT, MAX_TIMELINES_PER_CLIENT, Releases};

use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use stilra_sys_display::drm::syncobj::Timeline;
use wayland_protocols::wp::linux_drm_syncobj::v1::server::wp_linux_drm_syncobj_surface_v1 as surface;

/// One timeline point named by a client.
#[derive(Clone)]
pub struct Point {
    pub timeline: Arc<Timeline>,
    pub value: u64,
}

impl Point {
    pub fn new(timeline: Arc<Timeline>, value: u64) -> Self {
        Self { timeline, value }
    }
}

/// The acquire and release points of one commit.
#[derive(Default)]
pub struct Points {
    pub acquire: Option<Point>,
    pub release: Option<Point>,
}

/// Explicit sync state of one surface.
#[derive(Default)]
pub struct SurfaceSync {
    /// The live `wp_linux_drm_syncobj_surface_v1`, if any.
    pub object: Option<surface::WpLinuxDrmSyncobjSurfaceV1>,
    pub pending: Points,
    /// A synchronized subsurface's commit waiting for its parent.
    pub cached: Points,
    pub shown: ShownAcquire<OwnedFd>,
}

impl SurfaceSync {
    /// The object went away: points set since the last commit are discarded.
    pub fn forget(&mut self) {
        self.object = None;
        self.pending = Points::default();
    }

    #[cfg(feature = "unit-tests")]
    pub fn with_object(object: surface::WpLinuxDrmSyncobjSurfaceV1) -> Self {
        Self {
            object: Some(object),
            ..Default::default()
        }
    }
}

/// How KMS and Vulkan synchronize with the shown buffer.
#[derive(Default)]
pub enum ShownAcquire<F> {
    #[default]
    Implicit,
    Signaled,
    Fence(F),
}

/// How a commit's buffer synchronizes with the client's rendering.
pub enum Acquire {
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
pub struct ExplicitWait {
    pub wait: Option<OwnedFd>,
    pub shown: ShownAcquire<OwnedFd>,
}

pub enum FenceWaiter {
    Compositor,
    Reader,
}

impl Acquire {
    /// Splits an explicit acquire into its CPU wait and the fence the reader takes.
    /// With `Reader`, the commit applies now and KMS or Vulkan waits on its fence.
    /// A pending fence wm waits on is watched by `poll`. `None` for implicit sync.
    pub fn wait(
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
                poll.watch(fence.as_fd(), crate::readback::TOKEN)?;
                (Some(fence), ShownAcquire::Signaled)
            }
            Self::Unsubmitted(eventfd) => (Some(eventfd), ShownAcquire::Signaled),
        };

        Ok(Some(ExplicitWait { wait, shown }))
    }
}
