//! When a signalled sync_file's fences signalled (`SYNC_IOC_FILE_INFO`).
use std::os::fd::{AsRawFd, BorrowedFd};
use stilra_sys::syscall::{io_read_write, ioctl};

const MAX_FENCES: usize = 8;
const FILE_INFO: usize = io_read_write(b'>', 4, size_of::<FileInfo>());

#[derive(Default)]
#[repr(C)]
struct FileInfo {
    name: [u8; 32],
    status: i32,
    flags: u32,
    count: u32,
    pad: u32,
    fences: u64,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct FenceInfo {
    names: [u8; 64],
    status: i32,
    flags: u32,
    timestamp_ns: u64,
}

const EMPTY_FENCE: FenceInfo = FenceInfo {
    names: [0; 64],
    status: 0,
    flags: 0,
    timestamp_ns: 0,
};

const _: () = {
    assert!(size_of::<FileInfo>() == 56);
    assert!(size_of::<FenceInfo>() == 80);
    assert!(FILE_INFO == 0xc038_3e04);
};

/// Read a signaled sync_file's last constituent signal on CLOCK_MONOTONIC.
/// A pending, failed, inaccessible or oversized fence set returns `None`.
/// ```
/// # fn report(fd: std::os::fd::BorrowedFd<'_>) {
/// println!("{:?}", stilra_sys_dmabuf::fence_info::fence_signal_ns(fd));
/// # }
/// ```
pub fn fence_signal_ns(fd: BorrowedFd<'_>) -> Option<u64> {
    let mut fences = [EMPTY_FENCE; MAX_FENCES];
    let mut info = FileInfo {
        count: MAX_FENCES as u32,
        fences: fences.as_mut_ptr() as usize as u64,
        ..Default::default()
    };

    // SAFETY: fd is borrowed live and info points to MAX_FENCES writable UAPI entries.
    let result = unsafe { ioctl(fd.as_raw_fd(), FILE_INFO, &mut info as *mut FileInfo) };

    if result != 0 || info.status != 1 {
        return None;
    }

    let fences = fences.get(..info.count as usize)?;

    if fences
        .iter()
        .any(|fence| fence.status != 1 || fence.timestamp_ns == 0)
    {
        return None;
    }

    fences.iter().map(|fence| fence.timestamp_ns).max()
}
