//! Event-driven removable-drive flashing over UDisks2.

mod targets;
mod worker;

use std::{
    io,
    os::fd::AsFd,
    path::PathBuf,
    sync::{Arc, mpsc},
};

use stilra_disk_image::Cancel;
use stilra_sys::eventfd::EventFd;

pub use stilra_disk_image::{Progress, discover_decoder, supported};
pub use targets::Target;

/// Updates delivered on the supplied wake descriptor.
/// ```text
/// let size = stilra_udisks::flash::Update::ImageReady(1024);
/// assert!(matches!(size, stilra_udisks::flash::Update::ImageReady(_)));
/// ```
pub enum Update {
    ImageReady(u64),
    Targets(Vec<Target>),
    Progress(Progress),
    Done,
    Ejected,
    Failed(String),
    Cancelled,
}

enum Request {
    Flash(Target),
    Eject(Target),
    Prepared(io::Result<stilra_disk_image::Image>),
    Written(io::Result<()>),
}

struct Sender<T> {
    queue: mpsc::Sender<T>,
    wake: Arc<EventFd>,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            queue: self.queue.clone(),
            wake: self.wake.clone(),
        }
    }
}

impl<T> Sender<T> {
    fn send(&self, value: T) {
        if self.queue.send(value).is_ok() {
            let _ = self.wake.signal(1);
        }
    }
}

/// One dialog's connection and image, with at most one flash in progress.
/// ```no_run
/// use stilra_udisks::flash::Session;
/// let wake = std::sync::Arc::new(stilra_sys::eventfd::EventFd::new(0, false)?);
/// let session = Session::start("disk.iso".into(), wake.clone())?;
/// // On wake readiness, clear wake and apply session.updates().
/// session.cancel();
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Session {
    commands: Sender<Request>,
    updates: mpsc::Receiver<Update>,
    cancel: Cancel,
    shutdown: Arc<EventFd>,
}

impl Session {
    pub fn start(image: PathBuf, wake: Arc<EventFd>) -> io::Result<Self> {
        let commands_wake = Arc::new(EventFd::new(0, false)?);
        let shutdown = Arc::new(EventFd::new(0, false)?);
        let cancel = Cancel::new()?;
        let (commands, requests) = mpsc::channel();
        let (events, updates) = mpsc::channel();
        let sender = Sender {
            queue: commands,
            wake: commands_wake.clone(),
        };

        let worker_sender = sender.clone();
        let worker_shutdown = shutdown.clone();
        let worker_cancel = cancel.clone();

        std::thread::Builder::new()
            .name("flash-service".into())
            .spawn(move || {
                let updates = Sender {
                    queue: events,
                    wake,
                };

                let result = worker::run(
                    image,
                    &worker_cancel,
                    worker_shutdown.as_fd(),
                    worker_sender,
                    requests,
                    &updates,
                );

                if let Err(error) = result {
                    updates.send(Update::Failed(error.to_string()));
                }
            })?;

        Ok(Self {
            commands: sender,
            updates,
            cancel,
            shutdown,
        })
    }

    pub fn updates(&self) -> impl Iterator<Item = Update> + '_ {
        self.updates.try_iter()
    }

    pub fn flash(&self, target: Target) {
        self.commands.send(Request::Flash(target));
    }

    pub fn eject(&self, target: Target) {
        self.commands.send(Request::Eject(target));
    }

    pub fn cancel(&self) {
        self.cancel.request();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel();
        let _ = self.shutdown.signal(1);
    }
}
