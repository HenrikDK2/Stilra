//! PRIME imports share GEM handles within one DRM open file description.
use super::{Card, DRM_IOCTL_BASE, Framebuffer};
use std::{
    collections::HashMap,
    io,
    os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    sync::{Arc, Mutex},
};

use stilra_sys::syscall::io_write;

/// Import count per GEM handle, shared by all clones of a `Card`.
///
/// The kernel returns the same handle when one dma-buf is imported twice, and a single
/// GEM_CLOSE frees it for every importer, so the handle closes when its count drops to 0.
pub(super) type HandleMap = Arc<Mutex<HashMap<u32, usize>>>;

// drm/drm.h request numbers passed to `Card::rw`.
const DRM_IOCTL_PRIME_HANDLE_TO_FD_NR: usize = 0x2d;
const DRM_IOCTL_PRIME_FD_TO_HANDLE_NR: usize = 0x2e;

/// drm/drm.h `DRM_IOCTL_GEM_CLOSE`.
const DRM_IOCTL_GEM_CLOSE: usize = io_write(DRM_IOCTL_BASE, 0x09, size_of::<GemClose>());

/// drm/drm.h `DRM_CLOEXEC` (`O_CLOEXEC`) and `DRM_RDWR` (`O_RDWR`) export flags.
const DRM_CLOEXEC: u32 = 0o2000000;
const DRM_RDWR: u32 = 2;

/// drm/drm_mode.h `DRM_MODE_FB_MODIFIERS`: `Framebuffer::modifier` is valid.
const DRM_MODE_FB_MODIFIERS: u32 = 2;

/// drm/drm.h, struct drm_prime_handle.
#[repr(C)]
struct PrimeHandle {
    handle: u32,
    flags: u32,
    fd: i32,
}

/// drm/drm.h, struct drm_gem_close.
#[repr(C)]
struct GemClose {
    handle: u32,
    pad: u32,
}

const _: () = {
    use std::mem::offset_of;
    assert!(
        size_of::<PrimeHandle>() == 12
            && offset_of!(PrimeHandle, handle) == 0
            && offset_of!(PrimeHandle, flags) == 4
            && offset_of!(PrimeHandle, fd) == 8
    );
    assert!(
        size_of::<GemClose>() == 8
            && offset_of!(GemClose, handle) == 0
            && offset_of!(GemClose, pad) == 4
    );
    assert!(DRM_IOCTL_GEM_CLOSE == 0x4008_6409);
    assert!(
        size_of::<Framebuffer>() == 104
            && offset_of!(Framebuffer, fb_id) == 0
            && offset_of!(Framebuffer, width) == 4
            && offset_of!(Framebuffer, height) == 8
            && offset_of!(Framebuffer, pixel_format) == 12
            && offset_of!(Framebuffer, flags) == 16
            && offset_of!(Framebuffer, handles) == 20
            && offset_of!(Framebuffer, pitches) == 36
            && offset_of!(Framebuffer, offsets) == 52
            && offset_of!(Framebuffer, modifier) == 72
    );
};

/// One counted reference to a GEM handle imported from a dma-buf.
pub struct GemHandle {
    card: Card,
    id: u32,
}

impl Card {
    pub fn import_dmabuf(&self, fd: BorrowedFd<'_>) -> io::Result<GemHandle> {
        let mut refs = self.gem_handles.lock().unwrap();
        let mut request = PrimeHandle {
            handle: 0,
            flags: 0,
            fd: fd.as_raw_fd(),
        };

        self.rw(DRM_IOCTL_PRIME_FD_TO_HANDLE_NR, &mut request)?;

        *refs.entry(request.handle).or_default() += 1;

        Ok(GemHandle {
            card: self.clone(),
            id: request.handle,
        })
    }

    pub fn add_fb2_modifiers(&self, mut fb: Framebuffer) -> io::Result<u32> {
        fb.flags |= DRM_MODE_FB_MODIFIERS;
        self.add_fb2(fb)
    }
}

impl GemHandle {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn export(&self) -> io::Result<OwnedFd> {
        let mut request = PrimeHandle {
            handle: self.id,
            flags: DRM_CLOEXEC | DRM_RDWR,
            fd: -1,
        };

        self.card
            .rw(DRM_IOCTL_PRIME_HANDLE_TO_FD_NR, &mut request)?;

        // SAFETY: on success PRIME_HANDLE_TO_FD installed a fresh close-on-exec fd that
        // nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(request.fd) })
    }
}

impl Drop for GemHandle {
    fn drop(&mut self) {
        let mut refs = self.card.gem_handles.lock().unwrap();
        let count = refs.get_mut(&self.id).expect("counted since the import");
        *count -= 1;

        if *count == 0 {
            refs.remove(&self.id);
            let _ = self.card.call(
                DRM_IOCTL_GEM_CLOSE,
                &mut GemClose {
                    handle: self.id,
                    pad: 0,
                },
            );
        }
    }
}
