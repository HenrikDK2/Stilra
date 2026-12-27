//! Inspection and worker controls for the SHM fixture.

use super::*;

impl<C: CopyPool> ShmCopies<C> {
    /// A worker whose jobs go through `work`, which holds them up before it calls [`run`].
    pub fn work_with(&mut self, name: &'static str, work: fn(Job<C>) -> Done) {
        self.worker = Some(Background::with_jobs(name, work).expect("copy worker"));
    }

    /// Waits until the worker reports and collects what it finished.
    pub fn wait(&mut self, canvas: Option<&mut C>) {
        let worker = self.worker.as_ref().expect("a copy started");
        let timeout = std::time::Duration::from_secs(5);
        assert!(stilra_sys::event::wait_readable(worker.as_fd(), timeout).expect("poll"));
        self.collect(canvas);
    }

    /// Staging and image bytes all copies hold.
    pub fn staging_bytes(&self) -> usize {
        self.bytes()
    }

    /// Whether the worker could not read the pixels of `ticket`'s copy.
    pub fn failed(&self, ticket: &Ticket) -> bool {
        let mut records = self.records.iter();
        records.any(|r| r.id == ticket.id && r.result == Some(false))
    }

    /// Copies that were not taken or swept.
    pub fn held(&self) -> usize {
        self.records.len()
    }
}
