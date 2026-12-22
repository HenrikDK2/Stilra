use std::{
    collections::HashMap,
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use stilra_sys::event::Poll;
use stilra_x11::{Connection, Event, wm::Atoms};

use crate::XwmHost;

mod parts;
pub use parts::Parts;
mod transfer;
use transfer::{Request, Step, Transfer, pending_write};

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

            refused.extend(transfer.request());
            let _ = poll.unwatch(transfer.as_fd());
            false
        });

        for request in refused {
            request.refuse(conn)?;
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
            let keep = !locked && transfer.request().is_none();
            if !keep {
                refused.extend(transfer.request());
                let _ = poll.unwatch(transfer.as_fd());
            }
            keep
        });
        for request in refused {
            request.refuse(conn)?;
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
                .filter(|(_, t)| t.request().is_some() == receive)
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
        let request = Request {
            requestor,
            selection,
            target,
            // Clients older than ICCCM name no property and look in the target's.
            property: if property == 0 { target } else { property },
            time,
        };
        self.incr = atoms.incr;

        self.expire(conn, poll, stilra_sys::time::monotonic_ns())?;

        if self.count(true) >= MAX_PER_DIRECTION
            || !host.x_clipboard_allowed()
            || !host.has_native_text()
        {
            return request.refuse(conn);
        }

        if target == atoms.targets {
            let mut bytes = [0; 8];
            bytes[..4].copy_from_slice(&atoms.targets.to_le_bytes());
            bytes[4..].copy_from_slice(&atoms.utf8.to_le_bytes());
            conn.change_property(requestor, request.property, 4, 32, &bytes)?;
            return request.accept(conn);
        }

        if target != atoms.utf8 {
            return request.refuse(conn);
        }

        self.answer(conn, request, poll, |out| host.send_native_text(out))
    }

    /// Answers `request` with the text that `send` writes; a failure, such as a lack of
    /// descriptors, costs only this request.
    fn answer(
        &mut self,
        conn: &mut Connection,
        request: Request,
        poll: &Poll,
        send: impl FnOnce(OwnedFd) -> bool,
    ) -> io::Result<()> {
        let started = self.receive(request, poll, send).unwrap_or_else(|error| {
            stilra_log::warn!("xwayland", "cannot pass the clipboard on: {error}");
            false
        });

        if started {
            Ok(())
        } else {
            request.refuse(conn)
        }
    }

    /// Starts reading what `send` writes; false when it has nothing to write.
    fn receive(
        &mut self,
        request: Request,
        poll: &Poll,
        send: impl FnOnce(OwnedFd) -> bool,
    ) -> io::Result<bool> {
        let (socket, out) = UnixStream::pair()?;
        socket.set_nonblocking(true)?;
        let token = self.token();
        poll.watch(socket.as_fd(), token)?;

        if !send(out.into()) {
            let _ = poll.unwatch(socket.as_fd());
            return Ok(false);
        }

        self.transfers.insert(
            token,
            (
                stilra_sys::time::monotonic_ns(),
                Transfer::Receive {
                    socket,
                    request,
                    bytes: Vec::new(),
                },
            ),
        );

        Ok(true)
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

        let request = transfer.request();

        if locked || (request.is_some() && !allowed_receive) {
            let _ = poll.unwatch(transfer.as_fd());
            return request.map_or(Ok(()), |request| request.refuse(conn));
        }

        let step = transfer.service(conn);

        if matches!(step, Ok(Step::Wait)) {
            self.transfers.insert(token, (started, transfer));
            return Ok(());
        }

        let _ = poll.unwatch(transfer.as_fd());

        if let Step::Parts { request, text } = step? {
            if parts::reserved(conn, request.requestor) {
                return request.refuse(conn);
            }

            let now = stilra_sys::time::monotonic_ns();
            let place = (request.requestor, request.property, request.target);
            self.parts.send(conn, self.incr, place, text, now)?;
            request.accept(conn)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
