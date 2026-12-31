use files_app_state::{App, Host, next_token};
use files_core::Entries;
use files_ops::lanes::{SearchRequest, SearchUpdate};
use files_view::{filter::Focus, search::FolderView};

use crate::sidebar::bookmarks_drag::BookmarksDragImpl;

pub trait SearchImpl {
    fn close_filter(&mut self) -> bool;
    fn restore_folder_view(&mut self);
    fn cancel_path_search(&mut self);
    fn row_generation(&self) -> u64;
    fn start_path_search(&mut self, keep_results: bool);
    fn search_update(&mut self, update: SearchUpdate);
}

trait Local {
    fn invalidate_search_gestures(&mut self);
}

impl<D: Host> SearchImpl for App<D> {
    fn close_filter(&mut self) -> bool {
        if self.filter.query.is_none() {
            return false;
        }

        self.restore_folder_view();
        self.filter.close(&mut self.list.entries)
    }

    fn restore_folder_view(&mut self) {
        self.cancel_path_search();
        let Some(local) = self.search.local.take() else {
            return;
        };

        self.invalidate_search_gestures();
        self.list.reset(local.entries);
        self.list.scroll = local.scroll;
        local.focus.restore(&mut self.list);
        self.search.sort = None;
        self.search.status.clear();
        self.reset_thumbnails();
        self.drop_layout_changed();
    }

    fn cancel_path_search(&mut self) {
        self.search.token = None;
        self.lanes.cancel_search();
    }

    /// The displayed listing's request scope for asynchronous row actions.
    fn row_generation(&self) -> u64 {
        self.search.token.unwrap_or(self.navigation.generation)
    }

    fn start_path_search(&mut self, keep_results: bool) {
        let query = self
            .filter
            .query
            .as_ref()
            .map_or("", |edit| edit.value().trim());
        if query.is_empty() {
            self.restore_folder_view();
            return;
        }

        if self.navigation.pending.is_some() {
            return;
        }

        let was_active = self.search.active();
        let started_ns = stilra_sys::time::monotonic_ns();
        let request = SearchRequest {
            token: next_token(),
            root: self.current().to_owned(),
            query: query.to_owned(),
            hidden: self.settings.hidden,
            publish_first: !keep_results,
            refresh: keep_results || !was_active,
        };
        let token = request.token;
        let root = request.root.clone();
        if let Err(error) = self.lanes.search(request) {
            self.cancel_path_search();
            self.report(format!("Could not start search: {error}"));
            return;
        }

        self.invalidate_search_gestures();
        if !was_active {
            self.navigation.interrupt_metadata();
            self.navigation.folder_sizes.invalidate(None);
            self.search.local = Some(FolderView {
                focus: Focus::capture(&self.list),
                scroll: self.list.scroll,
                entries: std::mem::take(&mut self.list.entries),
            });
            self.dismiss_name();
            self.list.reset(Entries::default());
            self.list.search_root = Some(root);
            self.reset_thumbnails();
        } else if !keep_results {
            // Keep existing search rows until the new token's first update arrives.
            self.dismiss_name();
            self.list.search_root = Some(root);
        }

        self.search.token = Some(token);
        self.search.started_ns = started_ns;
        self.search.status = "Searching".into();
        self.list_changed();
        self.drop_layout_changed();
        self.trace
            .emit(format_args!("files-search-start token={token}"));
    }

    fn search_update(&mut self, update: SearchUpdate) {
        if self.window.closed || !self.search.accepts(update.token) {
            return;
        }

        self.invalidate_search_gestures();
        let focus = Focus::capture(&self.list);
        let layout = self.layout.list;
        let first = layout
            .visible(self.list.entries.visible().len(), self.list.scroll)
            .start;
        let top = self.list.entries.visible().get(first).copied();
        let top_y = layout.cell(first, self.list.scroll).y;

        if let Err(error) = self
            .list
            .entries
            .replace_search(update.rows, self.search.sort)
        {
            self.search.status.clear();
            self.report(format!("Could not show search results: {error}"));
            return;
        }

        focus.restore(&mut self.list);
        let shown = self.list.entries.visible();
        if let Some(new_top) = top.and_then(|id| shown.iter().position(|&entry| entry == id)) {
            self.list.scroll = layout.cell(new_top, 0).y.saturating_sub(top_y);
        } else if self.list.cursor.is_none() {
            self.list.scroll = 0;
        }

        self.list.scroll = self
            .list
            .scroll
            .clamp(0, self.layout.max_scroll(shown.len()));
        if self.list.cursor.is_none() && !shown.is_empty() {
            self.list.cursor = Some(0);
        }

        if !update.scanning {
            self.search.status = if update.unreadable == 0 {
                String::new()
            } else {
                format!("Search skipped {} unreadable locations", update.unreadable)
            };
        }

        self.trace.emit(format_args!(
            "files-search-results token={} n={} scanning={} ns={}",
            update.token,
            shown.len(),
            update.scanning,
            stilra_sys::time::monotonic_ns().saturating_sub(self.search.started_ns)
        ));
        self.reconcile_rename();
        self.thumbnails.replan();
        self.drop_layout_changed();
        self.list_changed();
    }
}

impl<D: Host> Local for App<D> {
    fn invalidate_search_gestures(&mut self) {
        self.input.last_click = None;
        self.cancel_marquee();
        self.cancel_bookmark_drag();
        self.release_item_click();
        self.clear_file_press();
        self.hide_menu();
        self.list.hovered = None;
    }
}
