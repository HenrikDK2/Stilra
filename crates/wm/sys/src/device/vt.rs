//! Foreground Linux text console. SIGUSR1 is blocked and consumed by the event loop.
use std::{
    fs::{File, OpenOptions},
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    sync::Arc,
};

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
    fn tcgetpgrp(fd: i32) -> i32;
    fn getpgrp() -> i32;
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Mode {
    mode: u8,
    wait: u8,
    release: i16,
    acquire: i16,
    free: i16,
}
fn check(n: i32) -> io::Result<()> {
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn get<T: Default>(file: &File, req: usize) -> io::Result<T> {
    let mut value = T::default();
    // SAFETY: private callers pair each read ioctl with writable storage of its UAPI type.
    check(unsafe { ioctl(file.as_raw_fd(), req, &mut value) })?;
    Ok(value)
}
struct Saved {
    file: File,
    mode: Mode,
    keyboard: i32,
    display: i32,
}
impl Saved {
    fn scalar(&self, req: usize, v: i32) -> io::Result<()> {
        // SAFETY: these console ioctls take a scalar argument.
        check(unsafe { ioctl(self.file.as_raw_fd(), req, v) })
    }
    fn mode(&self, m: &Mode) -> io::Result<()> {
        // SAFETY: VT_SETMODE copies sizeof(struct vt_mode) from the supplied storage.
        check(unsafe { ioctl(self.file.as_raw_fd(), 0x5602, m) })
    }
    fn restore(&self) {
        let _ = self.scalar(0x4b45, self.keyboard);
        let _ = self.scalar(0x4b3a, self.display);
        let _ = self.mode(&self.mode);
    }
}
pub struct Console(Arc<Saved>);
impl Console {
    fn foreground() -> io::Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/proc/self/fd/0")?;
        let dev = file.metadata()?.rdev();
        let state: [u16; 3] = get(&file, 0x5603)?;
        // SAFETY: foreground group queries take a live descriptor or no arguments.
        if !(0x401..=0x43f).contains(&dev)
            || dev - 0x400 != u64::from(state[0])
            || unsafe { tcgetpgrp(file.as_raw_fd()) != getpgrp() }
        {
            return Err(io::Error::other(
                "start wm in the foreground on an active text VT",
            ));
        }
        Ok(file)
    }
    pub fn check() -> io::Result<()> {
        Self::foreground().map(drop)
    }
    pub fn enter() -> io::Result<Self> {
        let file = Self::foreground()?;
        let saved = Saved {
            mode: get(&file, 0x5601)?,
            keyboard: get(&file, 0x4b44)?,
            display: get(&file, 0x4b3b)?,
            file,
        };
        if saved.mode.mode != 0 || saved.display != 0 {
            return Err(io::Error::other("VT is already owned"));
        }
        let vt = Self(Arc::new(saved));
        let weak = Arc::downgrade(&vt.0);
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(s) = weak.upgrade() {
                s.restore();
            }
            previous(info);
        }));
        vt.0.mode(&Mode {
            mode: 1,
            release: 10,
            acquire: 12,
            ..Default::default()
        })?;
        vt.0.scalar(0x4b45, 4)?;
        vt.0.scalar(0x4b3a, 1)?;
        Ok(vt)
    }
    pub fn active(&self) -> io::Result<bool> {
        let state: [u16; 3] = get(&self.0.file, 0x5603)?;
        Ok(self.0.file.metadata()?.rdev() == 0x400 + u64::from(state[0]))
    }
    pub fn switch(&self, n: u16) -> io::Result<()> {
        self.0.scalar(0x5606, n.into())
    }
    pub fn release(&self) -> io::Result<()> {
        self.0.scalar(0x5605, 1)
    }
    pub fn acquire(&self) -> io::Result<()> {
        self.0.scalar(0x5605, 2)
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        self.0.restore()
    }
}
