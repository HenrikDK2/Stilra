//! Linux dma-buf CPU access, implicit fences, and system-memory export.
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};
use stilra_sys::memory::Mapping;

use stilra_sys::syscall::{io_read_write, io_write, ioctl};

unsafe extern "C" {
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}

/// linux/dma-buf.h `DMA_BUF_BASE`: ioctl type byte of dma-buf requests.
const DMA_BUF_BASE: u8 = b'b';

/// linux/udmabuf.h ioctl type byte.
const UDMABUF_BASE: u8 = b'u';

// linux/dma-buf.h requests.
const DMA_BUF_IOCTL_SYNC: usize = io_write(DMA_BUF_BASE, 0, size_of::<u64>());
const DMA_BUF_IOCTL_EXPORT_SYNC_FILE: usize = io_read_write(DMA_BUF_BASE, 2, size_of::<Fence>());
const DMA_BUF_IOCTL_IMPORT_SYNC_FILE: usize = io_write(DMA_BUF_BASE, 3, size_of::<Fence>());

// linux/udmabuf.h requests.
const UDMABUF_CREATE: usize = io_write(UDMABUF_BASE, 0x42, size_of::<UdmabufCreate>());
const UDMABUF_CREATE_LIST: usize = io_write(UDMABUF_BASE, 0x43, size_of::<UdmabufListHeader>());

/// linux/dma-buf.h `DMA_BUF_SYNC_END`, combined with the `Access` bits.
const DMA_BUF_SYNC_END: u64 = 1 << 2;

/// linux/udmabuf.h `UDMABUF_FLAGS_CLOEXEC`.
const UDMABUF_FLAGS_CLOEXEC: u32 = 0x01;

// asm-generic/poll.h events.
const POLLIN: i16 = 0x0001;
const POLLOUT: i16 = 0x0004;
const POLLERR: i16 = 0x0008;
const POLLHUP: i16 = 0x0010;
const POLLNVAL: i16 = 0x0020;

/// Direction of CPU access to a dma-buf.
///
/// Values are linux/dma-buf.h `DMA_BUF_SYNC_READ`, `DMA_BUF_SYNC_WRITE` and
/// `DMA_BUF_SYNC_RW`.
#[repr(u32)]
#[derive(Clone, Copy, Debug)]
pub enum Access {
    Read = 1,
    Write = 2,
    ReadWrite = 3,
}

/// linux/dma-buf.h, struct dma_buf_export_sync_file and dma_buf_import_sync_file.
#[repr(C)]
struct Fence {
    flags: u32,
    fd: i32,
}

/// poll.h, struct pollfd.
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

/// linux/udmabuf.h, struct udmabuf_create.
///
/// UDMABUF_CREATE_LIST items (struct udmabuf_create_item) share this layout, with
/// `flags` as padding.
#[repr(C)]
struct UdmabufCreate {
    memfd: u32,
    flags: u32,
    offset: u64,
    size: u64,
}

/// linux/udmabuf.h, struct udmabuf_create_list without its flexible item array.
#[repr(C)]
struct UdmabufListHeader {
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
        size_of::<UdmabufCreate>() == 24
            && offset_of!(UdmabufCreate, memfd) == 0
            && offset_of!(UdmabufCreate, flags) == 4
            && offset_of!(UdmabufCreate, offset) == 8
            && offset_of!(UdmabufCreate, size) == 16
    );
    assert!(
        size_of::<UdmabufListHeader>() == 8
            && offset_of!(UdmabufListHeader, flags) == 0
            && offset_of!(UdmabufListHeader, count) == 4
    );

    assert!(DMA_BUF_IOCTL_SYNC == 0x4008_6200);
    assert!(DMA_BUF_IOCTL_EXPORT_SYNC_FILE == 0xc008_6202);
    assert!(DMA_BUF_IOCTL_IMPORT_SYNC_FILE == 0x4008_6203);
    assert!(UDMABUF_CREATE == 0x4018_7542);
    assert!(UDMABUF_CREATE_LIST == 0x4008_7543);
};

/// Issue ioctl `request` with `payload`, retrying on EINTR.
fn call<T>(fd: BorrowedFd<'_>, request: usize, payload: &mut T) -> io::Result<i32> {
    retry_ioctl(request, || {
        // SAFETY: the caller pairs the ioctl request with a writable payload of its ABI type.
        let result = unsafe { ioctl(fd.as_raw_fd(), request, payload as *mut T) };
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(result)
        }
    })
}

fn retry_ioctl(request: usize, mut attempt: impl FnMut() -> io::Result<i32>) -> io::Result<i32> {
    loop {
        match attempt() {
            Err(error)
                if error.kind() == io::ErrorKind::Interrupted
                    || (request == DMA_BUF_IOCTL_SYNC
                        && error.kind() == io::ErrorKind::WouldBlock) =>
            {
                continue;
            }
            result => return result,
        }
    }
}

