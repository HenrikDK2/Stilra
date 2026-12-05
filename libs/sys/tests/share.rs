use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use stilra_sys::{
    ancillary::{self, MAX_FDS},
    event::Poll,
    eventfd::EventFd,
    memory::anonymous_file,
    peercred::peer_credentials,
    shared_mapping::SharedMapping,
};

const MARKER_BYTES: [&[u8]; 3] = [b"first", b"second", b"third"];

fn temp_file_with(contents: &[u8]) -> io::Result<File> {
    let file = anonymous_file()?;
    file.set_len(contents.len() as u64)?;
    (&file).write_all(contents)?;

    Ok(file)
}

const O_CLOEXEC: u32 = 0o2000000;

/// Reopen through procfs so the read starts at offset zero.
fn read_all_from_start(fd: &OwnedFd) -> io::Result<Vec<u8>> {
    let mut contents = Vec::new();
    File::open(format!("/proc/self/fd/{}", fd.as_raw_fd()))?.read_to_end(&mut contents)?;

    Ok(contents)
}

fn is_cloexec(fd: &OwnedFd) -> io::Result<bool> {
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))?;
    let flags_line = info
        .lines()
        .find_map(|line| line.strip_prefix("flags:"))
        .ok_or_else(|| io::Error::other("fdinfo has no flags"))?;
    let flags = u32::from_str_radix(flags_line.trim(), 8).map_err(io::Error::other)?;

    Ok(flags & O_CLOEXEC != 0)
}

#[test]
fn socketpair_passes_three_fds_with_data() -> io::Result<()> {
    let (sender, receiver) = UnixStream::pair()?;
    let files = MARKER_BYTES
        .iter()
        .map(|bytes| temp_file_with(bytes))
        .collect::<io::Result<Vec<_>>>()?;
    let borrowed: Vec<_> = files.iter().map(|file| file.as_fd()).collect();

    let sent = ancillary::send(&sender, b"hello", &borrowed)?;
    assert_eq!(sent, 5);

    let mut buffer = [0u8; 16];
    let mut fds = Vec::with_capacity(MAX_FDS);
    let report = ancillary::recv(&receiver, &mut buffer, &mut fds)?;

    assert_eq!(report.bytes, 5);
    assert_eq!(&buffer[..5], b"hello");
    assert!(!report.data_truncated && !report.fds_truncated);
    assert_eq!(fds.len(), 3);

    for (fd, expected) in fds.iter().zip(MARKER_BYTES) {
        assert!(is_cloexec(fd)?, "report descriptor must be CLOEXEC");
        assert_eq!(read_all_from_start(fd)?, expected);
    }

    Ok(())
}

#[test]
fn reused_fd_vector_keeps_capacity() -> io::Result<()> {
    let (sender, receiver) = UnixStream::pair()?;
    let file = temp_file_with(b"x")?;
    let mut buffer = [0u8; 4];
    let mut fds = Vec::with_capacity(MAX_FDS);
    let capacity = fds.capacity();

    for _ in 0..4 {
        ancillary::send(&sender, b"a", &[file.as_fd()])?;
        ancillary::recv(&receiver, &mut buffer, &mut fds)?;
        assert_eq!(fds.len(), 1);
        fds.clear();
    }

    assert_eq!(fds.capacity(), capacity);

    Ok(())
}

#[test]
fn data_without_fds_and_closed_stream() -> io::Result<()> {
    let (sender, receiver) = UnixStream::pair()?;
    let mut buffer = [0u8; 8];
    let mut fds = Vec::new();

    ancillary::send(&sender, b"plain", &[])?;
    let report = ancillary::recv(&receiver, &mut buffer, &mut fds)?;
    assert_eq!(report.bytes, 5);
    assert!(fds.is_empty());

    drop(sender);
    let closed = ancillary::recv(&receiver, &mut buffer, &mut fds)?;
    assert_eq!(closed.bytes, 0);

    Ok(())
}

#[test]
fn fd_count_limit_is_enforced() -> io::Result<()> {
    let (sender, receiver) = UnixStream::pair()?;
    let file = temp_file_with(b"x")?;
    let too_many = vec![file.as_fd(); MAX_FDS + 1];

    let error = ancillary::send(&sender, b"a", &too_many).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

    let mut buffer = [0u8; 4];
    let mut fds = Vec::new();
    ancillary::send(&sender, b"ab", &[file.as_fd(); MAX_FDS])?;
    let report = ancillary::recv(&receiver, &mut buffer[..1], &mut fds)?;
    assert_eq!(report.bytes, 1);
    assert_eq!(fds.len(), MAX_FDS);
    assert!(!report.fds_truncated);

    Ok(())
}

#[test]
fn datagram_data_truncation_is_flagged() -> io::Result<()> {
    let (sender, receiver) = std::os::unix::net::UnixDatagram::pair()?;
    let mut buffer = [0u8; 2];
    let mut fds = Vec::new();

    ancillary::send(&sender, b"longer", &[])?;
    let report = ancillary::recv(&receiver, &mut buffer, &mut fds)?;

    assert_eq!(report.bytes, 2);
    assert!(report.data_truncated);

    Ok(())
}

