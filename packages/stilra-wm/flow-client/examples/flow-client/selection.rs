//! Keep dispatching the connection that may also own the selection.
use super::*;
use std::{io, os::fd::OwnedFd};
use stilra_sys::event::Poll;
use stilra_wlclient::data_transfer::Transfers;
use wayland_client::EventQueue;

pub(super) enum Target {
    Clipboard,
    Primary,
    Uri(&'static str),
    Drop(wl_data_offer::WlDataOffer),
    Control(&'static str, String),
}

impl Target {
    fn finish(self, result: io::Result<Vec<u8>>) -> io::Result<String> {
        if let Self::Control(kind, mime) = self {
            let bytes = result?;
            let content = if mime.starts_with("text/") {
                String::from_utf8_lossy(&bytes).into_owned()
            } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "png".to_owned()
            } else {
                format!("{} bytes", bytes.len())
            };

            return Ok(format!("control {kind} {mime} {content}"));
        }

        let text = result.and_then(|bytes| {
            String::from_utf8(bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        });
        Ok(match self {
            Self::Clipboard => format!("pasted {}", text?),
            Self::Primary => format!("pasted primary {}", text?),
            Self::Uri(mime) => format!("{mime} {}", text?.lines().collect::<Vec<_>>().join(" ")),
            Self::Drop(offer) => {
                if text.is_ok() {
                    offer.finish();
                }

                offer.destroy();
                format!("uri dropped {}", text?.trim_end())
            }
            Self::Control(..) => unreachable!(),
        })
    }
}

pub(super) struct Exchange {
    transfers: Transfers<Target>,
    readers: usize,
}

impl Exchange {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            transfers: Transfers::new(16 << 20)?,
            readers: 0,
        })
    }

    pub(super) fn receive(&mut self, target: Target) -> io::Result<OwnedFd> {
        let writer = self.transfers.receive(target)?;
        self.readers += 1;
        Ok(writer)
    }

    pub(super) fn send(&mut self, fd: OwnedFd, data: &[u8]) -> io::Result<()> {
        self.transfers.send(fd, data.into())
    }

    fn drain(&mut self) -> io::Result<()> {
        while let Some((target, bytes)) = self.transfers.ready()? {
            self.readers -= 1;
            eprintln!("{}", target.finish(bytes)?);
        }

        Ok(())
    }
}

pub(super) fn drive<D: 'static>(
    queue: &mut EventQueue<D>,
    state: &mut D,
    exchange: impl Fn(&mut D) -> &mut Exchange,
    done: impl Fn(&D) -> bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let poll = Poll::new()?;
    poll.watch(queue.as_fd(), 0)?;
    poll.watch(exchange(state).transfers.readiness().as_fd(), 1)?;

    loop {
        queue.dispatch_pending(state)?;
        exchange(state).drain()?;
        queue.flush()?;
        if done(state) && exchange(state).readers == 0 {
            return Ok(());
        }

        if let Some(reader) = queue.prepare_read()
            && poll.wait()? == 0
        {
            reader.read()?;
        }
    }
}

impl Client {
    pub(super) fn drive_selection(
        &mut self,
        queue: &mut EventQueue<Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        drive(
            queue,
            self,
            |client| &mut client.transfers,
            |client| client.done,
        )
    }
}

#[cfg(test)]
mod tests;
