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

use stilra_x11::Connection;

/// An X11 client's request for the clipboard.
#[derive(Clone, Copy)]
pub(super) struct Request {
    pub(super) requestor: u32,
    pub(super) selection: u32,
    pub(super) target: u32,
    /// Where the client wants the answer.
    pub(super) property: u32,
    pub(super) time: u32,
}

impl Request {
    /// Tells the client that the answer is in its property.
    pub(super) fn accept(&self, conn: &mut Connection) -> io::Result<()> {
        self.notify(conn, self.property)
    }

    pub(super) fn refuse(&self, conn: &mut Connection) -> io::Result<()> {
        self.notify(conn, 0)
    }

    fn notify(&self, conn: &mut Connection, property: u32) -> io::Result<()> {
        conn.selection_notify(
            self.requestor,
            self.selection,
            self.target,
            property,
            self.time,
        )?;
        Ok(())
    }
}

pub(super) enum Transfer {
    Send {
        file: File,
        text: Arc<[u8]>,
        offset: usize,
    },
    Receive {
        socket: UnixStream,
        request: Request,
        bytes: Vec<u8>,
    },
}

/// What follows one service of a transfer.
pub(super) enum Step {
    Wait,
    Done,
    /// The text is complete and too long for one property.
    Parts {
        request: Request,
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
    /// The request an X11 client waits on, if any.
    pub(super) fn request(&self) -> Option<Request> {
        match self {
            Self::Send { .. } => None,
            Self::Receive { request, .. } => Some(*request),
        }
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
                request,
                bytes,
            } => {
                let mut buf = [0; 8192];
                let whole = loop {
                    match socket.read(&mut buf) {
                        Ok(0) => break true,
                        Ok(n) if bytes.len() + n <= super::MAX_TEXT => {
                            bytes.extend_from_slice(&buf[..n]);
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Step::Wait),
                        _ => break false,
                    }
                };

                if !whole {
                    request.refuse(conn)?;
                } else if bytes.len() > super::LIMIT {
                    return Ok(Step::Parts {
                        request: *request,
                        text: std::mem::take(bytes),
                    });
                } else {
                    let Request {
                        requestor,
                        property,
                        target,
                        ..
                    } = *request;
                    conn.change_property(requestor, property, target, 8, bytes)?;
                    request.accept(conn)?;
                }

                Ok(Step::Done)
            }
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
