//! Which moves of a job share their flushes, and what a settled batch means for the job.

use std::{io, sync::atomic::Ordering};

use super::{
    Item, Job, Kind,
    direct::{Batch, Settled},
    undo::Change,
};

impl Job {
    /// Whether `item` waits for a shared flush: it joins the open batch, or it and the next
    /// move can start one. A lone file is cheaper to flush by itself.
    pub(super) fn batches(&mut self, item: &Item) -> bool {
        if self.batch.is_none() {
            if self.kind != Kind::Move || item.alone {
                return false;
            }
            let Some(destination) = item.destination.as_deref() else {
                return false;
            };
            if self.cache.is_either_virtual_fs(&item.source, destination) {
                return false;
            }

            self.batch = Batch::open(&item.source, destination).map(Box::new);
            let pair = self.joins(item)
                && self
                    .pending
                    .front()
                    .is_some_and(|next| self.joins(next) && next.destination != item.destination);
            if !pair {
                self.batch = None;
            }

            return pair;
        }

        self.joins(item)
    }

    /// Whether `item` may join the open batch.
    pub(super) fn joins(&self, item: &Item) -> bool {
        self.batch.as_ref().is_some_and(|batch| {
            !item.alone
                && !item.finishing_merge
                && !batch.is_full()
                && item
                    .destination
                    .as_deref()
                    .is_some_and(|destination| batch.accepts(&item.source, destination))
        })
    }

    /// Copies `item` into the open batch. An error leaves the batch as it was.
    pub(super) fn batch_move(&mut self, item: &Item) -> io::Result<()> {
        let (Some(batch), Some(destination)) = (&mut self.batch, &item.destination) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let bytes = &self.progress.bytes;
        let before = bytes.load(Ordering::Relaxed);
        let added = batch.add(&item.source, destination, &self.progress.cancel, &|count| {
            bytes.fetch_add(count, Ordering::Relaxed);
        });

        if added.is_err() {
            bytes.store(before, Ordering::Relaxed);
        }

        added
    }

    /// Settles the open batch. Files it could not publish go back to be moved one by one;
    /// those whose source is still there are returned with the reason.
    pub(super) fn settle_moves(&mut self) -> io::Result<Vec<(Item, io::Error)>> {
        let Some(batch) = self.batch.take() else {
            return Ok(Vec::new());
        };
        let Settled {
            moved,
            returned,
            failed,
        } = batch.settle(&self.progress.cancel)?;
        let item = |(source, destination)| Item {
            alone: true,
            ..Item::new(source, Some(destination))
        };

        self.complete(moved.len());
        self.changes
            .extend(moved.into_iter().map(|((source, destination), entry)| {
                Change::Move(source, destination, super::undo::Entry::from_moved(entry))
            }));

        for pair in returned.into_iter().rev() {
            // Its copy starts over, and so does its share of the progress.
            let copied = pair.0.symlink_metadata().map_or(0, |file| file.len());
            if self
                .progress
                .bytes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |bytes| {
                    Some(bytes.saturating_sub(copied))
                })
                .is_err()
            {
                stilra_log::debug!(
                    "files-ops",
                    "failed updating progress bytes on returned move"
                );
            }
            self.pending.push_front(item(pair));
        }

        Ok(failed
            .into_iter()
            .map(|(pair, error)| (item(pair), error))
            .collect())
    }

    pub(super) fn complete(&mut self, count: usize) {
        self.completed += count;
        self.progress
            .completed
            .store(self.completed, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
