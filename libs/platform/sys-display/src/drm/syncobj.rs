//! DRM timeline synchronization objects (`drm_syncobj`) on a render node.
//!
//! Explicit sync clients share a timeline syncobj per buffer queue. The compositor
//! imports it, learns whether an acquire point already has a fence, exports that fence
//! as a sync_file for KMS or Vulkan, wakes through an eventfd once a point signals, and
//! signals release points from the CPU or from a GPU fence.
use super::Card;
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    path::Path,
    sync::Arc,
};

use stilra_sys::{event::Poll, eventfd::EventFd};

// drm/drm.h request numbers passed to `Card::rw`, which adds `_IOWR('d', nr, T)`.
const DRM_IOCTL_SYNCOBJ_CREATE_NR: usize = 0xbf;
const DRM_IOCTL_SYNCOBJ_DESTROY_NR: usize = 0xc0;
const DRM_IOCTL_SYNCOBJ_HANDLE_TO_FD_NR: usize = 0xc1;
const DRM_IOCTL_SYNCOBJ_FD_TO_HANDLE_NR: usize = 0xc2;
const DRM_IOCTL_SYNCOBJ_QUERY_NR: usize = 0xcb;
const DRM_IOCTL_SYNCOBJ_TRANSFER_NR: usize = 0xcc;
const DRM_IOCTL_SYNCOBJ_TIMELINE_SIGNAL_NR: usize = 0xcd;
const DRM_IOCTL_SYNCOBJ_EVENTFD_NR: usize = 0xcf;

/// drm/drm.h `DRM_CAP_SYNCOBJ_TIMELINE`.
const DRM_CAP_SYNCOBJ_TIMELINE: u64 = 0x14;

/// drm/drm.h `DRM_SYNCOBJ_HANDLE_TO_FD_FLAGS_EXPORT_SYNC_FILE` and
/// `DRM_SYNCOBJ_FD_TO_HANDLE_FLAGS_IMPORT_SYNC_FILE` share the value 1.
const SYNC_FILE: u32 = 1;

/// drm/drm.h `DRM_SYNCOBJ_WAIT_FLAGS_WAIT_AVAILABLE`.
const WAIT_AVAILABLE: u32 = 1 << 2;

/// drm/drm.h, struct drm_syncobj_create; struct drm_syncobj_destroy has the same layout.
#[repr(C)]
struct Create {
    handle: u32,
    flags: u32,
}

/// drm/drm.h, struct drm_syncobj_handle without the timeline `point` newer kernels
/// append; the DRM core zero-fills the missing tail.
#[repr(C)]
struct Handle {
    handle: u32,
    flags: u32,
    fd: i32,
    pad: u32,
}

/// drm/drm.h, struct drm_syncobj_timeline_array.
#[repr(C)]
struct TimelineArray {
    handles: u64,
    points: u64,
    count_handles: u32,
    flags: u32,
}

/// drm/drm.h, struct drm_syncobj_transfer.
#[repr(C)]
struct Transfer {
    src_handle: u32,
    dst_handle: u32,
    src_point: u64,
    dst_point: u64,
    flags: u32,
    pad: u32,
}

/// drm/drm.h, struct drm_syncobj_eventfd.
#[repr(C)]
struct Eventfd {
    handle: u32,
    flags: u32,
    point: u64,
    fd: i32,
    pad: u32,
}

const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<Create>() == 8);
    assert!(size_of::<Handle>() == 16 && offset_of!(Handle, fd) == 8);
    assert!(size_of::<TimelineArray>() == 24 && offset_of!(TimelineArray, count_handles) == 16);
    assert!(size_of::<Transfer>() == 32 && offset_of!(Transfer, dst_point) == 16);
    assert!(size_of::<Eventfd>() == 24 && offset_of!(Eventfd, fd) == 16);
};

mod scratch;

use scratch::destroy_handle;

struct SyncInner {
    card: Card,
    scratch: scratch::ScratchPool,
}

impl Drop for SyncInner {
    fn drop(&mut self) {
        for handle in self.scratch.drain_all() {
            destroy_handle(&self.card, handle);
        }
    }
}

/// A render node whose driver supports timeline syncobjs.
#[derive(Clone)]
pub struct SyncDevice(Arc<SyncInner>);

/// Where a timeline point stands.
pub enum PointState {
    /// The point already signaled.
    Signaled,
    /// A fence for the point exists but has not signaled: its sync_file.
    Pending(OwnedFd),
    /// No fence was submitted for the point yet.
    Unsubmitted,
}

