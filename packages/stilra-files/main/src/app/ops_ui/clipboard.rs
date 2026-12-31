use files_app_ops::prelude::*;
use std::{collections::HashMap, path::PathBuf};

use files_ops::{
    fileops::clipboard::{Request, Selection, Updated},
    lanes::Priority,
    loader::Task,
};

use self::wayland::WaylandClipboardImpl;
use super::{App, QUEUE_LIMIT, Waiting};

pub(in crate::app) mod wayland;

const TOKEN: u64 = u64::MAX - 1;

pub(in crate::app) trait ClipboardImpl {
    fn paste_into(&mut self, folder: PathBuf);
    fn can_paste(&self) -> bool;
    fn refresh_clipboard(&mut self);
    fn cancel_cut(&mut self) -> bool;
    fn clipboard_request(&mut self, request: Request) -> bool;
    fn submit_clipboard(&mut self, token: u64, request: Request) -> bool;
    fn finish_external_paste(
        &mut self,
        ticket: u64,
        folder: PathBuf,
        selection: std::io::Result<Selection>,
    );
    fn discard_external_paste(&mut self, ticket: u64);
    fn clipboard_reply(&mut self, token: u64, result: std::io::Result<Updated>);
}

impl ClipboardImpl for files_app_state::App<App> {
    fn paste_into(&mut self, folder: PathBuf) {
        if self.ops.waiting.len() >= QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return;
        }

        let ticket = crate::app::next_token();
        let accepted = if self.wayland_clipboard.is_some() {
            self.receive_clipboard(ticket, folder)
        } else {
            self.submit_clipboard(ticket, Request::Paste(folder))
        };

        if accepted {
            self.ops.waiting.push_back(Waiting::Paste(ticket));
        }
    }

    fn can_paste(&self) -> bool {
        self.wayland_clipboard
            .as_ref()
            .map_or(self.ops.clipboard_available, |clipboard| {
                wayland::can_paste(clipboard)
            })
    }

    fn refresh_clipboard(&mut self) {
        self.clipboard_request(Request::Read);
    }

    fn cancel_cut(&mut self) -> bool {
        self.clear_wayland_cut();
        self.clipboard_request(Request::CancelCut);

        !self.ops.cut.is_empty()
    }

    fn clipboard_request(&mut self, request: Request) -> bool {
        self.submit_clipboard(TOKEN, request)
    }

    fn submit_clipboard(&mut self, token: u64, request: Request) -> bool {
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
        ticket: u64,
        folder: PathBuf,
        selection: std::io::Result<files_ops::fileops::clipboard::Selection>,
    ) {
        match selection {
            Ok(selection) => {
                if !self.submit_clipboard(ticket, Request::PasteExternal(folder, selection)) {
                    self.discard_external_paste(ticket);
                }
            }
            Err(error) => {
                self.discard_external_paste(ticket);
                self.report(format!("Clipboard: {error}"));
            }
        }
    }

    fn discard_external_paste(&mut self, ticket: u64) {
        if self.ops.resolve_paste(ticket, None) {
            self.start_operation();
            self.damage.add(self.layout.footer);
        }
    }

    fn clipboard_reply(&mut self, token: u64, mut result: std::io::Result<Updated>) {
        if token != TOKEN {
            let job = result.as_mut().ok().and_then(|update| update.paste.take());
            if !self.ops.resolve_paste(token, job) {
                return;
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

#[test]
fn independent_loader_tokens_cannot_consume_a_paste() {
    let mut ops = files_dialogs::Operations::default();
    let paste = crate::app::next_token();
    let busy_scan = crate::app::next_token();
    ops.waiting.push_back(Waiting::Paste(paste));
    assert_ne!(busy_scan, TOKEN);
    assert!(!ops.resolve_paste(busy_scan, None));
    assert!(!ops.resolve_paste(TOKEN, None));
    assert!(ops.resolve_paste(paste, None));
}
