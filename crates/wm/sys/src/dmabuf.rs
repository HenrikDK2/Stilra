//! Linux dma-buf CPU access, implicit fences, and system-memory export.
use crate::memory::Mapping;
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}

#[repr(u32)]
#[derive(Clone, Copy, Debug)]
pub enum Access {
    Read = 1,
    Write = 2,
    ReadWrite = 3,
}

#[repr(C)]
struct Fence {
    flags: u32,
    fd: i32,
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
// UDMABUF_CREATE and CREATE_LIST items share layout; item flags are padding.
#[repr(C)]
struct Region {
    memfd: u32,
    flags: u32,
    offset: u64,
    size: u64,
}

#[repr(C)]
struct Header {
    flags: u32,
    count: u32,
}

const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<Fence>() == 8 && offset_of!(Fence, flags) == 0 && offset_of!(Fence, fd) == 4);
    assert!(
        size_of::<PollFd>() == 8
            && offset_of!(PollFd, fd) == 0
            && offset_of!(PollFd, events) == 4
            && offset_of!(PollFd, revents) == 6
    );
    assert!(
        size_of::<Region>() == 24
            && offset_of!(Region, memfd) == 0
            && offset_of!(Region, flags) == 4
            && offset_of!(Region, offset) == 8
            && offset_of!(Region, size) == 16
    );
    assert!(
        size_of::<Header>() == 8
            && offset_of!(Header, flags) == 0
            && offset_of!(Header, count) == 4
    );
};

fn call<T>(fd: BorrowedFd<'_>, request: usize, arg: &mut T) -> io::Result<i32> {
    loop {
        // SAFETY: private callers pair the request with its full live UAPI payload.
        let ret = unsafe { ioctl(fd.as_raw_fd(), request, arg as *mut T) };
        if ret >= 0 {
            return Ok(ret);
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

pub fn sync_start(fd: BorrowedFd<'_>, access: Access) -> io::Result<()> {
    call(fd, 0x40086200, &mut (access as u64)).map(drop)
}

pub fn sync_end(fd: BorrowedFd<'_>, access: Access) -> io::Result<()> {
    call(fd, 0x40086200, &mut (access as u64 | 4)).map(drop)
}

pub fn export_sync_file(fd: BorrowedFd<'_>, access: Access) -> io::Result<OwnedFd> {
    let mut fence = Fence {
        flags: access as u32,
        fd: -1,
    };
    call(fd, 0xc0086202, &mut fence)?;
    // SAFETY: EXPORT_SYNC_FILE installs a new owned fd on success.
    Ok(unsafe { OwnedFd::from_raw_fd(fence.fd) })
}

pub fn import_sync_file(
    fd: BorrowedFd<'_>,
    access: Access,
    fence: BorrowedFd<'_>,
) -> io::Result<()> {
    call(
        fd,
        0x40086203,
        &mut Fence {
            flags: access as u32,
            fd: fence.as_raw_fd(),
        },
    )
    .map(drop)
}

/// Nonblocking readiness check. The same sync_file fd supports EPOLLIN.
pub fn sync_file_ready(fd: BorrowedFd<'_>) -> io::Result<bool> {
    let mut p = PollFd {
        fd: fd.as_raw_fd(),
        events: 1,
        revents: 0,
    };
    loop {
        // SAFETY: one writable pollfd remains live throughout poll.
        if unsafe { poll(&mut p, 1, 0) } >= 0 {
            if p.revents & (8 | 16 | 32) != 0 {
                return Err(io::Error::other("sync_file poll error"));
            }
            return Ok(p.revents & 1 != 0);
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

pub fn exporter_name(fd: BorrowedFd<'_>) -> io::Result<String> {
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))?;
    info.lines()
        .find_map(|line| line.strip_prefix("exp_name:"))
        .map(|s| s.trim().to_owned())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing dma-buf exp_name"))
}

/// Create a read-only CPU mapping. Bracket CPU access with sync_start/sync_end.
pub fn map_system_memory(fd: BorrowedFd<'_>, len: usize) -> io::Result<Mapping> {
    if exporter_name(fd)? != "udmabuf" {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unverified system-memory exporter",
        ));
    }
    Mapping::new(fd, len)
}

pub struct Udmabuf(File);
impl Udmabuf {
    pub fn open() -> io::Result<Self> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/udmabuf")
            .map(Self)
    }

    pub fn create(&self, memfd: BorrowedFd<'_>, offset: u64, size: u64) -> io::Result<OwnedFd> {
        let fd = call(
            self.0.as_fd(),
            0x40187542,
            &mut Region {
                memfd: memfd.as_raw_fd() as u32,
                flags: 1,
                offset,
                size,
            },
        )?;
        // SAFETY: UDMABUF_CREATE returns a new owned fd on success.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn create_list(&self, regions: &[(BorrowedFd<'_>, u64, u64)]) -> io::Result<OwnedFd> {
        let count = u32::try_from(regions.len()).map_err(io::Error::other)?;
        // Native-endian u64 words keep the flexible-array payload aligned.
        let mut words = Vec::new();
        words
            .try_reserve_exact(1 + regions.len() * 3)
            .map_err(io::Error::other)?;
        words.push(1u64 | (u64::from(count) << 32));
        for &(fd, offset, size) in regions {
            words.extend([fd.as_raw_fd() as u64, offset, size]);
        }
        // SAFETY: words contains an 8-byte header plus count contiguous 24-byte items.
        let fd = unsafe { ioctl(self.0.as_raw_fd(), 0x40087543, words.as_ptr()) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: UDMABUF_CREATE_LIST returns a new owned fd on success.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}
