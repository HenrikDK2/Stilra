//! Read and write Wayland selection descriptors on the client event loop.

use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
    time::Duration,
};

use stilra_sys::{
    event::{Poll, Timer},
    inherit::nonblocking,
    secret::erase,
    time::monotonic_ns,
};

/// How long a source may hold a transfer open before it is dropped.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PENDING: usize = 32;
const TIMER: u64 = 0;

/// Received bytes; erased on every path that drops them, because a paste may
/// hold a credential. Backed by a fixed-length pre-allocated buffer so reads
/// never reallocate and leave un-erased copies behind on the heap.
struct Received {
    buf: Vec<u8>,
    len: usize,
}

impl Received {
    fn new(capacity: usize) -> Self {
        Self {
            buf: vec![0u8; capacity],
            len: 0,
        }
    }

    fn into_vec(mut self) -> Vec<u8> {
        self.buf.truncate(self.len);
        std::mem::take(&mut self.buf)
    }
}

impl Drop for Received {
    fn drop(&mut self) {
        erase(&mut self.buf);
    }
}

enum Transfer<T> {
    Read(File, Received, T),
    Write(File, Arc<[u8]>, usize),
}

/// Bounded transfers dispatched by readiness on one poll descriptor.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut transfers = stilra_wlclient::data_transfer::Transfers::new(1024)?;
/// let destination = transfers.receive("paste")?;
/// // Pass destination.as_fd() to wl_data_offer.receive and drop it.
/// # Ok(())
/// # }
/// ```
pub struct Transfers<T> {
    poll: Arc<Poll>,
    timer: Timer,
    timed_out: VecDeque<T>,
    pending: HashMap<u64, (u64, Transfer<T>)>,
    serial: u64,
    limit: usize,
    timeout: Duration,
}

impl<T> Transfers<T> {
    pub fn new(limit: usize) -> io::Result<Self> {
        let poll = Arc::new(Poll::new()?);
        Ok(Self {
            timer: Timer::registered(&poll, TIMER)?,
            poll,
            timed_out: VecDeque::new(),
            pending: HashMap::new(),
            serial: 0,
            limit,
            timeout: DEFAULT_TIMEOUT,
        })
    }

    /// Replace the per-transfer deadline.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub(crate) fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn readiness(&self) -> Arc<Poll> {
        self.poll.clone()
    }

    pub fn receive(&mut self, tag: T) -> io::Result<OwnedFd> {
        self.receive_limited(tag, self.limit)
    }

    /// Receive up to `limit` bytes (clamped to this instance's limit) without
    /// upfront-allocating the full instance limit for small transfers like text pastes.
    pub fn receive_limited(&mut self, tag: T, limit: usize) -> io::Result<OwnedFd> {
        let (reader, writer) = io::pipe()?;
        let reader = File::from(OwnedFd::from(reader));
        nonblocking(&reader)?;
        let serial = self.next_serial()?;
        self.poll.watch(reader.as_fd(), serial)?;

        let cap = limit.min(self.limit);
        // Fixed-size pre-allocated storage so no regrown copy is ever left behind.
        let buffer = Received::new(cap.saturating_add(1));

        self.track(serial, Transfer::Read(reader, buffer, tag))?;

        Ok(writer.into())
    }

    pub fn send(&mut self, fd: OwnedFd, data: Arc<[u8]>) -> io::Result<()> {
        let mut file = File::from(fd);
        nonblocking(&file)?;

        let offset = match write_chunk(&mut file, &data) {
            Ok(count) if count == data.len() => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => 0,
            Err(error) => return Err(error),
        };

        let serial = self.next_serial()?;
        self.poll
            .watch_service(file.as_fd(), serial, false, true, false)?;
        self.track(serial, Transfer::Write(file, data, offset))
    }

    fn next_serial(&mut self) -> io::Result<u64> {
        self.reap_expired();

        // Allow a second batch while the first batch of timeout tags awaits
        // delivery. Keep both active transfers and outstanding results bounded.
        if self.pending.len() >= MAX_PENDING
            || self.pending.len() + self.timed_out.len() >= 2 * MAX_PENDING
        {
            return Err(io::Error::other("Too many data transfers"));
        }

        self.serial = self.serial.wrapping_add(1).max(1);

        Ok(self.serial)
    }

    fn track(&mut self, serial: u64, transfer: Transfer<T>) -> io::Result<()> {
        let timeout = u64::try_from(self.timeout.as_nanos()).unwrap_or(u64::MAX);
        let deadline = monotonic_ns().saturating_add(timeout).max(1);
        self.pending.insert(serial, (deadline, transfer));
        if let Err(error) = self.arm() {
            self.drop_transfer(serial);
            return Err(error);
        }

        Ok(())
    }

    fn oldest(&self) -> Option<(u64, u64)> {
        self.pending
            .iter()
            .map(|(&serial, (deadline, _))| (*deadline, serial))
            .min()
    }

    /// Keep the poll readable for queued results. An idle client has no deadline.
    fn arm(&self) -> io::Result<()> {
        let deadline = if self.timed_out.is_empty() {
            self.oldest().map_or(0, |(deadline, _)| deadline)
        } else {
            // An absolute deadline in the past fires immediately.
            1
        };
        self.timer.set_at(deadline)
    }

    fn drop_transfer(&mut self, serial: u64) -> Option<Transfer<T>> {
        let (_, transfer) = self.pending.remove(&serial)?;

        let (Transfer::Read(file, ..) | Transfer::Write(file, ..)) = &transfer;
        let _ = self.poll.unwatch(file.as_fd());

        Some(transfer)
    }

    fn reap_expired(&mut self) {
        let now = monotonic_ns();
        while let Some((deadline, serial)) = self.oldest()
            && deadline <= now
        {
            // Release descriptors and buffers immediately. Only the read tag is
            // needed to finish the caller's pending operation on its next poll.
            if let Some(Transfer::Read(_, _, tag)) = self.drop_transfer(serial) {
                self.timed_out.push_back(tag);
            }
        }
    }

    /// Return the next completed read. A closed descriptor releases its subscription.
    /// A transfer held open past the deadline completes with a timeout error.
    pub fn ready(&mut self) -> io::Result<Option<(T, io::Result<Vec<u8>>)>> {
        let result = self.read_ready()?;
        self.arm()?;
        Ok(result)
    }

    fn read_ready(&mut self) -> io::Result<Option<(T, io::Result<Vec<u8>>)>> {
        loop {
            self.reap_expired();
            if let Some(tag) = self.timed_out.pop_front() {
                let error = io::Error::new(io::ErrorKind::TimedOut, "Data transfer timed out");
                return Ok(Some((tag, Err(error))));
            }

            let Some(serial) = self.poll.try_wait()? else {
                return Ok(None);
            };

            if serial == TIMER {
                self.timer.consume()?;
                continue;
            }

            let Some((_, transfer)) = self.pending.get_mut(&serial) else {
                continue;
            };

            match transfer {
                Transfer::Read(file, bytes, _) => {
                    let result = loop {
                        if bytes.len == bytes.buf.len() {
                            break Ok(());
                        }

                        match file.read(&mut bytes.buf[bytes.len..]) {
                            Ok(0) => break Ok(()),
                            Ok(count) => bytes.len += count,
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            Err(error) => break Err(error),
                        }
                    };

                    let transfer_limit = bytes.buf.len().saturating_sub(1);
                    if bytes.len <= transfer_limit
                        && result
                            .as_ref()
                            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
                    {
                        continue;
                    }

                    let Some(Transfer::Read(_, bytes, tag)) = self.drop_transfer(serial) else {
                        unreachable!("the transfer was read above");
                    };

                    let result = if bytes.len > transfer_limit {
                        Err(io::Error::other("Data transfer is too large"))
                    } else {
                        result.map(|()| bytes.into_vec())
                    };

                    return Ok(Some((tag, result)));
                }
                Transfer::Write(file, bytes, offset) => {
                    match write_chunk(file, &bytes[*offset..]) {
                        Ok(written) if written != 0 && *offset + written < bytes.len() => {
                            *offset += written;
                            continue;
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                        _ => {}
                    }

                    self.drop_transfer(serial);
                }
            }
        }
    }
}

