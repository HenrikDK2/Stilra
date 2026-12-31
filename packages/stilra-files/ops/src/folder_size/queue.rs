//! Priority scheduling queues for [`super::FolderSizePool`].

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use super::{job::ScanJob, walk::DeferredDir};

pub(super) struct PooledJob {
    pub scan: ScanJob,
    pub stop: Arc<AtomicBool>,
}

pub(super) struct WorkItem {
    pub job: Arc<PooledJob>,
    pub dir: DeferredDir,
}

#[derive(Default)]
pub(super) struct Queues {
    /// Depth-0 newly submitted foreground root folders (always run first).
    pub tier0: VecDeque<WorkItem>,
    /// Subdirectories of tiny foreground folders (<= 8 discovered subdirs).
    pub tier1: VecDeque<WorkItem>,
    /// Subdirectories of medium foreground folders (<= 64 discovered subdirs).
    pub tier2: VecDeque<WorkItem>,
    /// Subdirectories of large foreground folders (> 64 discovered subdirs).
    pub tier3: VecDeque<WorkItem>,
    /// Low-priority idle lookahead pre-warming (only popped when all foreground tiers are empty).
    pub background: VecDeque<WorkItem>,
    pub shutdown: bool,
}

impl Queues {
    pub(super) fn pop(&mut self) -> Option<(WorkItem, bool)> {
        if let Some(item) = self.tier0.pop_front() {
            return Some((item, true));
        }

        if let Some(item) = self.tier1.pop_front() {
            return Some((item, true));
        }

        if let Some(item) = self.tier2.pop_front() {
            return Some((item, false));
        }

        if let Some(item) = self.tier3.pop_front() {
            return Some((item, false));
        }

        self.background.pop_front().map(|item| (item, false))
    }

    pub(super) fn push(&mut self, item: WorkItem) -> bool {
        if item.job.scan.is_background() {
            self.background.push_back(item);
            return false;
        }

        if item.dir.depth == 0 {
            self.tier0.push_back(item);
            return true;
        }

        let discovered = item.job.scan.discovered_dirs.load(Ordering::Relaxed);

        if discovered <= 8 {
            self.tier1.push_back(item);
            true
        } else if discovered <= 64 {
            self.tier2.push_back(item);
            false
        } else {
            self.tier3.push_back(item);
            false
        }
    }

    pub(super) fn clear_all(&mut self) {
        self.tier0.clear();
        self.tier1.clear();
        self.tier2.clear();
        self.tier3.clear();
        self.background.clear();
    }
}