/// One imported or created timeline syncobj; its handle closes on drop.
pub struct Timeline {
    backend: Backend,
}

enum Backend {
    Kernel {
        device: SyncDevice,
        handle: u32,
    },
    /// A stand-in for tests (feature `fake-timeline`, never in shipped builds).
    #[cfg(feature = "fake-timeline")]
    Fake(std::sync::Arc<fake::State>),
}

#[cfg(feature = "fake-timeline")]
pub mod fake;

impl SyncDevice {
    /// The first render node (`/dev/dri/renderD*`, in name order) with timeline syncobjs.
    pub fn open() -> Option<Self> {
        let mut nodes: Vec<_> = std::fs::read_dir("/dev/dri")
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("renderD"))
            })
            .collect();
        nodes.sort_unstable();
        nodes.iter().find_map(|path| Self::open_node(path).ok())
    }

    /// Opens `path` when its driver supports timeline syncobjs.
    pub fn open_node(path: &Path) -> io::Result<Self> {
        let card = Card::open(path, true)?;
        if card.capability(DRM_CAP_SYNCOBJ_TIMELINE)? == 0 {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        Ok(Self(Arc::new(SyncInner {
            card,
            scratch: scratch::ScratchPool::default(),
        })))
    }

    fn ioctl<T>(&self, number: usize, request: &mut T) -> io::Result<()> {
        self.0.card.rw(number, request)
    }

    /// Imports the syncobj behind a `drm_syncobj` file descriptor.
    pub fn import(&self, fd: BorrowedFd<'_>) -> io::Result<Timeline> {
        let mut request = Handle {
            handle: 0,
            flags: 0,
            fd: fd.as_raw_fd(),
            pad: 0,
        };
        self.ioctl(DRM_IOCTL_SYNCOBJ_FD_TO_HANDLE_NR, &mut request)?;
        Ok(self.adopt(request.handle))
    }

    fn create_handle(&self) -> io::Result<u32> {
        let mut request = Create {
            handle: 0,
            flags: 0,
        };
        self.ioctl(DRM_IOCTL_SYNCOBJ_CREATE_NR, &mut request)?;
        Ok(request.handle)
    }

    /// Creates a timeline with no submitted point.
    pub fn create(&self) -> io::Result<Timeline> {
        Ok(self.adopt(self.create_handle()?))
    }

    fn adopt(&self, handle: u32) -> Timeline {
        Timeline {
            backend: Backend::Kernel {
                device: self.clone(),
                handle,
            },
        }
    }

    /// Run `operation` with a reusable binary syncobj handle, avoiding per-frame
    /// `CREATE`/`DESTROY` ioctls in `Timeline::state()` and `signal_with()`.
    fn with_scratch<T>(&self, operation: impl FnOnce(u32) -> io::Result<T>) -> io::Result<T> {
        self.0.scratch.with_handle(
            || self.create_handle(),
            |handle| destroy_handle(&self.0.card, handle),
            operation,
        )
    }

    /// Moves the fence at `point` of `source` to `point` of `target`.
    fn transfer(&self, source: (u32, u64), target: (u32, u64)) -> io::Result<()> {
        let mut request = Transfer {
            src_handle: source.0,
            dst_handle: target.0,
            src_point: source.1,
            dst_point: target.1,
            flags: 0,
            pad: 0,
        };
        self.ioctl(DRM_IOCTL_SYNCOBJ_TRANSFER_NR, &mut request)
    }

    /// Runs one of the timeline-array ioctls on a single (handle, point) pair.
    fn array(&self, number: usize, handle: u32, point: &mut u64) -> io::Result<()> {
        let handles = [handle];
        let mut request = TimelineArray {
            handles: handles.as_ptr() as u64,
            points: std::ptr::from_mut(point) as u64,
            count_handles: 1,
            flags: 0,
        };
        self.ioctl(number, &mut request)
    }
}

impl Timeline {
    fn kernel(&self) -> (&SyncDevice, u32) {
        match &self.backend {
            Backend::Kernel { device, handle } => (device, *handle),
            #[cfg(feature = "fake-timeline")]
            Backend::Fake(_) => unreachable!("fake timelines answer before any ioctl"),
        }
    }

