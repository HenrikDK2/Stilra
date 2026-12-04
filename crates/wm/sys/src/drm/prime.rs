//! PRIME imports share GEM handles within one DRM open file description.
use super::{Card, Framebuffer};
use std::{
    collections::HashMap,
    io,
    os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    sync::{Arc, Mutex},
};

pub(super) type HandleMap = Arc<Mutex<HashMap<u32, usize>>>;

#[repr(C)]
struct Prime {
    handle: u32,
    flags: u32,
    fd: i32,
}

#[repr(C)]
struct Close {
    handle: u32,
    pad: u32,
}

const _: () = {
    use std::mem::offset_of;
    assert!(
        size_of::<Prime>() == 12
            && offset_of!(Prime, handle) == 0
            && offset_of!(Prime, flags) == 4
            && offset_of!(Prime, fd) == 8
    );
    assert!(
        size_of::<Close>() == 8 && offset_of!(Close, handle) == 0 && offset_of!(Close, pad) == 4
    );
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

pub struct GemHandle {
    card: Card,
    id: u32,
}

impl Card {
    pub fn import_dmabuf(&self, fd: BorrowedFd<'_>) -> io::Result<GemHandle> {
        let mut refs = self.gem_handles.lock().unwrap();
        let mut q = Prime {
            handle: 0,
            flags: 0,
            fd: fd.as_raw_fd(),
        };
        self.rw(0x2e, &mut q)?;
        *refs.entry(q.handle).or_default() += 1;
        Ok(GemHandle {
            card: self.clone(),
            id: q.handle,
        })
    }

    pub fn add_fb2_modifiers(&self, mut fb: Framebuffer) -> io::Result<u32> {
        fb.flags |= 2;
        self.add_fb2(fb)
    }
}

impl GemHandle {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn export(&self) -> io::Result<OwnedFd> {
        let mut q = Prime {
            handle: self.id,
            flags: 0o2000000 | 2,
            fd: -1,
        };
        self.card.rw(0x2d, &mut q)?;
        // SAFETY: PRIME_HANDLE_TO_FD installed a fresh close-on-exec fd.
        Ok(unsafe { OwnedFd::from_raw_fd(q.fd) })
    }
}

impl Drop for GemHandle {
    fn drop(&mut self) {
        let mut refs = self.card.gem_handles.lock().unwrap();
        let count = refs.get_mut(&self.id).unwrap();
        *count -= 1;
        if *count == 0 {
            refs.remove(&self.id);
            let _ = self.card.call(
                0x40086409,
                &mut Close {
                    handle: self.id,
                    pad: 0,
                },
            );
        }
    }
}
