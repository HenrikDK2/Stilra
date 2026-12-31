//! Asks the monitors for their modes and EDID on a thread of its own.
//!
//! While a session holds the display the kernel only announces that something changed: a
//! new monitor counts as disconnected until it is probed. A slow monitor or dock answers
//! after hundreds of milliseconds, which the running monitors must not notice.
//!
//! A probe that hangs in the driver holds the kernel's lock on connectors. Frames of the
//! running monitors and input do not need it; turning a monitor on does.

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_sys::eventfd::EventFd;
use stilra_sys_display::drm::Card;

/// One probe at a time; readable once it is over.
pub struct Probe {
    over: EventFd,
    running: bool,
    /// Something happened since the running probe started.
    stale: bool,
}

#[cfg(test)]
mod tests;

impl Probe {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            over: EventFd::new(0, false)?,
            running: false,
            stale: false,
        })
    }

    pub fn running(&self) -> bool {
        self.running
    }

    /// Whether the probe that ended was asked for again while it ran: it can have missed what
    /// the last call was about.
    pub fn stale(&self) -> bool {
        self.stale
    }

    /// Probes every connector of `card`. While a probe runs that only makes it stale.
    /// Nothing waits for the thread, not even the end of the session.
    pub fn start(&mut self, card: &Card) -> io::Result<()> {
        let card = card.clone();

        self.run(move || {
            if let Err(error) = probe(&card) {
                stilra_log::warn!("kms", "monitor probe: {error}");
            }
        })
    }

    fn run(&mut self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.stale = self.running;

        if self.running {
            return Ok(());
        }

        let over = self.over.try_clone()?;

        std::thread::Builder::new()
            .name("monitor-probe".into())
            .spawn(move || {
                work();

                if let Err(error) = over.signal(1) {
                    stilra_log::warn!("kms", "monitor probe signal: {error}");
                }
            })?;
        self.running = true;

        Ok(())
    }

    /// Whether the probe is over since the last call.
    pub fn finished(&mut self) -> io::Result<bool> {
        let finished = self.over.read()?.is_some();
        self.running &= !finished;

        Ok(finished)
    }
}

impl AsFd for Probe {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.over.as_fd()
    }
}

fn probe(card: &Card) -> io::Result<()> {
    let _stall = stilra_log::StallGuard::start("kms", "monitor-probe", 2000);
    let mut outcome = Ok(());

    // One that fails says nothing about the others.
    for id in card.resources()?.connectors {
        match card.probe_connector(id) {
            // A dock can take its connectors away while they are probed.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => outcome = Err(error),
            Ok(_) => {}
        }
    }

    outcome
}
