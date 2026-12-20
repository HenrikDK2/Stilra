//! Video frame requests. They run on their own capped lane, so a slow decoder never delays
//! image tiles. One request is in flight; a view change cancels it through its generation.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use files_core::EntryId;
use files_ops::thumb::{Request, Result};

use super::{App, Job};

#[derive(Default)]
pub(super) struct Video {
    pub jobs: VecDeque<EntryId>,
    pub pending: Option<Job>,
    pub retry: Option<u64>,
    generation: Arc<AtomicU64>,
}

impl Video {
    // Only remember the first deadline. Replanning reevaluates the wanted
    // set; no entry ID from a previous listing can survive here.
    pub fn defer(&mut self, deadline: u64) {
        self.retry = Some(self.retry.map_or(deadline, |old| old.min(deadline)));
    }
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

    pub fn current(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn running(&self, id: EntryId) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|job| job.id == id && job.generation == self.current())
    }
}

impl App {
    pub(super) fn queue_video(&mut self) {
        let limits = self.settings.grid.limits;
        let thumbs = &mut self.thumbnails;

        if thumbs.video.pending.is_some() {
            return;
        }

        let Some(&id) = thumbs.video.jobs.front() else {
            return;
        };

        let Some(name) = self.list.entries.name(id) else {
            thumbs.replan();
            return;
        };

        let generation = thumbs.video.current();
        let request = Request {
            slot: 0,
            path: self.navigation.history.path().join(name),
            size: thumbs.size,
            limits,
            policy_revision: thumbs.revision,
            generation,
            active_generation: thumbs.video.generation.clone(),
        };

        if self.lanes.video(request) {
            thumbs.video.jobs.pop_front();
            thumbs.video.pending = Some(Job {
                id,
                generation,
                slot: 0,
            });
            thumbs.flush = super::Flush::Dirty;
        }
    }

    pub fn video_reply(&mut self, result: Result) {
        let thumbs = &mut self.thumbnails;
        let Some(job) = thumbs.video.pending.take() else {
            return;
        };

        if job.generation == thumbs.video.current() {
            self.tile_ready(job.id, result);
        }
    }
}

#[test]
fn earliest_retry_expires_once_and_navigation_cancels_it() {
    let mut video = Video::default();
    video.defer(40);
    video.defer(12);
    video.defer(50);
    assert!(!video.due(11));
    assert!(video.due(12));
    assert!(!video.due(50));
    video.defer(60);
    video.clear();
    assert!(!video.due(65));
}
