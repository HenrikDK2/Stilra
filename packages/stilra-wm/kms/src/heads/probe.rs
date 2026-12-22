//! Asks the monitors for their modes and EDID on a thread of its own.
//!
//! While a session holds the display the kernel only announces that something changed: a
//! new monitor counts as disconnected until it is probed. A slow monitor or dock answers
//! after hundreds of milliseconds, which the running monitors must not notice.

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_sys::eventfd::EventFd;
use stilra_sys_display::drm::Card;

/// Readable once a probe is over.
pub struct Probe(EventFd);

impl Probe {
    pub fn new() -> io::Result<Self> {
        EventFd::new(0, false).map(Self)
    }

    /// Probes every connector of `card`. One probe at a time: wait for [`Self::finished`].
    pub fn start(&self, card: &Card) -> io::Result<()> {
        let card = card.clone();
        let done = self.0.try_clone()?;

        std::thread::Builder::new()
            .name("monitor-probe".into())
            .spawn(move || {
                if let Err(error) = probe(&card) {
                    stilra_log::warn!("kms", "monitor probe: {error}");
                }

                if let Err(error) = done.signal(1) {
                    stilra_log::warn!("kms", "monitor probe signal: {error}");
                }
            })
            .map(drop)
    }

    /// Whether a probe ended since the last call.
    pub fn finished(&self) -> io::Result<bool> {
        Ok(self.0.read()?.is_some())
    }
}

impl AsFd for Probe {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn probe(card: &Card) -> io::Result<()> {
    for id in card.resources()?.connectors {
        match card.probe_connector(id) {
            // A dock can take its connectors away while they are probed.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => result?,
        }
    }

    Ok(())
}
