use crate::State;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::Arc,
};

use stilra_sys::event::Poll;
use stilra_x11::{Connection, Event, wm::Atoms};

pub const FIRST: u64 = 1 << 63;
pub const LIMIT: usize = 240 * 1024;
#[derive(Default)]
pub struct Selection {
    transfers: HashMap<u64, Transfer>,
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

    pub fn writes(&mut self, s: &mut State, poll: &Poll) {
        for (mut file, text) in s.clipboard.writes.drain(..) {
            if stilra_sys::inherit::nonblocking(&file).is_err() {
                continue;
            }

            let mut offset = 0;

            if pending_write(&mut file, &text, &mut offset).unwrap_or(false) {
                let t = self.token();

                if poll.watch(file.as_fd(), t).is_ok()
                    && poll.interest(file.as_fd(), t, false, true).is_ok()
                {
                    self.transfers
                        .insert(t, Transfer::Send { file, text, offset });
                }
            }
        }
    }

    pub fn request(
        &mut self,
        c: &mut Connection,
        a: &Atoms,
        event: Event,
        s: &State,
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

        if let Some((source, mime)) = s.clipboard.native_text() {
            if target == a.targets {
                let mut bytes = [0; 8];
                bytes[..4].copy_from_slice(&a.targets.to_le_bytes());
                bytes[4..].copy_from_slice(&a.utf8.to_le_bytes());
                c.change_property(requestor, property, 4, 32, &bytes)?;
                accepted = property;
            } else if target == a.utf8 {
                let (socket, out) = UnixStream::pair()?;
                socket.set_nonblocking(true)?;
                let token = self.token();
                poll.watch(socket.as_fd(), token)?;
                source.send(mime, out.as_fd());
                self.transfers.insert(
                    token,
                    Transfer::Receive {
                        socket,
                        request: event,
                        bytes: Vec::new(),
                    },
                );
                return Ok(());
            }
        }

        c.selection_notify(requestor, selection, target, accepted, time)?;
        Ok(())
    }

    pub fn service(&mut self, c: &mut Connection, token: u64) -> io::Result<()> {
        let Some(transfer) = self.transfers.get_mut(&token) else {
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
                    c.change_property(*requestor, prop, *target, 8, bytes)?;
                }

                c.selection_notify(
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
