use std::{collections::HashMap, io, os::fd::AsFd, os::unix::net::UnixStream};

use stilra_sys::event::Poll;
use stilra_x11::{Connection, Event, wm::Atoms};

use crate::XwmHost;

mod parts;
pub use parts::Parts;
mod transfer;
use transfer::{Step, Transfer, pending_write};

pub const FIRST: u64 = 1 << 63;
/// Text that fits into one X11 request.
pub const LIMIT: usize = 240 * 1024;
/// Longest text passed on in either direction.
pub const MAX_TEXT: usize = 8 * 1024 * 1024;
/// Live transfers allowed per direction, so a stuck owner cannot exhaust descriptors.
const MAX_PER_DIRECTION: usize = 16;
/// Time a transfer may stay unfinished; expired ones are reaped on the next sync.
const DEADLINE_NS: u64 = 10_000_000_000;

#[derive(Default)]
pub struct Selection {
    transfers: HashMap<u64, (u64, Transfer)>,
    next: u32,
    pub timestamp: u32,
    pub remote: u32,
    pub parts: Parts,
    incr: u32,
}

impl Selection {
    fn token(&mut self) -> u64 {
        self.next = self.next.wrapping_add(1);
        FIRST + u64::from(self.next)
    }

    /// Releases expired transfers and refuses their original X requests once.
    pub fn expire(&mut self, conn: &mut Connection, poll: &Poll, now: u64) -> io::Result<()> {
        self.parts.expire(now);
        let mut refused = Vec::new();

        self.transfers.retain(|_, (started, transfer)| {
            if now.saturating_sub(*started) < DEADLINE_NS {
                return true;
            }

            if let Transfer::Receive { request, .. } = transfer {
                refused.push(*request);
            }

            let _ = poll.unwatch(transfer.as_fd());
            false
        });

        for request in refused {
            if let Event::SelectionRequest {
                requestor,
                selection,
                target,
                time,
                ..
            } = request
            {
                conn.selection_notify(requestor, selection, target, 0, time)?;
            }
        }

        Ok(())
    }

    /// Cancels in-flight transfers that are no longer permitted (all transfers
    /// while locked, and native->X11 receives whenever X11 clipboard access is
    /// disallowed), sending a refusal `SelectionNotify` for each cancelled receive.
    pub fn prune_disallowed(
        &mut self,
        conn: &mut Connection,
        poll: &Poll,
        allowed_receive: bool,
        locked: bool,
    ) -> io::Result<()> {
        if !locked && allowed_receive {
            return Ok(());
        }
        if locked {
            self.parts.clear();
        }
        let mut refused = Vec::new();
        self.transfers.retain(|_, (_, transfer)| {
            let keep = !locked && !matches!(transfer, Transfer::Receive { .. });
            if !keep {
                if let Transfer::Receive { request, .. } = transfer {
                    refused.push(*request);
                }
                let _ = poll.unwatch(transfer.as_fd());
            }
            keep
        });
        for request in refused {
            if let Event::SelectionRequest {
                requestor,
                selection,
                target,
                time,
                ..
            } = request
            {
                conn.selection_notify(requestor, selection, target, 0, time)?;
            }
        }
        Ok(())
    }

    /// Removes watches before their descriptors close, even if a peer kept a duplicate.
    pub fn clear(&mut self, poll: &Poll) {
        self.parts.clear();
        for (_, (_, transfer)) in self.transfers.drain() {
            let _ = poll.unwatch(transfer.as_fd());
        }
    }

    fn count(&self, receive: bool) -> usize {
        let parts = if receive { self.parts.sending() } else { 0 };

        parts
            + self
                .transfers
                .values()
                .filter(|(_, t)| matches!(t, Transfer::Receive { .. }) == receive)
                .count()
    }

    pub fn writes(&mut self, host: &mut impl XwmHost, poll: &Poll) {
        if host.locked() {
            let _ = host.clipboard_writes();
            return;
        }
        for (mut file, text) in host.clipboard_writes() {
            if self.count(false) >= MAX_PER_DIRECTION
                || stilra_sys::inherit::nonblocking(&file).is_err()
            {
                continue;
            }

            let mut offset = 0;

            if pending_write(&mut file, &text, &mut offset).unwrap_or(false) {
                let t = self.token();

                if poll.watch(file.as_fd(), t).is_err() {
                    continue;
                }

                if poll.interest(file.as_fd(), t, false, true).is_err() {
                    let _ = poll.unwatch(file.as_fd());
                    continue;
                }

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
        self.incr = atoms.incr;

        self.expire(conn, poll, stilra_sys::time::monotonic_ns())?;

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
                if !host.send_native_text(out.into()) {
                    let _ = poll.unwatch(socket.as_fd());
                    conn.selection_notify(requestor, selection, target, 0, time)?;
                    return Ok(());
                }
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

    pub fn service(
        &mut self,
        conn: &mut Connection,
        poll: &Poll,
        token: u64,
        allowed_receive: bool,
        locked: bool,
    ) -> io::Result<()> {
        let Some((started, mut transfer)) = self.transfers.remove(&token) else {
            return Ok(());
        };

        if locked || (matches!(transfer, Transfer::Receive { .. }) && !allowed_receive) {
            let _ = poll.unwatch(transfer.as_fd());
            return transfer.refuse_request(conn);
        }

        let step = transfer.service(conn);

        if matches!(step, Ok(Step::Wait)) {
            self.transfers.insert(token, (started, transfer));
            return Ok(());
        }

        let _ = poll.unwatch(transfer.as_fd());

        if let Step::Parts {
            selection,
            time,
            place,
            text,
        } = step?
        {
            let (requestor, mut property, target) = place;

            if parts::reserved(conn, requestor) {
                property = 0;
            } else {
                let now = stilra_sys::time::monotonic_ns();
                self.parts.send(conn, self.incr, place, text, now)?;
            }

            conn.selection_notify(requestor, selection, target, property, time)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
