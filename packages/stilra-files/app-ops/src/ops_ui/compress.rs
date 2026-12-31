pub mod input;

use std::path::{Path, PathBuf};

use files_app_state::{App, Host};
use files_core::Kind as EntryKind;
use files_dialogs::compress::{CompressEdit, MEASURE_TOKEN, next_measure_id};
use files_ops::{
    compress::{Compression, Level},
    lanes::Priority,
    loader::Task,
};

use super::{extract::ExtractImpl, queue::QueueImpl};

pub trait CompressImpl {
    fn begin_compress(&mut self, target: PathBuf);
    fn compress_measured(&mut self, request: u64, size: Option<u64>);
    fn create_archive(&mut self);
}

trait Local {
    fn archive_source_kind(&self, path: &Path) -> Option<EntryKind>;
}

impl<D: Host> Local for App<D> {
    fn archive_source_kind(&self, path: &Path) -> Option<EntryKind> {
        let entries = &self.list.entries;
        let id = if self.search.active() {
            entries
                .visible()
                .iter()
                .copied()
                .find(|&id| entries.search_path(id) == Some(path))
        } else if path.parent() == Some(self.current()) {
            entries.find(path.file_name()?)
        } else {
            None
        }?;
        entries.kind(id)
    }
}

impl<D: Host> CompressImpl for App<D> {
    fn begin_compress(&mut self, target: PathBuf) {
        if !self.archiver_available() {
            self.report("Install libarchive (bsdtar)".into());
            return;
        }

        let mut sources = self.selected_paths();

        if !sources.contains(&target) {
            sources = vec![target];
        }

        let parent = self.current().to_owned();

        let (template, is_file) = if sources.len() == 1 {
            let is_file = self.archive_source_kind(&sources[0]) == Some(EntryKind::File);
            (&sources[0], is_file)
        } else {
            (&parent, false)
        };

        // The archive suffix replaces a file's own extension; folders keep their full name.
        let stem = if is_file {
            template.file_stem()
        } else {
            template.file_name()
        };
        let name = stem
            .unwrap_or(std::ffi::OsStr::new("Archive"))
            .to_string_lossy()
            .into_owned();
        let measure_id = next_measure_id();
        let device = self.mounts.device(&parent);
        self.lanes.cancel(MEASURE_TOKEN);
        self.lanes.load(
            MEASURE_TOKEN,
            device,
            Priority::Visible,
            Task::MeasureSources(measure_id, sources.clone()),
        );

        let entries = self.search.folder_entries(&self.list.entries);
        let mut edit = CompressEdit::new(sources, parent, name, measure_id, entries);
        edit.format = self.settings.compress_format;
        edit.refresh(entries);
        self.ops.compress = Some(edit);
        self.trace.emit(format_args!("files-compress-dialog"));
        self.damage.add(self.layout.full);
    }

    fn compress_measured(&mut self, request: u64, size: Option<u64>) {
        if self
            .ops
            .compress
            .as_mut()
            .is_some_and(|edit| edit.apply_measured(request, size))
        {
            self.damage.add(self.layout.full);
        }
    }

    fn create_archive(&mut self) {
        let Some(edit) = self.ops.compress.as_ref() else {
            return;
        };

        if !edit.valid() {
            return;
        }

        if self.ops.waiting.len() >= super::QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return;
        }

        self.lanes.cancel(MEASURE_TOKEN);
        let Some(edit) = self.ops.compress.take() else {
            return;
        };

        self.enqueue(files_ops::fileops::Job::compress(Compression {
            sources: edit.sources,
            destination: edit.parent.clone(),
            parent: edit.parent,
            name: edit.name.value().into(),
            format: edit.format,
            password: edit.passwords.map(|fields| fields.take()),
            levels: self.settings.compress_levels.with(Level::Normal),
            archiver: self.settings.archiver.clone(),
            config: self.config.clone(),
        }));
    }
}
