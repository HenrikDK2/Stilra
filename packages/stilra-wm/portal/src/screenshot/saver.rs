//! Encodes and writes screenshots on a worker thread, so the portal loop
//! keeps serving the bus, wm and PipeWire meanwhile.
use super::save;
use stilra_app::profiling::{milestone, stage};
use stilra_image::Image;
use stilra_os::PreparedWrite;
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
    result: io::Result<PreparedWrite>,
    clipboard: Option<Sender<()>>,
}

impl Finished {
    pub(super) fn publish(self) -> io::Result<PathBuf> {
        let path = self.result?.install_numbered()?;

        if let Some(clipboard) = self.clipboard {
            let _ = clipboard.send(());
        }

        Ok(path)
    }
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
                            save::folder().and_then(|folder| save::prepare(&bytes, &folder))
                        });

                        (written, Some(bytes))
                    }
                    Err(error) => (Err(error), None),
                };

                drop(image);

                let (clipboard, published) = channel();
                let finished = Finished {
                    key,
                    result,
                    clipboard: copy.then_some(clipboard),
                };

                if sender.send(finished).is_ok() {
                    let _ = wake.signal(1);
                }

                // Blocks serving pastes until another client takes the clipboard.
                if let (true, Some(bytes)) = (copy, png)
                    && published.recv().is_ok()
                    && let Err(error) = clipboard::offer_owned("image/png", bytes, || {})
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};
    use stilra_os::file_tree::Stage;

    #[test]
    fn abandoning_a_prepared_capture_discards_both_outputs() {
        let folder = Stage::with_prefix(Path::new("/tmp"), ".capture-").unwrap();
        let prepare = || {
            let (sender, receiver) = channel();
            let done = Finished {
                key: 1,
                result: save::prepare(b"fixture", folder.path()),
                clipboard: Some(sender),
            };

            (done, receiver)
        };

        let (cancelled, clipboard) = prepare();
        drop(cancelled);
        assert!(clipboard.recv().is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);

        let (accepted, clipboard) = prepare();
        let path = accepted.publish().unwrap();
        assert_eq!(fs::read(path).unwrap(), b"fixture");
        clipboard.recv().unwrap();
    }
}
