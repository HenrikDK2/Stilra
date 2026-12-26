use std::io::{BufRead, BufReader};
use std::os::fd::AsFd;
pub(super) fn mapped(
    stdout: impl std::io::Read + AsFd,
    display: std::os::fd::BorrowedFd,
    mut dispatch: impl FnMut(),
) -> std::io::Result<String> {
    use stilra_sys::event::{Poll, Timer};
    let poll = Poll::new()?;
    let timer = Timer::new()?;
    timer.set(stilra_test::HANG_TIMEOUT.as_nanos() as u64)?;
    timer.watch(&poll, 3)?;
    poll.watch(display, 1)?;
    poll.watch(stdout.as_fd(), 2)?;
    stilra_sys::inherit::nonblocking(stdout.as_fd())?;

    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    let end = std::time::Instant::now() + stilra_test::HANG_TIMEOUT;
    while std::time::Instant::now() < end {
        match poll.wait()? {
            1 => dispatch(),
            2 => match reader.read_until(b'\n', &mut line) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => return String::from_utf8(line).map_err(std::io::Error::other),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            },
            _ => break,
        }
    }
    Err(std::io::ErrorKind::TimedOut.into())
}

#[test]
fn eof_is_not_a_mapping_and_sync_can_arrive_late() {
    use std::io::Write;
    let (a, b) = std::io::pipe().unwrap();
    let (c, mut d) = std::io::pipe().unwrap();
    drop(b);
    assert!(mapped(a, c.as_fd(), || panic!("unexpected dispatch")).is_err());
    let (a, mut b) = std::io::pipe().unwrap();
    d.write_all(&[1]).unwrap();
    let mut dispatched = false;
    let line = mapped(a, c.as_fd(), || {
        if !dispatched {
            b.write_all(b"mapped\n").unwrap();
            dispatched = true;
        }
    })
    .unwrap();
    assert_eq!(line, "mapped\n");
    assert!(dispatched);
}