#[test]
fn sync_retries_temporary_failures_only() {
    for request in [DMA_BUF_IOCTL_SYNC, DMA_BUF_IOCTL_EXPORT_SYNC_FILE] {
        let mut results = [
            Err(io::ErrorKind::Interrupted.into()),
            Err(io::ErrorKind::WouldBlock.into()),
            Ok(0),
        ]
        .into_iter();
        let result = retry_ioctl(request, || results.next().unwrap());
        if request == DMA_BUF_IOCTL_SYNC {
            assert_eq!(result.unwrap(), 0);
        } else {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::WouldBlock);
        }
    }
}

/// Begin CPU access to a dma-buf (DMA_BUF_IOCTL_SYNC with DMA_BUF_SYNC_START).
pub fn sync_start(fd: BorrowedFd<'_>, access: Access) -> io::Result<()> {
    call(fd, DMA_BUF_IOCTL_SYNC, &mut (access as u64)).map(drop)
}

/// End CPU access begun by `sync_start` with the same `access`.
pub fn sync_end(fd: BorrowedFd<'_>, access: Access) -> io::Result<()> {
    call(
        fd,
        DMA_BUF_IOCTL_SYNC,
        &mut (access as u64 | DMA_BUF_SYNC_END),
    )
    .map(drop)
}

/// Export the dma-buf's current implicit fences for `access` as a sync_file.
pub fn export_sync_file(fd: BorrowedFd<'_>, access: Access) -> io::Result<OwnedFd> {
    let mut fence = Fence {
        flags: access as u32,
        fd: -1,
    };

    call(fd, DMA_BUF_IOCTL_EXPORT_SYNC_FILE, &mut fence)?;

    // SAFETY: on success EXPORT_SYNC_FILE installed a new fd that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fence.fd) })
}

/// Add the sync_file `fence` to the dma-buf's implicit fences for `access`.
pub fn import_sync_file(
    fd: BorrowedFd<'_>,
    access: Access,
    fence: BorrowedFd<'_>,
) -> io::Result<()> {
    call(
        fd,
        DMA_BUF_IOCTL_IMPORT_SYNC_FILE,
        &mut Fence {
            flags: access as u32,
            fd: fence.as_raw_fd(),
        },
    )
    .map(drop)
}

/// Nonblocking readiness check. The same sync_file fd supports EPOLLIN.
pub fn sync_file_ready(fd: BorrowedFd<'_>) -> io::Result<bool> {
    poll_now(fd, POLLIN)
}

/// Nonblocking check that no fence (read or write) is pending on a dma-buf, so the
/// CPU may overwrite it. One poll syscall; no sync_file is created.
pub fn writable(fd: BorrowedFd<'_>) -> io::Result<bool> {
    poll_now(fd, POLLOUT)
}

/// Poll one fd for `events` without blocking; errors on POLLERR, POLLHUP or POLLNVAL.
fn poll_now(fd: BorrowedFd<'_>, events: i16) -> io::Result<bool> {
    let mut poll_entry = PollFd {
        fd: fd.as_raw_fd(),
        events,
        revents: 0,
    };

    loop {
        // SAFETY: the count of 1 matches the single exclusive `poll_entry`, which stays
        // live and writable for the whole call; a zero timeout never blocks.
        if unsafe { poll(&mut poll_entry, 1, 0) } >= 0 {
            if poll_entry.revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
                return Err(io::Error::other("dma-buf poll error"));
            }

            return Ok(poll_entry.revents & events != 0);
        }

        let error = io::Error::last_os_error();

        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Name of the driver that exported the dma-buf, from `/proc/self/fdinfo`.
pub fn exporter_name(fd: BorrowedFd<'_>) -> io::Result<String> {
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))?;
    info.lines()
        .find_map(|line| line.strip_prefix("exp_name:"))
        .map(|name| name.trim().to_owned())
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

/// An open `/dev/udmabuf`, which wraps memfd ranges as dma-bufs.
pub struct Udmabuf(File);

impl Udmabuf {
    pub fn open() -> io::Result<Self> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/udmabuf")
            .map(Self)
    }

    /// Wrap `size` bytes at `offset` of a shrink-sealed memfd as a close-on-exec dma-buf.
    pub fn create(&self, memfd: BorrowedFd<'_>, offset: u64, size: u64) -> io::Result<OwnedFd> {
        let fd = call(
            self.0.as_fd(),
            UDMABUF_CREATE,
            &mut UdmabufCreate {
                memfd: memfd.as_raw_fd() as u32,
                flags: UDMABUF_FLAGS_CLOEXEC,
                offset,
                size,
            },
        )?;

        // SAFETY: on success UDMABUF_CREATE returns a new fd that nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}
