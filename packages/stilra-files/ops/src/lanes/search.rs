use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::TrySendError,
    },
};

use files_core::{Kind, SearchRow};
use stilra_app_runtime::{Lane, WorkerPool};
use stilra_desktop_search::{
    path_search::{Activity, EntryKind, Match, Metadata, Query},
    search::{Scores, Usage},
};

use super::Reply;

mod arena;
mod cache;
mod desktop;
mod stream;

use cache::TreeCache;
use stream::RunParams;

pub struct SearchRequest {
    pub token: u64,
    pub root: PathBuf,
    pub query: String,
    pub hidden: bool,
    pub publish_first: bool,
    pub refresh: bool,
}

pub struct SearchUpdate {
    pub token: u64,
    pub rows: Vec<SearchRow>,
    pub scanning: bool,
    pub unreadable: usize,
}

#[derive(Default)]
struct Pending {
    token: AtomicU64,
    invalidate_cache: AtomicBool,
    request: Mutex<Option<SearchRequest>>,
    cache: Mutex<Option<TreeCache>>,
}

pub(super) struct SearchLane {
    pending: Arc<Pending>,
    wake: Lane<()>,
}

impl SearchLane {
    pub(super) fn new(workers: &WorkerPool<Reply>) -> io::Result<Self> {
        let pending = Arc::new(Pending::default());
        let next = pending.clone();
        let wake = workers.reporting_lane("files-search", 1, move |(), report| {
            let request = next
                .request
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            let reply = request.and_then(|request| {
                let token = request.token;
                let mut cache = next
                    .cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if next.invalidate_cache.swap(false, Ordering::AcqRel) {
                    *cache = None;
                }

                let update = request.run_with_cache(
                    &mut cache,
                    || next.token.load(Ordering::Acquire) != token,
                    |update| report(Reply::Search(Some(update))),
                );
                if next.invalidate_cache.swap(false, Ordering::AcqRel)
                    || cache.as_ref().is_some_and(|tree| tree.capped)
                {
                    *cache = None;
                }

                update
            });
            Reply::Search(reply)
        })?;
        Ok(Self { pending, wake })
    }

    pub(super) fn start(&self, request: SearchRequest) -> io::Result<()> {
        {
            let mut pending = self
                .pending
                .request
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.pending.token.store(request.token, Ordering::Release);
            *pending = Some(request);
        }

        // A queued wake will pick up the replacement. No obsolete requests wait behind it.
        match self.wake.submit(()) {
            Ok(()) | Err(TrySendError::Full(())) => Ok(()),
            Err(TrySendError::Disconnected(())) => {
                self.cancel();
                Err(io::Error::other("Search worker disconnected"))
            }
        }
    }

    pub(super) fn cancel(&self) {
        self.pending.token.store(0, Ordering::Release);
        self.pending.invalidate_cache.store(true, Ordering::Release);
        self.pending
            .request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Ok(mut cache) = self.pending.cache.try_lock() {
            *cache = None;
        }
    }
}

impl Drop for SearchLane {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl SearchRequest {
    fn run_with_cache(
        self,
        cache: &mut Option<TreeCache>,
        cancelled: impl FnMut() -> bool,
        report: impl FnMut(SearchUpdate),
    ) -> Option<SearchUpdate> {
        let scores = Scores::load();
        self.run_with(
            cache,
            &|path| scores.get(Usage::Path(path)),
            &|dir| scores.used_in(dir),
            cancelled,
            report,
        )
    }

    fn run_with(
        self,
        cache: &mut Option<TreeCache>,
        activity: &dyn Fn(&Path) -> Activity,
        used_in: &dyn Fn(&Path) -> bool,
        mut cancelled: impl FnMut() -> bool,
        mut report: impl FnMut(SearchUpdate),
    ) -> Option<SearchUpdate> {
        let query = Query::new(&self.query);
        if query.is_empty() {
            return Some(SearchUpdate {
                token: self.token,
                rows: Vec::new(),
                scanning: false,
                unreadable: 0,
            });
        }

        let tree = if self.refresh
            || !cache
                .as_ref()
                .is_some_and(|tree| tree.matches_session(&self.root, self.hidden))
        {
            cache.insert(TreeCache::new(self.root.clone(), self.hidden))
        } else {
            cache.get_or_insert_with(|| TreeCache::new(self.root.clone(), self.hidden))
        };
        let params = RunParams {
            token: self.token,
            publish_first: self.publish_first,
            query: &query,
            activity,
            used_in,
        };
        tree.execute(&params, &mut cancelled, &mut report)
    }
}

pub(super) fn search_row(hit: Match, metadata: Option<&Metadata>) -> SearchRow {
    SearchRow {
        path: hit.path,
        kind: match hit.kind {
            EntryKind::Directory => Kind::Directory,
            EntryKind::File => Kind::File,
            EntryKind::Link => Kind::Link,
            EntryKind::Other => Kind::Other,
        },
        size: metadata.map(|data| data.size),
        modified: metadata.and_then(|data| data.modified),
    }
}

#[cfg(test)]
mod tests;
