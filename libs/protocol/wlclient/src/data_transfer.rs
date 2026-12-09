//! Read and write Wayland selection descriptors on the client event loop.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
    time::{Duration, Instant},
};

use stilra_sys::{event::Poll, inherit::nonblocking, secret::erase};

/// How long a source may hold a transfer open before it is dropped.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Received bytes; erased on every path that drops them, because a paste may
/// hold a credential.
struct Received(Vec<u8>);

impl Drop for Received {
    fn drop(&mut self) {
        erase(&mut self.0);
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
    pending: HashMap<u64, (Instant, Transfer<T>)>,
    serial: u64,
    limit: usize,
    timeout: Duration,
}

impl<T> Transfers<T> {
    pub fn new(limit: usize) -> io::Result<Self> {
        Ok(Self {
            poll: Arc::new(Poll::new()?),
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

    pub fn readiness(&self) -> Arc<Poll> {
        self.poll.clone()
    }

    pub fn receive(&mut self, tag: T) -> io::Result<OwnedFd> {
        let (reader, writer) = io::pipe()?;
        let reader = File::from(OwnedFd::from(reader));
        nonblocking(&reader)?;
        let serial = self.next_serial()?;
        self.poll.watch(reader.as_fd(), serial)?;

        // Sized for the largest accepted transfer so no regrown copy is left behind.
        let buffer = Received(Vec::with_capacity(self.limit.saturating_add(1)));

        self.pending.insert(
            serial,
            (Instant::now(), Transfer::Read(reader, buffer, tag)),
        );

        Ok(writer.into())
    }

    pub fn send(&mut self, fd: OwnedFd, data: Arc<[u8]>) -> io::Result<()> {
        let mut file = File::from(fd);
        nonblocking(&file)?;

        let offset = match file.write(&data) {
            Ok(count) if count == data.len() => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => 0,
            Err(error) => return Err(error),
        };

        let serial = self.next_serial()?;
        self.poll
            .watch_service(file.as_fd(), serial, false, true, false)?;
        self.pending.insert(
            serial,
            (Instant::now(), Transfer::Write(file, data, offset)),
        );

        Ok(())
    }

    fn next_serial(&mut self) -> io::Result<u64> {
        self.reap_expired();

        if self.pending.len() >= 32 {
            return Err(io::Error::other("Too many data transfers"));
        }

        self.serial = self.serial.wrapping_add(1);

        Ok(self.serial)
    }

    /// Serial of one transfer whose source held it open past the deadline.
    fn expired(&self) -> Option<u64> {
        self.pending
            .iter()
            .find(|(_, (started, _))| started.elapsed() >= self.timeout)
            .map(|(serial, _)| *serial)
    }

    fn drop_transfer(&mut self, serial: u64) -> Option<Transfer<T>> {
        let (_, transfer) = self.pending.remove(&serial)?;

        let (Transfer::Read(file, ..) | Transfer::Write(file, ..)) = &transfer;
        let _ = self.poll.unwatch(file.as_fd());

        Some(transfer)
    }

    fn reap_expired(&mut self) {
        while let Some(serial) = self.expired() {
            self.drop_transfer(serial);
        }
    }

    /// Return the next completed read. A closed descriptor releases its subscription.
    /// A transfer held open past the deadline completes with a timeout error.
    pub fn ready(&mut self) -> io::Result<Option<(T, io::Result<Vec<u8>>)>> {
        while let Some(serial) = self.expired() {
            if let Some(Transfer::Read(_, _, tag)) = self.drop_transfer(serial) {
                let error = io::Error::new(io::ErrorKind::TimedOut, "Data transfer timed out");

                return Ok(Some((tag, Err(error))));
            }
        }

        while let Some(serial) = self.poll.try_wait()? {
            let Some((_, transfer)) = self.pending.get_mut(&serial) else {
                continue;
            };

            match transfer {
                Transfer::Read(file, bytes, _) => {
                    let remaining = self.limit.saturating_sub(bytes.0.len()) + 1;
                    let result = file.take(remaining as u64).read_to_end(&mut bytes.0);

                    if bytes.0.len() <= self.limit
                        && result
                            .as_ref()
                            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
                    {
                        continue;
                    }

                    let Some(Transfer::Read(_, mut bytes, tag)) = self.drop_transfer(serial) else {
                        unreachable!();
                    };

                    let result = if bytes.0.len() > self.limit {
                        Err(io::Error::other("Data transfer is too large"))
                    } else {
                        result.map(|_| std::mem::take(&mut bytes.0))
                    };

                    return Ok(Some((tag, result)));
                }
                Transfer::Write(file, bytes, offset) => {
                    match file.write(&bytes[*offset..]) {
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

        Ok(None)
    }
}

#[cfg(test)]
mod tests {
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
    fn read_buffer_is_presized_so_it_never_regrows() {
        let mut transfers = Transfers::<u32>::new(4096).unwrap();
        let writer = transfers.receive(1).unwrap();

        File::from(writer).write_all(b"secret").unwrap();

        let (_, bytes) = loop {
            if let Some(done) = transfers.ready().unwrap() {
                break done;
            }
        };

        let bytes = bytes.unwrap();

        assert_eq!(bytes, b"secret");
        assert_eq!(bytes.capacity(), 4097);
    }
}
