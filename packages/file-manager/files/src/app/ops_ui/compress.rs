mod input;
mod paint;

use std::{ffi::OsStr, fs, path::PathBuf, sync::atomic::Ordering};

use files_ops::{
    compress::{ArchiveFormat, Compression, Level, PASSWORD_BYTES, free_name, valid_name},
    fileops::Kind,
};

use stilra_app::{
    text_field::Credential,
    ui::{TextEdit, interact::Ease},
};

use stilra_sys::{secret::SecretInput, time::monotonic_ns};

use super::{super::list::bytes, Active, App, Operations};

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

struct Passwords {
    password: TextEdit<Credential>,
    confirm: TextEdit<Credential>,
}

impl Passwords {
    fn new() -> Self {
        // Room for an entire extra UTF-8 character so overlong input becomes
        // visibly invalid instead of silently accepting a truncated password.
        let field = || Credential::field(PASSWORD_BYTES + 4);
        Self {
            password: field(),
            confirm: field(),
        }
    }

    fn error(&self) -> Option<&'static str> {
        if self.password.value().len() > PASSWORD_BYTES
            || self.confirm.value().len() > PASSWORD_BYTES
        {
            Some("Password exceeds 255 bytes")
        } else if !self.confirm.is_empty() && self.password.value() != self.confirm.value() {
            Some("Passwords do not match")
        } else {
            None
        }
    }

    fn take(mut self) -> SecretInput {
        self.password
            .consume(|field| std::mem::replace(field.input(), SecretInput::new(0)))
    }
}

pub(super) struct CompressEdit {
    sources: Vec<PathBuf>,
    parent: PathBuf,
    name: TextEdit,
    format: ArchiveFormat,
    passwords: Option<Box<Passwords>>,
    checked: Ease,
    focus: Focus,
    /// The format list under the name suffix is open.
    menu: bool,
    /// Focus marks show only after a key press, never after pointer input.
    keyboard: bool,
    /// What is being compressed, for the header.
    summary: String,
    /// The free name when the wanted one is taken.
    renamed: Option<String>,
    /// Eased focus ring per stop, in tab order.
    ring: [Ease; 7],
    /// Eased selected fill of the suffix trigger while its list is open.
    open: Ease,
}

impl CompressEdit {
    /// Retarget the focus rings and the trigger fill after focus, input mode or list changed.
    fn sync_rings(&mut self) {
        let now = monotonic_ns();
        self.open.set(self.menu, now);
        self.checked.set(self.passwords.is_some(), now);

        for (index, ease) in self.ring.iter_mut().enumerate() {
            ease.set(self.keyboard && self.focus as usize == index, now);
        }
    }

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

    /// Re-check the destination for a name clash after the name, format or folder changed.
    fn refresh(&mut self) {
        let name = self.name.value();
        let wanted = format!("{name}.{}", self.format.suffix());
        let free = free_name(&self.parent, name, self.format);
        self.renamed = (self.name_valid() && free != wanted).then_some(free);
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
    fn step(&mut self, delta: isize) {
        let all = ArchiveFormat::ALL;
        let index = all.iter().position(|&f| f == self.format).unwrap_or(0);
        self.format = all[(index as isize + delta).rem_euclid(all.len() as isize) as usize];
        self.refresh();
    }

    fn pick_format(&mut self, format: ArchiveFormat) {
        self.format = format;
        self.focus = Focus::Format;
        self.menu = false;
        self.refresh();
    }
}

/// Total size of regular files, or `None` when the tree is too large to measure inline.
fn measure(sources: &[PathBuf]) -> Option<u64> {
    let mut waiting = sources.to_vec();
    let (mut total, mut seen) = (0u64, 0);

    while let Some(path) = waiting.pop() {
        seen += 1;

        if seen > 5000 {
            return None;
        }

        let metadata = path.symlink_metadata().ok()?;

        if metadata.is_dir() {
            for child in fs::read_dir(&path).ok()? {
                waiting.push(child.ok()?.path());
            }
        } else if metadata.is_file() {
            total += metadata.len();
        }
    }

    Some(total)
}

/// "name · 6 B" for one item, "3 items · 12 KB" for a selection.
fn summary(sources: &[PathBuf]) -> String {
    let what = match sources {
        [only] => only
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        _ => format!("{} items", sources.len()),
    };

    match measure(sources) {
        Some(size) => format!("{what} · {}", bytes(size)),
        None => what,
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

    pub(super) fn compress_overlay(&self) -> bool {
        self.compress.as_ref().is_some()
    }

    /// A focus ring is still fading; the dialog needs another frame.
    pub(in crate::app) fn compress_easing(&self, now: u64) -> bool {
        self.compress.as_ref().is_some_and(|edit| edit.easing(now))
    }
}

impl App {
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

        let template = if sources.len() == 1 {
            &sources[0]
        } else {
            &parent
        };

        // The archive suffix replaces a file's own extension; folders keep their full name.
        let stem = if template.is_file() {
            template.file_stem()
        } else {
            template.file_name()
        };
        let name = stem
            .unwrap_or(OsStr::new("Archive"))
            .to_string_lossy()
            .into_owned();
        let end = name.len();
        let mut edit = CompressEdit {
            summary: summary(&sources),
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
        };

        edit.refresh();
        self.ops.compress = Some(edit);
        self.trace.emit(format_args!("files-compress-dialog"));
        self.operation_damage();
    }

    fn create_archive(&mut self) {
        let edit = self.ops.compress.as_ref().expect("compression dialog");

        if !edit.valid() {
            return;
        }

        if self.ops.waiting.len() == super::QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return;
        }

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
