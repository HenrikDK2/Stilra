mod geometry;
mod input;
mod paint;
mod passwords;
#[cfg(test)]
mod tests;

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use files_core::{Entries, Kind as EntryKind};
use files_ops::{
    compress::{ArchiveFormat, Compression, Level, PASSWORD_BYTES, free_name_among, valid_name},
    fileops::Kind,
    lanes::Priority,
    loader::Task,
};

use stilra_app::{
    text_field::Credential,
    ui::{TextEdit, interact::Ease},
};

use passwords::Passwords;

use super::{super::list::bytes, Active, App, Operations};

const MEASURE_TOKEN: u64 = u64::MAX - 17;
static NEXT_MEASURE: AtomicU64 = AtomicU64::new(1);

pub(super) fn archive_pill(active: &Active) -> String {
    let progress = &active.progress;
    let count = progress.archive_done.load(Ordering::Relaxed);

    if active.kind == Kind::Extract {
        return format!("Extracting · {count} entries");
    }

    let total = progress.archive_total.load(Ordering::Relaxed);
    let bytes = progress.bytes.load(Ordering::Relaxed);
    let percent = bytes.saturating_mul(100).checked_div(total);

    match percent {
        Some(percent) => format!("Compressing · {}%", percent.min(100)),
        None => format!("Compressing · {count} entries"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Name,
    Format,
    Encrypt,
    Password,
    Confirm,
    Cancel,
    Create,
}

pub(super) struct CompressEdit {
    sources: Vec<PathBuf>,
    parent: PathBuf,
    name: TextEdit,
    format: ArchiveFormat,
    passwords: Option<Box<Passwords>>,
    checked: Ease,
    focus: Focus,
    /// The format list above the name suffix is open.
    menu: bool,
    /// Focus marks show only after a key press, never after pointer input.
    keyboard: bool,
    /// What is being compressed, for the header.
    summary: (String, Option<String>),
    /// The free name when the wanted one is taken.
    renamed: Option<String>,
    /// Eased focus ring per stop, in tab order.
    ring: [Ease; 7],
    /// Eased selected fill of the suffix trigger while its list is open.
    open: Ease,
    /// Identifies the in-flight background size measurement for this dialog.
    measure_id: u64,
}

impl CompressEdit {
    pub(super) fn easing(&self, now: u64) -> bool {
        self.checked.moving(now)
            || self.open.moving(now)
            || self.ring.iter().any(|ease| ease.moving(now))
    }

    pub(super) fn text_edit(&mut self) -> Option<&mut TextEdit> {
        (self.focus == Focus::Name).then_some(&mut self.name)
    }

    fn toggle(&mut self) {
        if self.passwords.take().is_some() {
            self.focus = Focus::Encrypt;
        } else if self.format == ArchiveFormat::Zip {
            self.passwords = Some(Box::new(Passwords::new()));
            self.focus = Focus::Password;
        }
    }

    fn credential(&mut self) -> Option<&mut TextEdit<Credential>> {
        let fields = self.passwords.as_mut()?;
        match self.focus {
            Focus::Password => Some(&mut fields.password),
            Focus::Confirm => Some(&mut fields.confirm),
            _ => None,
        }
    }

    fn name_valid(&self) -> bool {
        valid_name(OsStr::new(self.name.value()))
    }

    fn valid(&self) -> bool {
        self.name_valid()
            && self.passwords.as_ref().is_none_or(|fields| {
                self.format == ArchiveFormat::Zip
                    && !fields.confirm.is_empty()
                    && fields.error().is_none()
            })
    }

    /// Re-check the destination for a name clash against the loaded folder entries.
    pub(super) fn refresh(&mut self, entries: &Entries) {
        if !self.name_valid() {
            self.renamed = None;
            return;
        }
        let name = self.name.value();
        let wanted = format!("{name}.{}", self.format.suffix());
        let free = free_name_among(name, self.format, |candidate| {
            entries.find(OsStr::new(candidate)).is_some()
        });
        self.renamed = (free != wanted).then_some(free);
    }

    fn tab(&mut self, backward: bool) {
        const ORDER: [Focus; 7] = [
            Focus::Name,
            Focus::Format,
            Focus::Encrypt,
            Focus::Password,
            Focus::Confirm,
            Focus::Cancel,
            Focus::Create,
        ];
        let valid = self.valid();
        let stops: Vec<Focus> = ORDER
            .into_iter()
            .filter(|&focus| match focus {
                Focus::Format => self.passwords.is_none(),
                Focus::Encrypt => self.format == ArchiveFormat::Zip,
                Focus::Password | Focus::Confirm => self.passwords.is_some(),
                Focus::Create => valid,
                _ => true,
            })
            .collect();
        let index = stops.iter().position(|&focus| focus == self.focus);
        let delta = if backward { -1 } else { 1 };
        let next = (index.unwrap_or(0) + stops.len()).wrapping_add_signed(delta);
        self.focus = stops[next % stops.len()];
        self.menu = false;
    }

    /// Move the highlighted format; the suffix follows at once so Esc keeps it.
    fn step(&mut self, delta: isize, entries: &Entries) {
        let all = ArchiveFormat::ALL;
        let index = all.iter().position(|&f| f == self.format).unwrap_or(0);
        self.format = all[(index as isize + delta).rem_euclid(all.len() as isize) as usize];
        self.refresh(entries);
    }

    fn pick_format(&mut self, format: ArchiveFormat, entries: &Entries) {
        self.format = format;
        self.focus = Focus::Format;
        self.menu = false;
        self.refresh(entries);
    }

    pub(super) fn apply_measured(&mut self, request: u64, size: Option<u64>) -> bool {
        if self.measure_id != request {
            return false;
        }
        self.summary.1 = size.map(|count| format!(" · {}", bytes(count)));
        true
    }
}

/// "name" for one item, "3 items" for a selection; size arrives off the UI thread.
fn summary_label(sources: &[PathBuf]) -> String {
    match sources {
        [only] => only
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        _ => format!("{} items", sources.len()),
    }
}

impl Operations {
    /// Credentials use the toolkit's masked pointer/caret support but must
    /// never be returned by the text clipboard or ordinary edit accessors.
    pub(in crate::app) fn compress_credential(&mut self) -> Option<&mut TextEdit<Credential>> {
        self.compress.as_mut()?.credential()
    }

    pub(in crate::app) fn over_password(&self, x: i32, y: i32) -> bool {
        self.compress
            .as_ref()
            .and_then(|edit| edit.passwords.as_ref())
            .is_some_and(|fields| {
                fields.password.pointer_over(x, y) || fields.confirm.pointer_over(x, y)
            })
    }

    pub(in crate::app) fn compress_overlay(&self) -> bool {
        self.compress.as_ref().is_some()
    }

    /// A focus ring is still fading; the dialog needs another frame.
    pub(in crate::app) fn compress_easing(&self, now: u64) -> bool {
        self.compress.as_ref().is_some_and(|edit| edit.easing(now))
    }
}

impl App {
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

    pub(in crate::app) fn begin_compress(&mut self, target: PathBuf) {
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
            .unwrap_or(OsStr::new("Archive"))
            .to_string_lossy()
            .into_owned();
        let end = name.len();
        let measure_id = NEXT_MEASURE.fetch_add(1, Ordering::Relaxed);
        let device = self.mounts.device(&parent);
        self.lanes.cancel(MEASURE_TOKEN);
        self.lanes.load(
            MEASURE_TOKEN,
            device,
            Priority::Visible,
            Task::MeasureSources(measure_id, sources.clone()),
        );

        let mut edit = CompressEdit {
            summary: (summary_label(&sources), None),
            sources,
            parent,
            name: TextEdit::new(name, end),
            format: self.settings.compress_format,
            passwords: None,
            checked: Ease::default(),
            focus: Focus::Name,
            menu: false,
            keyboard: false,
            renamed: None,
            ring: [Ease::default(); 7],
            open: Ease::default(),
            measure_id,
        };

        edit.refresh(self.search.folder_entries(&self.list.entries));
        self.ops.compress = Some(edit);
        self.trace.emit(format_args!("files-compress-dialog"));
        self.damage.add(self.layout.full);
    }

    pub(in crate::app) fn compress_measured(&mut self, request: u64, size: Option<u64>) {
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
        let edit = self.ops.compress.as_ref().expect("compression dialog");

        if !edit.valid() {
            return;
        }

        if self.ops.waiting.len() >= super::QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return;
        }

        self.lanes.cancel(MEASURE_TOKEN);
        let edit = self.ops.compress.take().expect("compression dialog");
        self.enqueue(
            Compression {
                sources: edit.sources,
                destination: edit.parent.clone(),
                parent: edit.parent,
                name: edit.name.value().into(),
                format: edit.format,
                password: edit.passwords.map(|fields| fields.take()),
                levels: self.settings.compress_levels.with(Level::Normal),
                archiver: self.settings.archiver.clone(),
                config: self.config.clone(),
            }
            .into_job(),
        );
    }
}