    /// Whether `point` signaled; one query ioctl.
    pub fn signaled(&self, point: u64) -> io::Result<bool> {
        #[cfg(feature = "fake-timeline")]
        if let Backend::Fake(fake) = &self.backend {
            return Ok(fake.signaled(point));
        }
        let (device, handle) = self.kernel();
        let mut value = 0;
        device.array(DRM_IOCTL_SYNCOBJ_QUERY_NR, handle, &mut value)?;
        Ok(value >= point)
    }

    /// Where `point` stands; a pending point comes with its fence as a sync_file.
    pub fn state(&self, point: u64) -> io::Result<PointState> {
        #[cfg(feature = "fake-timeline")]
        if let Backend::Fake(fake) = &self.backend {
            return fake.state(point);
        }
        if self.signaled(point)? {
            return Ok(PointState::Signaled);
        }
        let (device, handle) = self.kernel();
        device.with_scratch(|binary_handle| {
            match device.transfer((handle, point), (binary_handle, 0)) {
                Ok(()) => {}
                // The kernel finds no fence at or after an unsubmitted point.
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    return Ok(PointState::Unsubmitted);
                }
                Err(error) => return Err(error),
            }
            export_fd(device, binary_handle, SYNC_FILE).map(PointState::Pending)
        })
    }

    fn eventfd(&self, point: u64, available: bool) -> io::Result<EventFd> {
        let (device, handle) = self.kernel();
        let eventfd = EventFd::new(0, false)?;
        let mut request = Eventfd {
            handle,
            flags: if available { WAIT_AVAILABLE } else { 0 },
            point,
            fd: eventfd.as_fd().as_raw_fd(),
            pad: 0,
        };
        device.ioctl(DRM_IOCTL_SYNCOBJ_EVENTFD_NR, &mut request)?;
        Ok(eventfd)
    }

    /// Register a poll wake for the point and return its lifetime handle.
    pub fn watch_point(&self, point: u64, poll: &Poll, token: u64) -> io::Result<OwnedFd> {
        #[cfg(feature = "fake-timeline")]
        if let Backend::Fake(fake) = &self.backend {
            return fake.watch(point, poll, token);
        }
        let wake = self.eventfd(point, false)?;
        poll.watch(wake.as_fd(), token)?;
        Ok(wake.into_fd())
    }

    /// Signals `point` (and every earlier one) from the CPU.
    pub fn signal(&self, point: u64) -> io::Result<()> {
        #[cfg(feature = "fake-timeline")]
        if let Backend::Fake(fake) = &self.backend {
            return fake.signal(point);
        }
        let (device, handle) = self.kernel();
        let mut value = point;
        device.array(DRM_IOCTL_SYNCOBJ_TIMELINE_SIGNAL_NR, handle, &mut value)
    }

    /// Makes `point` signal together with the sync_file `fence`.
    pub fn signal_with(&self, point: u64, fence: BorrowedFd<'_>) -> io::Result<()> {
        #[cfg(feature = "fake-timeline")]
        if let Backend::Fake(fake) = &self.backend {
            return fake.signal_with(point, fence);
        }
        let (device, handle) = self.kernel();
        device.with_scratch(|binary_handle| {
            let mut request = Handle {
                handle: binary_handle,
                flags: SYNC_FILE,
                fd: fence.as_raw_fd(),
                pad: 0,
            };
            device.ioctl(DRM_IOCTL_SYNCOBJ_FD_TO_HANDLE_NR, &mut request)?;
            device.transfer((binary_handle, 0), (handle, point))
        })
    }

    /// A `drm_syncobj` file descriptor another process can import.
    pub fn export(&self) -> io::Result<OwnedFd> {
        #[cfg(feature = "fake-timeline")]
        if let Backend::Fake(_) = &self.backend {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let (device, handle) = self.kernel();
        export_fd(device, handle, 0)
    }
}

fn export_fd(device: &SyncDevice, handle: u32, flags: u32) -> io::Result<OwnedFd> {
    let mut request = Handle {
        handle,
        flags,
        fd: -1,
        pad: 0,
    };
    device.ioctl(DRM_IOCTL_SYNCOBJ_HANDLE_TO_FD_NR, &mut request)?;
    // SAFETY: on success HANDLE_TO_FD installed a new fd that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(request.fd) })
}

impl Drop for Timeline {
    fn drop(&mut self) {
        #[cfg(feature = "fake-timeline")]
        let Backend::Kernel { device, handle } = &self.backend else {
            return;
        };
        #[cfg(not(feature = "fake-timeline"))]
        let Backend::Kernel { device, handle } = &self.backend;
        destroy_handle(&device.0.card, *handle);
    }
}
