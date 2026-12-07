//! Encodes and writes screenshots on a worker thread, so the portal loop
//! keeps serving the bus, wm and PipeWire meanwhile.
use super::save;
use stilra_app::profiling::{milestone, stage};
use stilra_image::Image;
use stilra_wlclient::clipboard;

use std::{
    io,
    os::fd::BorrowedFd,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use stilra_sys::eventfd::EventFd;

/// A finished write for the job with `key`.
pub(super) struct Finished {
    pub(super) key: u64,
    pub(super) result: io::Result<PathBuf>,
}

pub(super) struct Saver {
    wake: EventFd,
    sender: Sender<Finished>,
    receiver: Receiver<Finished>,
}

impl Saver {
    pub(super) fn new() -> io::Result<Self> {
        let (sender, receiver) = channel();

        Ok(Self {
            wake: EventFd::new(0, false)?,
            sender,
            receiver,
        })
    }

    /// Readable when a [`Finished`] is waiting.
    pub(super) fn fd(&self) -> BorrowedFd<'_> {
        use std::os::fd::AsFd;

        self.wake.as_fd()
    }

    /// Starts encoding `image` into the screenshots folder; with `copy`, the PNG then also
    /// becomes the clipboard selection until another client replaces it.
    pub(super) fn start(&self, key: u64, image: Image, copy: bool) -> io::Result<()> {
        let sender = self.sender.clone();
        let wake = self.wake.try_clone()?;
        milestone("service:screenshot-queued", [key, 0, 0]);

        thread::Builder::new()
            .name("screenshot".into())
            .spawn(move || {
                let (result, png) = match stage("service:screenshot-encode", [key, 0, 0], || {
                    save::encode(&image)
                }) {
                    Ok(bytes) => {
                        let written = stage("service:screenshot-write", [key, 0, 0], || {
                            save::folder().and_then(|folder| save::write(&bytes, &folder))
                        });

                        (written, Some(bytes))
                    }
                    Err(error) => (Err(error), None),
                };

                drop(image);

                if sender.send(Finished { key, result }).is_ok() {
                    let _ = wake.signal(1);
                }

                // Blocks serving pastes until another client takes the clipboard.
                if let (true, Some(bytes)) = (copy, png)
                    && let Err(error) = clipboard::copy("image/png", &bytes)
                {
                    stilra_log::warn!("app", "wm-portal: screenshot not copied: {error}");
                }
            })
            .map(drop)
    }

    /// Moves every finished write into `finished`.
    pub(super) fn take(&self, finished: &mut Vec<Finished>) {
        let _ = self.wake.read();

        finished.extend(self.receiver.try_iter());
    }
}
