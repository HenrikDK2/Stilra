//! Hands wanted tiles to the lanes, one request per free decoder slot.

use std::sync::atomic::Ordering;

use files_ops::{lanes::Priority, loader::Task, thumb::Request};

use files_app_state::{App, Host};

use super::{Flush, Job, Local, TILE_TOKEN};

pub(super) trait SubmitThumbnailsImpl {
    fn submit_thumbnails(&mut self, now: u64, limits: files_ops::thumb::Limits);
}

impl<D: Host> SubmitThumbnailsImpl for App<D> {
    fn submit_thumbnails(&mut self, now: u64, limits: files_ops::thumb::Limits) {
        let slots = self.lanes.tile_slots();
        let limit = slots.max(1);

        loop {
            let thumbs = &mut self.thumbnails;

            if thumbs.pending.len() >= limit || thumbs.flush == Flush::Queued {
                return;
            }

            if !matches!(thumbs.jobs.front(), Some((_, Priority::Visible)))
                && let Some(start) = thumbs.fill_start
            {
                // Prefetch waits for the visible tiles still decoding.
                if !thumbs.pending.is_empty()
                    || self.window.awaiting_frame
                    || !self.damage.is_empty()
                {
                    return;
                }

                thumbs.fill_start = None;
                self.trace.emit(format_args!(
                    "files-thumbnails-filled ns={}",
                    now.saturating_sub(start)
                ));
            }

            let Some(&(id, priority)) = thumbs.jobs.front() else {
                self.flush_thumbnails();
                return;
            };

            let directory = self.navigation.history.path();
            let Some(path) = self.list.entries.path(directory, id) else {
                thumbs.replan();
                return;
            };

            let slot = (0..limit)
                .find(|slot| thumbs.pending.iter().all(|job| job.slot != *slot))
                .unwrap_or(0);
            let device = self.mounts.device(&path);
            let generation = thumbs.generation.load(Ordering::Relaxed);
            let (token, active_generation) = thumbs.slots.issue(slot);
            let request = Request {
                slot,
                path,
                size: thumbs.size,
                limits,
                policy_revision: thumbs.revision,
                generation: token,
                active_generation,
            };
            let queued = if slots > 0 {
                self.lanes.tile(request)
            } else {
                self.lanes
                    .load(TILE_TOKEN, device, priority, Task::Thumbnail(request))
            };

            if !queued {
                return;
            }

            thumbs.jobs.pop_front();
            thumbs.pending.push(Job {
                id,
                generation,
                slot,
            });
            thumbs.flush = Flush::Dirty;
        }
    }
}
