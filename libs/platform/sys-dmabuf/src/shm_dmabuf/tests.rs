//! Kernel rules a compositor meets when it wraps a client's wl_shm pool in a udmabuf.
//! Skips without `/dev/udmabuf`; prints each finding so a VM run doubles as a report.
use crate::dmabuf::Udmabuf;
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::os::unix::fs::FileExt;
use stilra_sys::memory::{Mapping, anonymous_file};

fn page() -> u64 {
    super::page_size() as u64
}
const F_ADD_SEALS: i32 = 1033;
const F_GET_SEALS: i32 = 1034;
const F_SEAL_SEAL: i32 = 1;
const F_SEAL_SHRINK: i32 = 2;
const F_SEAL_GROW: i32 = 4;
const F_SEAL_WRITE: i32 = 8;
const FALLOC_FL_KEEP_SIZE: i32 = 1;
const FALLOC_FL_PUNCH_HOLE: i32 = 2;
const EINVAL: i32 = 22;

unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, ...) -> i32;
    fn fallocate(fd: i32, mode: i32, offset: i64, len: i64) -> i32;
    fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> i32;
}

fn device() -> Option<Udmabuf> {
    let device = Udmabuf::open().ok();

    if device.is_none() {
        eprintln!("skipped: /dev/udmabuf does not open");
    }

    device
}

fn pool(len: u64, seals: i32) -> File {
    let file = anonymous_file().unwrap();
    file.set_len(len).unwrap();

    if seals != 0 {
        add_seals(&file, seals).unwrap();
    }

    file
}

fn add_seals(file: &File, seals: i32) -> std::io::Result<()> {
    // SAFETY: integer command on a live descriptor.
    if unsafe { fcntl(file.as_raw_fd(), F_ADD_SEALS, seals) } < 0 {
        return Err(std::io::Error::last_os_error());
    }

    Ok(())
}

fn seals(file: &File) -> i32 {
    // SAFETY: integer command on a live descriptor.
    unsafe { fcntl(file.as_raw_fd(), F_GET_SEALS) }
}

fn errno(result: std::io::Result<std::os::fd::OwnedFd>) -> Option<i32> {
    result.err().and_then(|error| error.raw_os_error())
}

fn read_all(map: &Mapping, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    assert!(map.copy_rows(0, len, &mut bytes, len, len, 1));

    bytes
}

