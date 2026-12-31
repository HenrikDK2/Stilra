//! Video frame request state. Runs on its own capped lane so a slow decoder never delays
//! image tiles. One request is in flight; a view change cancels it through its generation.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use files_core::EntryId;

use super::Job;

#[derive(Default)]
pub struct Video {
    pub jobs: VecDeque<EntryId>,
    pub pending: Option<Job>,
    pub retry: Option<u64>,
    pub generation: Arc<AtomicU64>,
}

impl Video {
    /// Only remember the first deadline. Replanning reevaluates the wanted
    /// set; no entry ID from a previous listing can survive here.
    #[inline]
    pub fn defer(&mut self, deadline: u64) {
        self.retry = Some(self.retry.map_or(deadline, |old| old.min(deadline)));
    }

    #[inline]
    pub fn due(&mut self, now: u64) -> bool {
        self.retry.take_if(|due| *due <= now).is_some()
    }

    /// Drop queued work and cancel the running request.
    pub fn clear(&mut self) {
        self.jobs.clear();
        self.retry = None;
        self.cancel();
    }

    pub fn cancel(&self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|job| job.generation == self.current())
        {
            self.generation.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn current(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn running(&self, id: EntryId) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|job| job.id == id && job.generation == self.current())
    }
}
