pub mod geometry;
pub mod input;
mod paint;
pub mod passwords;
#[cfg(test)]
mod tests;

use std::{
    ffi::OsStr,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use files_core::{Entries, bytes};
use files_ops::{
    compress::{ArchiveFormat, free_name_among, valid_name},
    fileops::Kind,
};
use stilra_app::{
    text_field::Credential,
    ui::{TextEdit, interact::Ease},
};

pub use passwords::Passwords;

use super::{Active, Operations};

pub const MEASURE_TOKEN: u64 = u64::MAX - 17;
static NEXT_MEASURE: AtomicU64 = AtomicU64::new(1);

pub fn next_measure_id() -> u64 {
    NEXT_MEASURE.fetch_add(1, Ordering::Relaxed)
}

pub fn archive_pill(active: &Active) -> String {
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
pub enum Focus {
    Name,
    Format,
    Encrypt,
    Password,
    Confirm,
    Cancel,
    Create,
}

pub struct CompressEdit {
    pub sources: Vec<PathBuf>,
    pub parent: PathBuf,
    pub name: TextEdit,
    pub format: ArchiveFormat,
    pub passwords: Option<Box<Passwords>>,
    pub checked: Ease,
    pub focus: Focus,
    /// The format list above the name suffix is open.
    pub menu: bool,
    /// Focus marks show only after a key press, never after pointer input.
    pub keyboard: bool,
    /// What is being compressed, for the header.
    pub summary: (String, Option<String>),
    /// The free name when the wanted one is taken.
    pub renamed: Option<String>,
    /// Eased focus ring per stop, in tab order.
    pub ring: [Ease; 7],
    /// Eased selected fill of the suffix trigger while its list is open.
    pub open: Ease,
    /// Identifies the in-flight background size measurement for this dialog.
    pub measure_id: u64,
}

impl CompressEdit {
    pub fn new(
        sources: Vec<PathBuf>,
        parent: PathBuf,
        stem: String,
        measure_id: u64,
        entries: &Entries,
    ) -> Self {
        let len = stem.len();
        let summary = (summary_label(&sources), None);
        let mut edit = Self {
            sources,
            parent,
            name: TextEdit::new(stem, len),
            format: ArchiveFormat::Zip,
            passwords: None,
            checked: Ease::resting(false),
            focus: Focus::Name,
            menu: false,
            keyboard: false,
            summary,
            renamed: None,
            ring: [Ease::resting(false); 7],
            open: Ease::resting(false),
            measure_id,
        };
        edit.refresh(entries);
        edit
    }

    pub fn easing(&self, now: u64) -> bool {
        self.checked.moving(now)
            || self.open.moving(now)
            || self.ring.iter().any(|ease| ease.moving(now))
    }

    pub fn text_edit(&mut self) -> Option<&mut TextEdit> {
        (self.focus == Focus::Name).then_some(&mut self.name)
    }

    pub fn toggle(&mut self) {
        if self.passwords.take().is_some() {
            self.focus = Focus::Encrypt;
        } else if self.format == ArchiveFormat::Zip {
            self.passwords = Some(Box::new(Passwords::new()));
            self.focus = Focus::Password;
        }
    }

    pub fn credential(&mut self) -> Option<&mut TextEdit<Credential>> {
        let fields = self.passwords.as_mut()?;
        match self.focus {
            Focus::Password => Some(&mut fields.password),
            Focus::Confirm => Some(&mut fields.confirm),
            _ => None,
        }
    }

    pub fn name_valid(&self) -> bool {
        valid_name(OsStr::new(self.name.value()))
    }

    pub fn valid(&self) -> bool {
        self.name_valid()
            && self.passwords.as_ref().is_none_or(|fields| {
                self.format == ArchiveFormat::Zip
                    && !fields.confirm.is_empty()
                    && fields.error().is_none()
            })
    }

    /// Re-check the destination for a name clash against the loaded folder entries.
    pub fn refresh(&mut self, entries: &Entries) {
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

    pub fn apply_measured(&mut self, request: u64, size: Option<u64>) -> bool {
        if self.measure_id != request {
            return false;
        }
        self.summary.1 = size.map(|count| format!(" · {}", bytes(count)));
        true
    }
}

/// "name" for one item, "3 items" for a selection; size arrives off the UI thread.
pub fn summary_label(sources: &[PathBuf]) -> String {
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
    pub fn compress_credential(&mut self) -> Option<&mut TextEdit<Credential>> {
        self.compress.as_mut()?.credential()
    }

    pub fn over_password(&self, x: i32, y: i32) -> bool {
        self.compress
            .as_ref()
            .and_then(|edit| edit.passwords.as_ref())
            .is_some_and(|fields| {
                fields.password.pointer_over(x, y) || fields.confirm.pointer_over(x, y)
            })
    }

    pub fn compress_overlay(&self) -> bool {
        self.compress.as_ref().is_some()
    }

    /// A focus ring is still fading; the dialog needs another frame.
    pub fn compress_easing(&self, now: u64) -> bool {
        self.compress.as_ref().is_some_and(|edit| edit.easing(now))
    }
}
