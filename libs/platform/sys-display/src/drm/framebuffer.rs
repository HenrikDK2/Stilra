use super::{Card, invalid};
use std::{ffi::c_void, io, os::fd::AsRawFd};
use stilra_sys::syscall::{MAP_FAILED, MAP_SHARED, PROT_READ, PROT_WRITE, mmap, munmap};

// drm/drm.h request numbers passed to `Card::rw`.
const DRM_IOCTL_MODE_RMFB_NR: usize = 0xaf;
const DRM_IOCTL_MODE_CREATE_DUMB_NR: usize = 0xb2;
const DRM_IOCTL_MODE_MAP_DUMB_NR: usize = 0xb3;
const DRM_IOCTL_MODE_DESTROY_DUMB_NR: usize = 0xb4;
const DRM_IOCTL_MODE_ADDFB2_NR: usize = 0xb8;

// drm/drm.h DRM_IOWR(0xd0, struct drm_mode_closefb).
const DRM_IOCTL_MODE_CLOSEFB_NR: usize = 0xd0;

#[repr(C)]
struct CloseFb {
    fb_id: u32,
    pad: u32,
}

const _: () = assert!(
    super::io_read_write(
        super::DRM_IOCTL_BASE,
        DRM_IOCTL_MODE_CLOSEFB_NR,
        size_of::<CloseFb>()
    ) == 0xc008_64d0
);

/// drm/drm_mode.h, struct drm_mode_create_dumb.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct DumbInfo {
    pub height: u32,
    pub width: u32,
    pub bpp: u32,
    pub flags: u32,
    pub handle: u32,
    pub pitch: u32,
    pub size: u64,
}

/// drm/drm_mode.h, struct drm_mode_map_dumb.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct MapDumb {
    handle: u32,
    pad: u32,
    offset: u64,
}

/// drm/drm_mode.h, struct drm_mode_destroy_dumb.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct DestroyDumb {
    handle: u32,
}

/// drm/drm_mode.h, struct drm_mode_fb_cmd2.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct Framebuffer {
    pub fb_id: u32,
    pub width: u32,
    pub height: u32,
    pub pixel_format: u32,
    pub flags: u32,
    pub handles: [u32; 4],
    pub pitches: [u32; 4],
    pub offsets: [u32; 4],
    pub modifier: [u64; 4],
}

impl Card {
    pub fn create_dumb(&self, width: u32, height: u32, bpp: u32) -> io::Result<Dumb<'_>> {
        let mut info = DumbInfo {
            width,
            height,
            bpp,
            ..Default::default()
        };

        self.rw(DRM_IOCTL_MODE_CREATE_DUMB_NR, &mut info)?;

        Ok(Dumb { card: self, info })
    }

    pub fn add_fb2(&self, mut fb: Framebuffer) -> io::Result<u32> {
        self.rw(DRM_IOCTL_MODE_ADDFB2_NR, &mut fb)?;
        Ok(fb.fb_id)
    }

    /// Relinquish this file's framebuffer reference without disabling active
    /// planes. A subsequent DRM master can read the remaining scanout.
    pub fn close_fb(&self, id: u32) -> io::Result<()> {
        self.rw(
            DRM_IOCTL_MODE_CLOSEFB_NR,
            &mut CloseFb { fb_id: id, pad: 0 },
        )
    }

    pub fn remove_fb(&self, mut id: u32) -> io::Result<()> {
        self.rw(DRM_IOCTL_MODE_RMFB_NR, &mut id)
    }
}

/// A dumb (CPU-mappable) buffer object, destroyed on drop.
pub struct Dumb<'a> {
    card: &'a Card,
    /// Kernel reply from CREATE_DUMB. `handle` is 0 once destroyed.
    info: DumbInfo,
}

