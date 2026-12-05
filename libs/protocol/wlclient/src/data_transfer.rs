//! Read and write Wayland selection descriptors on the client event loop.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use stilra_sys::{event::Poll, inherit::nonblocking};

enum Transfer<T> {
    Read(File, Vec<u8>, T),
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
    pending: HashMap<u64, Transfer<T>>,
    serial: u64,
    limit: usize,
}

impl<T> Transfers<T> {
    pub fn new(limit: usize) -> io::Result<Self> {
        Ok(Self {
            poll: Arc::new(Poll::new()?),
            pending: HashMap::new(),
            serial: 0,
            limit,
        })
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
        self.pending
            .insert(serial, Transfer::Read(reader, Vec::new(), tag));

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
        self.pending
            .insert(serial, Transfer::Write(file, data, offset));

        Ok(())
    }

    fn next_serial(&mut self) -> io::Result<u64> {
        if self.pending.len() >= 32 {
            return Err(io::Error::other("Too many data transfers"));
        }

        self.serial = self.serial.wrapping_add(1);

        Ok(self.serial)
    }

    /// Return the next completed read. A closed descriptor releases its subscription.
    pub fn ready(&mut self) -> io::Result<Option<(T, io::Result<Vec<u8>>)>> {
        while let Some(serial) = self.poll.try_wait()? {
            let Some(transfer) = self.pending.get_mut(&serial) else {
                continue;
            };

            match transfer {
                Transfer::Read(file, bytes, _) => {
                    let remaining = self.limit.saturating_sub(bytes.len()) + 1;
                    let result = file.take(remaining as u64).read_to_end(bytes);

                    if bytes.len() <= self.limit
                        && result
                            .as_ref()
                            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
                    {
                        continue;
                    }

                    self.poll.unwatch(file.as_fd())?;
                    let Some(Transfer::Read(_, bytes, tag)) = self.pending.remove(&serial) else {
                        unreachable!();
                    };

                    let result = if bytes.len() > self.limit {
                        Err(io::Error::other("Data transfer is too large"))
                    } else {
                        result.map(|_| bytes)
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

                    self.poll.unwatch(file.as_fd())?;
                    self.pending.remove(&serial);
                }
            }
        }

        Ok(None)
    }
}
