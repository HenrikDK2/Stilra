use super::*;

#[test]
fn stalled_sources_do_not_exhaust_the_transfer_table() {
    let mut transfers = Transfers::<u32>::new(16)
        .unwrap()
        .with_timeout(Duration::ZERO);
    let held: Vec<_> = (0..40).map(|tag| transfers.receive(tag).unwrap()).collect();

    assert_eq!(held.len(), 40);
    assert!(transfers.pending.len() <= 1);
}

#[test]
fn stalled_read_completes_with_timeout_error() {
    let mut transfers = Transfers::<u32>::new(16)
        .unwrap()
        .with_timeout(Duration::ZERO);
    let _writer = transfers.receive(7).unwrap();

    let (tag, result) = transfers.ready().unwrap().unwrap();

    assert_eq!(tag, 7);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
}

#[test]
fn new_paste_does_not_discard_earlier_timeout_notifications() {
    let mut transfers = Transfers::new(1024).unwrap().with_timeout(Duration::ZERO);
    let _folder = transfers.receive("folder").unwrap();
    let _text = transfers.receive("text").unwrap();

    for expected in ["folder", "text"] {
        let (tag, result) = transfers.ready().unwrap().unwrap();
        assert_eq!(tag, expected);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    assert!(transfers.ready().unwrap().is_none());
}

#[test]
fn silent_sources_wake_the_event_loop_until_every_paste_is_reported() {
    use stilra_sys::event::wait_readable;

    let mut transfers = Transfers::new(1024).unwrap().with_timeout(Duration::ZERO);
    let poll = transfers.readiness();
    let _held: Vec<_> = (0..3).map(|tag| transfers.receive(tag).unwrap()).collect();

    for expected in 0..3 {
        assert!(wait_readable(poll.as_fd(), Duration::from_secs(1)).unwrap());
        let (tag, result) = transfers.ready().unwrap().unwrap();
        assert_eq!(tag, expected);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    assert!(!wait_readable(poll.as_fd(), Duration::ZERO).unwrap());
}

#[test]
fn partial_writes_complete_on_the_shared_readiness_source() {
    let payload: Arc<[u8]> = (0..1024 * 1024).map(|index| (index % 251) as u8).collect();
    let mut transfers = Transfers::new(payload.len()).unwrap();
    let destination = transfers.receive(17).unwrap();
    transfers.send(destination, payload.clone()).unwrap();

    let (tag, result) = transfers.ready().unwrap().unwrap();

    assert_eq!(tag, 17);
    assert_eq!(result.unwrap(), &*payload);
    assert!(transfers.pending.is_empty());
    assert!(transfers.ready().unwrap().is_none());
}

struct Writer {
    results: VecDeque<io::Result<usize>>,
    bytes: Vec<u8>,
}

impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.results.pop_front().unwrap()?;
        self.bytes.extend_from_slice(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn interrupted_writes_retry_the_same_remaining_bytes() {
    use io::ErrorKind::{Interrupted, WouldBlock};

    let mut writer = Writer {
        results: VecDeque::from([
            Err(Interrupted.into()),
            Err(Interrupted.into()),
            Ok(3),
            Err(Interrupted.into()),
            Err(WouldBlock.into()),
            Err(Interrupted.into()),
            Ok(6),
        ]),
        bytes: Vec::new(),
    };
    let bytes = b"clipboard";
    let offset = write_chunk(&mut writer, bytes).unwrap();

    assert_eq!(offset, 3);
    assert_eq!(
        write_chunk(&mut writer, &bytes[offset..])
            .unwrap_err()
            .kind(),
        WouldBlock
    );
    assert_eq!(write_chunk(&mut writer, &bytes[offset..]).unwrap(), 6);
    assert_eq!(writer.bytes, bytes);
    assert!(writer.results.is_empty());
}
