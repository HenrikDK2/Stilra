use std::{
    io,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use stilra_sys_proc::process_output::ProcessOutput;

/// Worker counters read by the progress sheet while it is visible.
#[derive(Default)]
pub struct Progress {
    pub total: AtomicUsize,
    pub completed: AtomicUsize,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
    pub archive_total: AtomicU64,
    pub archive_files: AtomicUsize,
    pub archive_done: AtomicUsize,
    pub archive_eta: AtomicU64,
    pub archive_skipped: Mutex<Vec<PathBuf>>,
    pub(crate) child: ProcessOutput,
}

impl Progress {
    pub(crate) fn checkpoint(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
        } else {
            Ok(())
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.child.cancel();
    }

    /// Stop external helpers when the UI's orderly close interval expires.
    pub fn force_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.child.force_cancel();
    }
}