#[test]
fn creation_needs_a_shrink_seal_and_whole_pages() {
    let Some(device) = device() else { return };

    let unsealed = pool(4 * page(), 0);
    assert_eq!(
        errno(device.create(unsealed.as_fd(), 0, page())),
        Some(EINVAL)
    );

    // A receiver of the fd may add the seal while the creator left sealing open.
    add_seals(&unsealed, F_SEAL_SHRINK).unwrap();
    device.create(unsealed.as_fd(), 0, page()).unwrap();

    let sealed = pool(4 * page(), F_SEAL_SHRINK);
    device.create(sealed.as_fd(), page(), 2 * page()).unwrap();
    assert_eq!(
        errno(device.create(sealed.as_fd(), 16, page())),
        Some(EINVAL)
    );
    assert_eq!(
        errno(device.create(sealed.as_fd(), 0, page() + 16)),
        Some(EINVAL)
    );
    assert!(
        device
            .create(sealed.as_fd(), 3 * page(), 2 * page())
            .is_err(),
        "range past the end"
    );

    // Write-sealed memfds are refused: the dma-buf would allow writes.
    let frozen = pool(page(), F_SEAL_SHRINK | F_SEAL_WRITE);
    assert_eq!(
        errno(device.create(frozen.as_fd(), 0, page())),
        Some(EINVAL)
    );

    // A memfd made without MFD_ALLOW_SEALING carries F_SEAL_SEAL: nobody can qualify it.
    // SAFETY: NUL-terminated name; a successful call returns a fresh descriptor.
    let closed = unsafe { File::from_raw_fd(memfd_create(c"closed".as_ptr(), 1)) };
    closed.set_len(page()).unwrap();
    assert_eq!(seals(&closed), F_SEAL_SEAL);
    assert_eq!(
        add_seals(&closed, F_SEAL_SHRINK).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(device.create(closed.as_fd(), 0, page()).is_err());

    // Files that are not shmem are refused outright.
    let regular = File::open("/proc/self/exe").unwrap();
    assert!(device.create(regular.as_fd(), 0, page()).is_err());
}

#[test]
fn size_limit_is_per_dmabuf() {
    let Some(device) = device() else { return };

    // Sandboxes exposing /dev/udmabuf may hide its module parameters. The
    // compositor's conservative fallback is not the kernel's configured limit.
    let admission = super::size_limit();
    let kernel = match std::fs::read_to_string("/sys/module/udmabuf/parameters/size_limit_mb") {
        Ok(text) => {
            let configured = text.trim().parse::<u64>().unwrap() << 20;
            assert_eq!(admission, configured);
            configured
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            assert_eq!(admission, 64 << 20);
            eprintln!("size_limit_mb hidden, testing the signed module parameter's upper bound");
            (i32::MAX as u64) << 20
        }
        Err(error) => panic!("read udmabuf size_limit_mb: {error}"),
    };

    let layout = super::Layout {
        offset: 0,
        stride: admission,
        width: 1,
        height: 2,
    };
    assert_eq!(
        super::pages(0, layout.span().unwrap()),
        Some((0, admission + page()))
    );
    assert_eq!(
        super::admit(&layout, admission).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );

    // Sparse: nothing is resident until udmabuf pins the range.
    let file = pool(kernel + page(), F_SEAL_SHRINK);
    assert_eq!(
        errno(device.create(file.as_fd(), 0, kernel + page())),
        Some(EINVAL)
    );

    // 4372x2498 ARGB, the owner's Firefox window: 43.7 MB, under the default limit.
    let firefox = (4372 * 4 * 2498u64).next_multiple_of(page());
    assert!(firefox <= admission);
    let started = std::time::Instant::now();
    let dmabuf = device.create(file.as_fd(), 0, firefox).unwrap();
    eprintln!(
        "finding: create+pin of {firefox} sparse bytes took {:?}",
        started.elapsed()
    );
    drop(dmabuf);

    let started = std::time::Instant::now();
    let dmabuf = device.create(file.as_fd(), 0, firefox).unwrap();
    eprintln!(
        "finding: create+pin of {firefox} resident bytes took {:?}",
        started.elapsed()
    );
    drop(dmabuf);
}

#[test]
fn dmabuf_shares_the_pool_pages_until_a_hole_is_punched() {
    let Some(device) = device() else { return };

    let len = 8 * page();
    let mut file = pool(len, F_SEAL_SHRINK);
    file.write_all(&vec![0x11; len as usize]).unwrap();

    let dmabuf = device.create(file.as_fd(), 0, len).unwrap();
    let map = crate::dmabuf::map_system_memory(dmabuf.as_fd(), len as usize).unwrap();
    assert!(
        read_all(&map, len as usize)
            .iter()
            .all(|&byte| byte == 0x11)
    );

    // Later client writes show through: the image needs no second import.
    file.write_all_at(&[0x22; 64], page()).unwrap();
    assert_eq!(
        read_all(&map, len as usize)[page() as usize..][..64],
        [0x22; 64]
    );

    // Growing the pool (wl_shm_pool.resize) leaves the dma-buf valid and unchanged in size.
    file.set_len(2 * len).unwrap();
    assert_eq!(read_all(&map, len as usize)[page() as usize], 0x22);

    // Shrinking is what the seal forbids.
    assert_eq!(
        file.set_len(page()).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );

    // Punching a hole detaches the file from the pinned pages: the dma-buf keeps the
    // old content, the file reads zeros, and later writes land on new pages. The
    // compositor samples stale pixels of the same client; nothing faults.
    // SAFETY: live descriptor, in-range offsets.
    let punched = unsafe {
        fallocate(
            file.as_raw_fd(),
            FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE,
            0,
            len as i64,
        )
    };

    assert_eq!(punched, 0, "{}", std::io::Error::last_os_error());

    let mut head = [0xff; 16];
    file.seek(SeekFrom::Start(0)).unwrap();
    file.read_exact(&mut head).unwrap();
    assert_eq!(head, [0; 16], "the file lost its pages");
    assert_eq!(
        read_all(&map, len as usize)[0],
        0x11,
        "the dma-buf kept them"
    );

    file.write_all_at(&[0x33; 16], 0).unwrap();
    let stale = read_all(&map, len as usize)[0];
    eprintln!("finding: after punch-hole + rewrite the dma-buf reads {stale:#x} (0x11 = stale)");
    assert_eq!(stale, 0x11);

    // A second udmabuf over the same range sees the new pages: re-creating recovers.
    let again = device.create(file.as_fd(), 0, len).unwrap();
    let again_map = crate::dmabuf::map_system_memory(again.as_fd(), len as usize).unwrap();
    assert_eq!(read_all(&again_map, len as usize)[0], 0x33);
}

#[test]
fn pages_cover_a_buffer_that_starts_inside_a_page() {
    assert_eq!(super::pages(0, 1), Some((0, page())));
    assert_eq!(super::pages(page(), page()), Some((page(), page())));
    assert_eq!(super::pages(100, page()), Some((0, 2 * page())));
    assert_eq!(
        super::pages(page() + 16, 2 * page() - 16),
        Some((page(), 2 * page()))
    );
    assert_eq!(super::pages(0, 0), None);
    assert_eq!(super::pages(u64::MAX - 8, 16), None);
}

#[test]
fn wrap_places_an_unaligned_buffer_inside_the_dmabuf() {
    let Some(device) = device() else { return };

    // libwayland-cursor and SDL pack buffers at byte offsets.
    let file = pool(4 * page(), F_SEAL_SHRINK);
    file.write_all_at(&[0x55; 32], page() + 100).unwrap();

    let range = super::wrap(&device, file.as_fd(), page() + 100, page()).unwrap();
    assert_eq!((range.offset, range.len), (100, 2 * page()));

    let map = crate::dmabuf::map_system_memory(range.dmabuf.as_fd(), range.len as usize).unwrap();
    assert_eq!(read_all(&map, 132)[100..], [0x55; 32]);

    // Past the end of the pool the kernel refuses; the caller copies.
    assert!(super::wrap(&device, file.as_fd(), 3 * page() + 100, page()).is_err());
}

#[test]
fn grow_seal_and_closed_pool_fd_do_not_matter() {
    let Some(device) = device() else { return };

    // GTK and libwayland-cursor style: SHRINK only. Stilra's own pools: SHRINK|GROW|SEAL.
    for seals in [F_SEAL_SHRINK, F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_SEAL] {
        let file = pool(2 * page(), seals);
        let dmabuf = device.create(file.as_fd(), 0, 2 * page()).unwrap();
        file.write_all_at(&[0x44; 8], 0).unwrap();

        // The dma-buf holds the pages after every pool fd is gone.
        drop(file);
        let map = crate::dmabuf::map_system_memory(dmabuf.as_fd(), page() as usize).unwrap();
        assert_eq!(read_all(&map, 8), [0x44; 8]);
    }
}

#[test]
fn rounding_follows_the_host_page() {
    for page in [4096, 16384, 65536] {
        assert_eq!(
            super::pages_for(2 * page - 1, 2, page),
            Some((page, 2 * page))
        );
        assert_eq!(super::pages_for(0, page, page), Some((0, page)));
        assert_eq!(super::pages_for(u64::MAX - 1, 1, page), None);
    }
}
