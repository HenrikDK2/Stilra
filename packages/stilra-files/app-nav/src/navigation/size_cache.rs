use files_navigation::size_cache::{CLOSE_WAIT_NS, LOAD_TOKEN, SAVE_TOKEN};
use files_ops::{folder_size::CachedFolders, lanes::Priority, loader::Task};

use files_app_state::{App, Host};

pub trait SizeCacheImpl {
    fn queue_size_cache_load(&mut self);
    fn queue_size_cache_save(&mut self);
    fn size_cache_loaded(&mut self, loaded: Option<CachedFolders>);
    fn size_cache_saved(&mut self, result: std::io::Result<()>);
    fn finish_size_cache_on_close(&mut self, now: u64) -> Option<u64>;
}

impl<D: Host> SizeCacheImpl for App<D> {
    fn queue_size_cache_load(&mut self) {
        let Some(path) = self.navigation.size_cache.take_load_path() else {
            return;
        };

        if !self.lanes.load(
            LOAD_TOKEN,
            None,
            Priority::Visible,
            Task::LoadSizeCache(path),
        ) {
            self.navigation.size_cache.load_requested = false;
        }
    }

    fn queue_size_cache_save(&mut self) {
        let Some((path, snapshot)) = self.navigation.size_cache.snapshot_for_save() else {
            return;
        };

        if self.lanes.load(
            SAVE_TOKEN,
            None,
            Priority::Prefetch,
            Task::SaveSizeCache(path, snapshot),
        ) {
            self.navigation.size_cache.dirty = false;
            self.navigation.size_cache.saving = true;
        }
    }

    fn size_cache_loaded(&mut self, loaded: Option<CachedFolders>) {
        let Some(loaded) = loaded else {
            return;
        };

        self.navigation.size_cache.merge_loaded(loaded);

        if self.navigation.pending.is_some() || self.search.active() {
            return;
        }

        let known = self.navigation.size_cache.known(self.current());
        if known.is_empty() {
            return;
        }

        let mut updated = false;
        let ids: Vec<_> = self.list.entries.all().collect();

        for id in ids {
            if self.list.entries.needs_directory_size(id)
                && self.list.entries.size(id).is_none()
                && let Some(name) = self.list.entries.name(id)
                && let Some(&(bytes, modified)) = known.get(name)
                && modified == self.list.entries.modified(id)
            {
                self.list.entries.estimate_directory_size(id, bytes);
                updated = true;
            }
        }

        if updated {
            self.damage.add(self.layout.list.area());
        }
    }

    fn size_cache_saved(&mut self, result: std::io::Result<()>) {
        self.navigation.size_cache.saving = false;

        if let Err(error) = result {
            stilra_log::warn!("files", "Could not save folder size cache: {error}");
        }
    }

    fn finish_size_cache_on_close(&mut self, now: u64) -> Option<u64> {
        self.queue_size_cache_save();
        let cache = &mut self.navigation.size_cache;

        if !cache.saving {
            return None;
        }

        let due = *cache.close_due.get_or_insert(now + CLOSE_WAIT_NS);
        (now < due).then_some(due)
    }
}
