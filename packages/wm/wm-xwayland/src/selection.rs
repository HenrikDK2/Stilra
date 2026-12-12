use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::Arc,
};

use stilra_sys::event::Poll;
use stilra_x11::{Connection, Event, wm::Atoms};

use crate::XwmHost;

pub const FIRST: u64 = 1 << 63;
pub const LIMIT: usize = 240 * 1024;
/// Live transfers allowed per direction, so a stuck owner cannot exhaust descriptors.
const MAX_PER_DIRECTION: usize = 16;
/// Time a transfer may stay unfinished; expired ones are reaped on the next request.
const DEADLINE_NS: u64 = 10_000_000_000;

#[derive(Default)]
pub struct Selection {
    transfers: HashMap<u64, (u64, Transfer)>,
    next: u32,
    pub timestamp: u32,
    pub remote: u32,
}

enum Transfer {
    Send {
        file: File,
        text: Arc<[u8]>,
        offset: usize,
    },
    Receive {
        socket: UnixStream,
        request: Event,
        bytes: Vec<u8>,
    },
}

impl Selection {
    fn token(&mut self) -> u64 {
        self.next = self.next.wrapping_add(1);
        FIRST + u64::from(self.next)
    }

    /// Drops transfers past their deadline and returns the requests of expired
    /// receives, which the caller answers with a refusal.
    fn expire(&mut self, now: u64) -> Vec<Event> {
        let mut refused = Vec::new();

        self.transfers.retain(|_, (started, transfer)| {
            if now.saturating_sub(*started) < DEADLINE_NS {
                return true;
            }

            if let Transfer::Receive { request, .. } = transfer {
                refused.push(*request);
            }

            false
        });

        refused
    }

    fn count(&self, receive: bool) -> usize {
        self.transfers
            .values()
            .filter(|(_, t)| matches!(t, Transfer::Receive { .. }) == receive)
            .count()
    }

    pub fn writes(&mut self, host: &mut impl XwmHost, poll: &Poll) {
        self.expire(stilra_sys::time::monotonic_ns());

        for (mut file, text) in host.clipboard_writes() {
            if self.count(false) >= MAX_PER_DIRECTION
                || stilra_sys::inherit::nonblocking(&file).is_err()
            {
                continue;
            }

            let mut offset = 0;

            if pending_write(&mut file, &text, &mut offset).unwrap_or(false) {
                let t = self.token();

                if poll.watch(file.as_fd(), t).is_ok()
                    && poll.interest(file.as_fd(), t, false, true).is_ok()
                {
                    self.transfers.insert(
                        t,
                        (
                            stilra_sys::time::monotonic_ns(),
                            Transfer::Send { file, text, offset },
                        ),
                    );
                }
            }
        }
    }

    pub fn request(
        &mut self,
        conn: &mut Connection,
        atoms: &Atoms,
        event: Event,
        host: &mut impl XwmHost,
        poll: &Poll,
    ) -> io::Result<()> {
        let Event::SelectionRequest {
            requestor,
            selection,
            target,
            property,
            time,
            ..
        } = event
        else {
            return Ok(());
        };
        let property = if property == 0 { target } else { property };
        let mut accepted = 0;

        for expired in self.expire(stilra_sys::time::monotonic_ns()) {
            if let Event::SelectionRequest {
                requestor,
                selection,
                target,
                time,
                ..
            } = expired
            {
                conn.selection_notify(requestor, selection, target, 0, time)?;
            }
        }

        if self.count(true) >= MAX_PER_DIRECTION {
            conn.selection_notify(requestor, selection, target, 0, time)?;
            return Ok(());
        }

        if host.x_clipboard_allowed() && host.has_native_text() {
            if target == atoms.targets {
                let mut bytes = [0; 8];
                bytes[..4].copy_from_slice(&atoms.targets.to_le_bytes());
                bytes[4..].copy_from_slice(&atoms.utf8.to_le_bytes());
                conn.change_property(requestor, property, 4, 32, &bytes)?;
                accepted = property;
            } else if target == atoms.utf8 {
                let (socket, out) = UnixStream::pair()?;
                socket.set_nonblocking(true)?;
                let token = self.token();
                poll.watch(socket.as_fd(), token)?;
                host.send_native_text(out.as_fd());
                self.transfers.insert(
                    token,
                    (
                        stilra_sys::time::monotonic_ns(),
                        Transfer::Receive {
                            socket,
                            request: event,
                            bytes: Vec::new(),
                        },
                    ),
                );
                return Ok(());
            }
        }

        conn.selection_notify(requestor, selection, target, accepted, time)?;
        Ok(())
    }

    pub fn service(&mut self, conn: &mut Connection, token: u64) -> io::Result<()> {
        let Some((_, transfer)) = self.transfers.get_mut(&token) else {
            return Ok(());
        };

        match transfer {
            Transfer::Send { file, text, offset } => {
                if pending_write(file, text, offset).unwrap_or(false) {
                    return Ok(());
                }
            }
            Transfer::Receive {
                socket,
                request:
                    Event::SelectionRequest {
                        requestor,
                        selection,
                        target,
                        property,
                        time,
                        ..
                    },
                bytes,
            } => {
                let mut buf = [0; 8192];

                let ok = loop {
                    match socket.read(&mut buf) {
                        Ok(0) => break true,
                        Ok(n) if bytes.len() + n <= LIMIT => bytes.extend_from_slice(&buf[..n]),
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                        _ => break false,
                    }
                };

                let prop = if *property == 0 { *target } else { *property };

                if ok {
                    conn.change_property(*requestor, prop, *target, 8, bytes)?;
                }

                conn.selection_notify(
                    *requestor,
                    *selection,
                    *target,
                    if ok { prop } else { 0 },
                    *time,
                )?;
            }
            Transfer::Receive { .. } => unreachable!(),
        }

        self.transfers.remove(&token);

        Ok(())
    }
}

fn pending_write(file: &mut File, text: &[u8], offset: &mut usize) -> io::Result<bool> {
    while *offset < text.len() {
        match file.write(&text[*offset..]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => *offset += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(true),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(started: u64) -> (u64, Transfer) {
        let file = File::open("/dev/null").unwrap();
        let text: Arc<[u8]> = Arc::from(&b"x"[..]);

        (
            started,
            Transfer::Send {
                file,
                text,
                offset: 0,
            },
        )
    }

    #[test]
    fn stuck_transfers_expire_and_are_counted_per_direction() {
        let mut selection = Selection::default();
        selection.transfers.insert(1, send(0));
        selection.transfers.insert(2, send(DEADLINE_NS));

        assert_eq!(selection.count(false), 2);
        assert_eq!(selection.count(true), 0);

        selection.expire(DEADLINE_NS + 1);
        assert_eq!(selection.transfers.len(), 1);
    }
}
