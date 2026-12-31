//! Cancellable idle lookahead pre-warming of visible uncached subfolders.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_core::folder_sizes::{MAX_LOOKAHEAD_INFLIGHT, Scan};
use files_ops::folder_size::{FolderSizePriority, FolderSizeReply, FolderSizeRequest};

use files_app_state::{App, Host};

pub(super) trait LookaheadImpl {
    fn queue_idle_lookahead(&mut self);
    fn finish_lookahead(&mut self, scan: Scan, reply: FolderSizeReply);
}

impl<D: Host> LookaheadImpl for App<D> {
    fn queue_idle_lookahead(&mut self) {
        if self.search.active()
            || self.navigation.folder_sizes.unavailable
            || self.navigation.pending.is_some()
            || self.navigation.rescan
            || self.window.closed
            || self.picker.is_some()
            || self.navigation.inflight_metadata
            || self.navigation.metadata.is_some()
            || !self.navigation.folder_sizes.active.is_empty()
            || self.list.scroller.animating()
        {
            self.navigation.folder_sizes.cancel_lookahead();
            return;
        }

        let generation = self.navigation.generation;
        let current = self.current().to_owned();

        while self.navigation.folder_sizes.lookahead.len() < MAX_LOOKAHEAD_INFLIGHT {
            let entries = &self.list.entries;
            let visible = entries.visible();
            let range = self.layout.list.visible(visible.len(), self.list.scroll);
            let visible = &visible[range];
            let cache = &self.navigation.size_cache;

            let Some((id, path)) = self.navigation.folder_sizes.next_lookahead_candidate(
                entries,
                visible,
                &current,
                |candidate| cache.has_folder(candidate),
            ) else {
                return;
            };

            let stop = Arc::new(AtomicBool::new(false));
            let request_id = self.navigation.folder_sizes.next_id();

            if self.lanes.folder_size(FolderSizeRequest {
                generation,
                id: request_id,
                path,
                stop: stop.clone(),
                priority: FolderSizePriority::Background,
            }) {
                self.navigation.folder_sizes.lookahead.push(Scan {
                    generation,
                    request_id,
                    id,
                    stop,
                });
            } else {
                self.navigation.folder_sizes.unavailable = true;
                return;
            }
        }
    }

    fn finish_lookahead(&mut self, scan: Scan, reply: FolderSizeReply) {
        if scan.stop.load(Ordering::Relaxed) {
            return;
        }

        self.navigation.folder_sizes.lookahead_done.insert(scan.id);

        let Some(bytes) = reply.bytes else {
            return;
        };

        if !reply.subtrees.is_empty() {
            self.navigation
                .size_cache
                .remember_subtrees(&reply.subtrees);
        }

        let current = self.navigation.history.path().to_owned();
        if let Some(name) = self.list.entries.name(scan.id) {
            let modified = reply
                .modified
                .or_else(|| self.list.entries.modified(scan.id));
            self.navigation
                .size_cache
                .remember_one(&current, name, bytes, modified);
        }

        self.queue_size_cache_save();
    }
}
