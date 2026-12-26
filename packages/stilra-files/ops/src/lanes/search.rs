use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::TrySendError,
    },
};

use files_core::{Kind, SearchRow};
use stilra_app_runtime::{Lane, WorkerPool};
use stilra_desktop_search::path_search::{
    self, EntryKind, Event, Match, Metadata, Normalization, Policy,
};

use super::Reply;

pub struct SearchRequest {
    pub token: u64,
    pub root: PathBuf,
    pub query: String,
    pub hidden: bool,
    pub publish_first: bool,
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
    request: Mutex<Option<SearchRequest>>,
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
            let request = next.request.lock().unwrap().take();
            let reply = request.and_then(|request| {
                let token = request.token;
                request.run(
                    || next.token.load(Ordering::Acquire) != token,
                    |update| report(Reply::Search(Some(update))),
                )
            });
            Reply::Search(reply)
        })?;
        Ok(Self { pending, wake })
    }

    pub(super) fn start(&self, request: SearchRequest) -> io::Result<()> {
        {
            let mut pending = self.pending.request.lock().unwrap();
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
        self.pending.request.lock().unwrap().take();
    }
}

impl Drop for SearchLane {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl SearchRequest {
    fn run(
        self,
        mut cancelled: impl FnMut() -> bool,
        mut report: impl FnMut(SearchUpdate),
    ) -> Option<SearchUpdate> {
        let mut matches = BTreeMap::new();
        let mut unreadable = 0;
        let policy = Policy {
            hidden: self.hidden,
            normalization: Normalization::Fold(stilra_os_files::filename::fold_for_search),
            activity: None,
        };
        let result =
            path_search::scan(
                [self.root],
                &self.query,
                policy,
                &mut cancelled,
                |event| match event {
                    Event::Match(hit, metadata) => {
                        let metadata = metadata.inspect_err(|_| unreadable += 1).ok();
                        if matches.is_empty() && self.publish_first {
                            report(SearchUpdate {
                                token: self.token,
                                rows: vec![search_row(hit.clone(), metadata.as_ref())],
                                scanning: true,
                                unreadable,
                            });
                        }

                        matches.insert(hit, metadata);
                    }
                    Event::Unreadable(_, _) => unreadable += 1,
                },
            );
        if result.is_err() || cancelled() {
            return None;
        }

        let mut rows = Vec::with_capacity(matches.len());
        for (hit, metadata) in matches {
            if cancelled() {
                return None;
            }

            rows.push(search_row(hit, metadata.as_ref()));
        }

        Some(SearchUpdate {
            token: self.token,
            rows,
            scanning: false,
            unreadable,
        })
    }
}

fn search_row(hit: Match, metadata: Option<&Metadata>) -> SearchRow {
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