/// An interrupted write consumed no bytes; retry the same slice.
fn write_chunk(file: &mut impl Write, bytes: &[u8]) -> io::Result<usize> {
    loop {
        match file.write(bytes) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod zeroize_tests {
    use super::*;

    #[test]
    fn read_ready_never_reallocates_preallocated_buffer() {
        let limit = 64;
        let mut transfers = Transfers::new(limit).unwrap();
        let mut writer = File::from(transfers.receive("secret").unwrap());

        let initial_ptr = transfers
            .pending
            .values()
            .find_map(|(_, transfer)| match transfer {
                Transfer::Read(_, bytes, _) => Some(bytes.buf.as_ptr()),
                Transfer::Write(..) => None,
            })
            .expect("pending read transfer");

        // Write `limit` bytes in small chunks so a `read_to_end` implementation would
        // reserve extra spare capacity and reallocate the Vec mid-transfer.
        let payload: Vec<u8> = (0..limit).map(|i| b'A' + (i % 26) as u8).collect();
        for chunk in payload.chunks(7) {
            writer.write_all(chunk).unwrap();
            assert!(transfers.ready().unwrap().is_none());
        }
        drop(writer);

        let (tag, result) = transfers.ready().unwrap().expect("completed transfer");
        assert_eq!(tag, "secret");
        let received = result.unwrap();
        assert_eq!(received, payload);
        assert_eq!(
            received.as_ptr(),
            initial_ptr,
            "buffer reallocated during transfer, leaving an un-erased heap copy"
        );
        assert_eq!(received.capacity(), limit + 1);
    }

    #[test]
    fn receive_limited_caps_allocation_and_rejects_oversized_payload() {
        let mut transfers = Transfers::new(16 * 1024 * 1024).unwrap();
        let mut writer = File::from(transfers.receive_limited("small", 16).unwrap());
        writer.write_all(b"hello").unwrap();
        drop(writer);
        let (tag, res) = transfers.ready().unwrap().expect("completed");
        assert_eq!(tag, "small");
        let received = res.unwrap();
        assert_eq!(received, b"hello");
        assert_eq!(received.capacity(), 17);

        let mut writer = File::from(transfers.receive_limited("over", 4).unwrap());
        writer.write_all(b"12345").unwrap();
        drop(writer);
        let (tag, res) = transfers.ready().unwrap().expect("oversized");
        assert_eq!(tag, "over");
        assert!(res.is_err());
    }
}