impl Dumb<'_> {
    pub fn handle(&self) -> u32 {
        self.info.handle
    }

    pub fn pitch(&self) -> u32 {
        self.info.pitch
    }

    pub fn size(&self) -> u64 {
        self.info.size
    }

    pub fn map(&mut self) -> io::Result<DumbMapping<'_>> {
        self.map_vma()
    }

    /// Consume the handle. Linux retains the GEM object through the VMA and framebuffer.
    pub fn into_mapping(mut self) -> io::Result<DumbMapping<'static>> {
        self.map_vma()
    }

    fn map_vma<'a>(&mut self) -> io::Result<DumbMapping<'a>> {
        let mut request = MapDumb {
            handle: self.info.handle,
            ..Default::default()
        };

        self.card.rw(DRM_IOCTL_MODE_MAP_DUMB_NR, &mut request)?;

        let len = usize::try_from(self.info.size).map_err(|_| invalid())?;
        let visible_bytes = u64::from(self.info.pitch) * u64::from(self.info.height);

        if visible_bytes > self.info.size || len > isize::MAX as usize {
            return Err(invalid());
        }

        // SAFETY: a null hint lets the kernel choose a fresh address, so no Rust memory
        // is replaced. The fd is this card's live DRM node and the offset is the fake
        // offset MAP_DUMB returned for this handle; the kernel checks `len` against it.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                self.card.file.as_raw_fd(),
                request.offset as i64,
            )
        };

        if ptr.addr() == MAP_FAILED {
            Err(io::Error::last_os_error())
        } else {
            Ok(DumbMapping {
                ptr,
                len,
                words: visible_bytes as usize / size_of::<u32>(),
                _exclusive: std::marker::PhantomData,
            })
        }
    }

    pub fn destroy(mut self) -> io::Result<()> {
        self.destroy_handle()?;
        self.info.handle = 0;

        Ok(())
    }

    fn destroy_handle(&self) -> io::Result<()> {
        self.card.rw(
            DRM_IOCTL_MODE_DESTROY_DUMB_NR,
            &mut DestroyDumb {
                handle: self.info.handle,
            },
        )
    }
}

impl Drop for Dumb<'_> {
    fn drop(&mut self) {
        if self.info.handle != 0 {
            let _ = self.destroy_handle();
        }
    }
}

/// A shared writable mapping of a dumb buffer, unmapped on drop.
pub struct DumbMapping<'a> {
    /// Ties the mapping to an exclusive borrow of its `Dumb`, or to nothing for
    /// `into_mapping`, which keeps the GEM object alive through the VMA alone.
    _exclusive: std::marker::PhantomData<&'a mut ()>,
    /// Start of the VMA; page-aligned, so also aligned for `u32`.
    ptr: *mut c_void,
    /// Length of the VMA in bytes; at most `isize::MAX`.
    len: usize,
    /// Number of whole `u32` words in the visible `pitch * height` bytes; within `len`.
    words: usize,
}

impl DumbMapping<'_> {
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: the live exclusive mapping covers len writable bytes.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.cast(), self.len) }
    }

    /// Visible scanlines including pitch padding. Prefer sequential writes.
    pub fn words_mut(&mut self) -> &mut [u32] {
        let ptr = self.ptr.cast::<u32>();
        assert!(!ptr.is_null() && ptr.is_aligned());

        // SAFETY: this exclusive borrow owns the aligned writable VMA. The
        // checked pitch times height fits its length; all u32 bit patterns are valid.
        unsafe { std::slice::from_raw_parts_mut(ptr, self.words) }
    }

    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> io::Result<()> {
        if offset.checked_add(bytes.len()).is_none_or(|n| n > self.len) {
            return Err(invalid());
        }

        // SAFETY: the check above keeps `offset..offset + bytes.len()` within this live,
        // writable mapping. The source is Rust-owned memory, disjoint from the VMA.
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.ptr.cast::<u8>().add(offset),
                bytes.len(),
            )
        };

        Ok(())
    }
}

impl Drop for DumbMapping<'_> {
    fn drop(&mut self) {
        // SAFETY: `ptr` and `len` describe exactly the range mmap returned, and no slice
        // borrowed from it can outlive `self`.
        unsafe {
            munmap(self.ptr, self.len);
        }
    }
}