#[test]
fn send_on_bad_socket_fails_and_nonblocking_recv_would_block() -> io::Result<()> {
    let file = temp_file_with(b"x")?;
    let error = ancillary::send(&file, b"a", &[]).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(88)); // ENOTSOCK

    let (_sender, receiver) = UnixStream::pair()?;
    receiver.set_nonblocking(true)?;
    let mut buffer = [0u8; 4];
    let error = ancillary::recv(&receiver, &mut buffer, &mut Vec::new()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);

    Ok(())
}

#[test]
fn eventfd_is_readable_in_poll() -> io::Result<()> {
    let counter = EventFd::new(0, false)?;
    assert_eq!(counter.read()?, None);

    let poll = Poll::new()?;
    poll.watch(counter.as_fd(), 77)?;
    counter.signal(2)?;
    counter.signal(3)?;

    assert_eq!(poll.wait()?, 77);
    assert_eq!(counter.read()?, Some(5));
    assert_eq!(counter.read()?, None);

    Ok(())
}

#[test]
fn eventfd_semaphore_counts_down_and_clone_shares() -> io::Result<()> {
    let semaphore = EventFd::new(2, true)?;
    let sibling = semaphore.try_clone()?;

    assert_eq!(semaphore.read()?, Some(1));
    assert_eq!(sibling.read()?, Some(1));
    assert_eq!(semaphore.read()?, None);

    sibling.signal(1)?;
    assert_eq!(semaphore.read()?, Some(1));

    Ok(())
}

#[test]
fn eventfd_overflow_would_block_and_fd_passes_between_peers() -> io::Result<()> {
    let counter = EventFd::new(0, false)?;
    counter.signal(u64::MAX - 1)?;
    assert_eq!(
        counter.signal(1).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    counter.read()?;

    let (sender, receiver) = UnixStream::pair()?;
    ancillary::send(&sender, b"e", &[counter.as_fd()])?;
    let mut fds = Vec::new();
    ancillary::recv(&receiver, &mut [0u8; 1], &mut fds)?;
    let remote = EventFd::from_fd(fds.remove(0));

    remote.signal(9)?;
    assert_eq!(counter.read()?, Some(9));

    Ok(())
}

#[test]
fn peer_credentials_report_own_process() -> io::Result<()> {
    let (left, right) = UnixStream::pair()?;
    let credentials = peer_credentials(&left)?;

    assert_eq!(credentials.pid, std::process::id());
    assert_eq!(peer_credentials(&right)?, credentials);

    let file = temp_file_with(b"x")?;
    assert!(peer_credentials(&file).is_err());

    Ok(())
}

#[test]
fn mappings_of_one_memfd_share_bytes() -> io::Result<()> {
    let file = anonymous_file()?;
    file.set_len(8192)?;
    let writer = SharedMapping::read_write(&file, 8192)?;
    let reader = SharedMapping::read_only(&file, 8192)?;
    assert_eq!(writer.len(), 8192);

    writer.write(4090, b"across-page")?;
    let mut copy = [0u8; 11];
    reader.read(4090, &mut copy)?;
    assert_eq!(&copy, b"across-page");

    let mut head = [1u8; 4];
    reader.read(0, &mut head)?;
    assert_eq!(head, [0; 4]);

    Ok(())
}

#[test]
fn received_memfd_maps_to_sender_writes() -> io::Result<()> {
    let (sender, receiver) = UnixStream::pair()?;
    let file = anonymous_file()?;
    file.set_len(4096)?;
    let local = SharedMapping::read_write(&file, 4096)?;

    ancillary::send(&sender, b"m", &[file.as_fd()])?;
    let mut fds = Vec::new();
    ancillary::recv(&receiver, &mut [0u8; 1], &mut fds)?;
    let remote = SharedMapping::read_write(&fds[0], 4096)?;

    local.write(100, b"ping")?;
    let mut bytes = [0u8; 4];
    remote.read(100, &mut bytes)?;
    assert_eq!(&bytes, b"ping");

    remote.write(200, b"pong")?;
    local.read(200, &mut bytes)?;
    assert_eq!(&bytes, b"pong");

    Ok(())
}

#[test]
fn mapping_errors() -> io::Result<()> {
    let file = anonymous_file()?;
    file.set_len(4096)?;

    let too_long = SharedMapping::read_write(&file, 4097).err().unwrap();
    assert_eq!(too_long.kind(), io::ErrorKind::InvalidInput);
    let empty = SharedMapping::read_write(&file, 0).err().unwrap();
    assert_eq!(empty.kind(), io::ErrorKind::InvalidInput);

    let mapping = SharedMapping::read_write(&file, 4096)?;
    let mut buffer = [0u8; 8];
    assert_eq!(
        mapping.read(4090, &mut buffer).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        mapping.write(usize::MAX, &buffer).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );

    let read_only = SharedMapping::read_only(&file, 4096)?;
    assert_eq!(
        read_only.write(0, b"x").unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );

    let (socket, _peer) = UnixStream::pair()?;
    assert!(SharedMapping::read_write(&socket, 4096).is_err());

    Ok(())
}
