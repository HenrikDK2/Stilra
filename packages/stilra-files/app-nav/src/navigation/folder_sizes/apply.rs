//! Applies foreground progressive/final folder size replies and damages affected list rows.

use std::sync::atomic::Ordering;

use files_core::{
    EntryId,
    folder_sizes::{Movement, moved_row, record_measurement, record_progress},
};
use files_ops::folder_size::FolderSizeReply;

use files_app_state::{App, Host};

use super::lookahead::LookaheadImpl;

pub trait FolderSizeApplyImpl {
    fn folder_sized(&mut self, reply: FolderSizeReply);
}

trait Local {
    fn folder_size_progress(&mut self, reply: FolderSizeReply);
    fn damage_sized_row(&mut self, id: EntryId, blank: bool, movement: Movement);
}

impl<D: Host> FolderSizeApplyImpl for App<D> {
    fn folder_sized(&mut self, reply: FolderSizeReply) {
        if reply.generation != self.navigation.generation {
            return;
        }

        if !reply.is_final {
            self.folder_size_progress(reply);
            return;
        }

        let Some(scan) = self
            .navigation
            .folder_sizes
            .take_active(reply.generation, reply.id)
        else {
            if let Some(scan) = self
                .navigation
                .folder_sizes
                .take_lookahead(reply.generation, reply.id)
            {
                self.finish_lookahead(scan, reply);
            }

            return;
        };

        if scan.stop.load(Ordering::Relaxed) {
            return;
        }

        if let Some(bytes) = reply.bytes {
            if !reply.subtrees.is_empty() {
                self.navigation
                    .size_cache
                    .remember_subtrees(&reply.subtrees);
            }

            let nav = &mut self.navigation;
            if let Some(name) = self.list.entries.name(scan.id) {
                let modified = reply
                    .modified
                    .or_else(|| self.list.entries.modified(scan.id));
                nav.size_cache
                    .remember_one(nav.history.path(), name, bytes, modified);
            }
        }

        let Some((blank, movement)) = record_measurement(
            &mut self.list.entries,
            scan.id,
            reply.bytes,
            self.navigation.size_settled,
            || {
                if let Some(viewport) = &mut self.window.viewport {
                    viewport.invalidate();
                }
            },
        ) else {
            return;
        };

        self.damage_sized_row(scan.id, blank, movement);
    }
}

impl<D: Host> Local for App<D> {
    fn folder_size_progress(&mut self, reply: FolderSizeReply) {
        let Some(bytes) = reply.bytes else {
            return;
        };

        let Some(scan) = self
            .navigation
            .folder_sizes
            .find_active(reply.generation, reply.id)
        else {
            return;
        };

        if scan.stop.load(Ordering::Relaxed) {
            return;
        }

        let id = scan.id;
        let Some(blank) = record_progress(&mut self.list.entries, id, bytes, || {
            if let Some(viewport) = &mut self.window.viewport {
                viewport.invalidate();
            }
        }) else {
            return;
        };

        self.damage_sized_row(id, blank, None);
    }

    fn damage_sized_row(&mut self, id: EntryId, blank: bool, movement: Movement) {
        let rows = self.list.entries.visible();
        let visible = self.layout.list.visible(rows.len(), self.list.scroll);

        if blank
            && rows[visible.clone()].contains(&id)
            && let Some(now) = self.animation_time()
        {
            self.list.size_fades.insert(id, now);
        }

        if let Some((from, to)) = movement {
            self.list.cursor = self.list.cursor.map(|row| moved_row(row, from, to));
            self.list.anchor = self.list.anchor.map(|row| moved_row(row, from, to));

            if from.max(to) < visible.start || from.min(to) >= visible.end {
                return;
            }

            self.list.hovered = None;
            self.list.click = None;
            self.thumbnails.replan();
            self.drop_layout_changed();
            self.damage.add(self.layout.list.area());
        } else {
            let Some(index) = visible.into_iter().find(|&index| rows[index] == id) else {
                return;
            };

            let row = self.layout.list.cell(index, self.list.scroll);
            self.damage.add(row.intersection(self.layout.list.area()));
        }
    }
}
