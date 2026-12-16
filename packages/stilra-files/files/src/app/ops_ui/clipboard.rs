use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

use files_ops::{
    fileops::clipboard::{Request, Updated},
    lanes::Priority,
    loader::Task,
};

use super::{App, Operations, QUEUE_LIMIT};

pub(in crate::app) mod wayland;

const TOKEN: u64 = u64::MAX - 1;
const PASTE_TOKEN: u64 = u64::MAX - 2;

impl Operations {
    pub(in super::super) fn cut_names(&self, path: &Path) -> Option<&HashSet<OsString>> {
        self.cut.get(path)
    }
}

impl App {
    pub(in super::super) fn paste_into(&mut self, folder: PathBuf) {
        if self.ops.waiting.len() == QUEUE_LIMIT {
            self.report("Operations queue is full".into());
        } else if self.wayland_clipboard.is_some() {
            if self.receive_clipboard(folder) {
                self.ops.waiting.push_back(None);
            }
        } else if self.clipboard_request(Request::Paste(folder)) {
            // Reserve the queue position before the loader reads the clipboard.
            self.ops.waiting.push_back(None);
        }
    }

    pub(in super::super) fn can_paste(&self) -> bool {
        self.wayland_clipboard
            .as_ref()
            .map_or(self.ops.clipboard_available, |clipboard| {
                clipboard.can_paste()
            })
    }

    pub(in super::super) fn refresh_clipboard(&mut self) {
        self.clipboard_request(Request::Read);
    }

    pub(in super::super) fn cancel_cut(&mut self) -> bool {
        self.clear_wayland_cut();
        self.clipboard_request(Request::CancelCut);

        !self.ops.cut.is_empty()
    }

    pub(super) fn clipboard_request(&mut self, request: Request) -> bool {
        let token = if matches!(request, Request::Paste(_) | Request::PasteExternal(..)) {
            PASTE_TOKEN
        } else {
            TOKEN
        };

        if !self.lanes.load(
            token,
            None,
            Priority::Visible,
            Task::Clipboard(self.clipboard.clone(), request),
        ) {
            self.report("Clipboard queue is full".into());
            return false;
        }

        true
    }

    fn finish_external_paste(
        &mut self,
        folder: PathBuf,
        selection: std::io::Result<files_ops::fileops::clipboard::Selection>,
    ) {
        match selection {
            Ok(selection) => {
                if !self.clipboard_request(Request::PasteExternal(folder, selection)) {
                    self.discard_external_paste();
                }
            }
            Err(error) => {
                self.discard_external_paste();
                self.report(format!("Clipboard: {error}"));
            }
        }
    }

    fn discard_external_paste(&mut self) {
        if let Some(index) = self.ops.waiting.iter().position(Option::is_none) {
            self.ops.waiting.remove(index);
            self.start_operation();
            self.damage.add(self.layout.footer);
        }
    }

    pub(in super::super) fn clipboard_reply(
        &mut self,
        token: u64,
        mut result: std::io::Result<Updated>,
    ) {
        if token == PASTE_TOKEN
            && let Some(index) = self.ops.waiting.iter().position(Option::is_none)
        {
            if let Some(job) = result.as_mut().ok().and_then(|update| update.paste.take()) {
                self.ops.waiting[index] = Some(job);
                self.status.clear();
            } else {
                self.ops.waiting.remove(index);
            }

            self.start_operation();
            self.damage.add(self.layout.footer);
        }

        let update = match result {
            Ok(update) => update,
            Err(error) => {
                self.report(format!("Clipboard: {error}"));
                return;
            }
        };

        self.ops.clipboard_available = !update.selection.paths.is_empty();
        let mut cut = HashMap::new();

        if update.selection.cut {
            for path in update.selection.paths {
                if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
                    cut.entry(parent.to_owned())
                        .or_insert_with(std::collections::HashSet::new)
                        .insert(name.to_owned());
                }
            }
        }

        if self.ops.cut != cut {
            self.ops.cut = cut;
            self.damage.add(self.layout.list.area());
            self.trace.emit(format_args!(
                "files-cut pending={}",
                !self.ops.cut.is_empty()
            ));
        }
    }
}
