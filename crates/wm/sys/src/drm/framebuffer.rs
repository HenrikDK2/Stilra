use super::{Card, invalid};
use std::{ffi::c_void, io, os::fd::AsRawFd};
unsafe extern "C" {
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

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
        self.rw(0xb2, &mut info)?;
        Ok(Dumb { card: self, info })
    }

    pub fn add_fb2(&self, mut fb: Framebuffer) -> io::Result<u32> {
        self.rw(0xb8, &mut fb)?;
        Ok(fb.fb_id)
    }

    pub fn remove_fb(&self, mut id: u32) -> io::Result<()> {
        self.rw(0xaf, &mut id)
    }
}

pub struct Dumb<'a> {
    card: &'a Card,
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
        let mut q = MapDumb {
            handle: self.info.handle,
            ..Default::default()
        };
        self.card.rw(0xb3, &mut q)?;
        let len = usize::try_from(self.info.size).map_err(|_| invalid())?;
        let rows = u64::from(self.info.pitch) * u64::from(self.info.height);
        if rows > self.info.size || len > isize::MAX as usize {
            return Err(invalid());
        }
        // SAFETY: kernel validates fd, size and offset and selects the address.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                3,
                1,
                self.card.0.as_raw_fd(),
                q.offset as i64,
            )
        };
        if ptr as isize == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(DumbMapping {
                ptr,
                len,
                words: rows as usize / 4,
                _exclusive: std::marker::PhantomData,
            })
        }
    }

    pub fn destroy(mut self) -> io::Result<()> {
        self.card.rw(
            0xb4,
            &mut DestroyDumb {
                handle: self.info.handle,
            },
        )?;
        self.info.handle = 0;
        Ok(())
    }
}

impl Drop for Dumb<'_> {
    fn drop(&mut self) {
        if self.info.handle != 0 {
            let _ = self.card.rw(
                0xb4,
                &mut DestroyDumb {
                    handle: self.info.handle,
                },
            );
        }
    }
}

pub struct DumbMapping<'a> {
    _exclusive: std::marker::PhantomData<&'a mut ()>,
    ptr: *mut c_void,
    len: usize,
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
        // SAFETY: destination lies within this live device mapping; source is disjoint Rust-owned storage.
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
        // SAFETY: owns exactly this mmap range.
        unsafe {
            munmap(self.ptr, self.len);
        }
    }
}
