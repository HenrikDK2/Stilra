//! Nonblocking I/O for one clipboard transfer; Selection owns its poll registration.
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    sync::Arc,
};

use stilra_x11::{Connection, Event};

pub(super) enum Transfer {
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

/// What follows one service of a transfer.
pub(super) enum Step {
    Wait,
    Done,
    /// The text is complete and too long for one property.
    Parts {
        selection: u32,
        time: u32,
        /// Requestor, property and target.
        place: (u32, u32, u32),
        text: Vec<u8>,
    },
}

impl AsFd for Transfer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Self::Send { file, .. } => file.as_fd(),
            Self::Receive { socket, .. } => socket.as_fd(),
        }
    }
}

impl Transfer {
    /// Sends a refusal `SelectionNotify` (property = 0) for a cancelled Receive transfer.
    pub(super) fn refuse_request(&self, conn: &mut Connection) -> io::Result<()> {
        if let Self::Receive {
            request:
                Event::SelectionRequest {
                    requestor,
                    selection,
                    target,
                    time,
                    ..
                },
            ..
        } = self
        {
            conn.selection_notify(*requestor, *selection, *target, 0, *time)?;
        }
        Ok(())
    }

    /// Advances a ready transfer.
    pub(super) fn service(&mut self, conn: &mut Connection) -> io::Result<Step> {
        match self {
            Self::Send { file, text, offset } => {
                Ok(if pending_write(file, text, offset).unwrap_or(false) {
                    Step::Wait
                } else {
                    Step::Done
                })
            }
            Self::Receive {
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
                        Ok(n) if bytes.len() + n <= super::MAX_TEXT => {
                            bytes.extend_from_slice(&buf[..n]);
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Step::Wait),
                        _ => break false,
                    }
                };
                let prop = if *property == 0 { *target } else { *property };

                if ok && bytes.len() > super::LIMIT {
                    return Ok(Step::Parts {
                        selection: *selection,
                        time: *time,
                        place: (*requestor, prop, *target),
                        text: std::mem::take(bytes),
                    });
                }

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
                Ok(Step::Done)
            }
            Self::Receive { .. } => unreachable!(),
        }
    }
}

pub(super) fn pending_write(file: &mut File, text: &[u8], offset: &mut usize) -> io::Result<bool> {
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
