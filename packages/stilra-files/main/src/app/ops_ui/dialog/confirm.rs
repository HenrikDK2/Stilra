//! Confirmation sheets: permanent delete, empty Trash and the second
//! confirmation before an administrator delete.

use std::{borrow::Cow, path::PathBuf};

use files_ops::fileops::{Answer, Kind};
use stilra_app::ui::{IconKind, widgets::ConfirmDialog};

use super::{super::App, Dialog};

pub(super) const PERMANENT: &str = "Delete permanently";

pub(super) type Confirmation<'a> = (
    &'a ConfirmDialog,
    &'static str,
    Cow<'static, str>,
    &'static str,
);

pub(super) fn delete_content(
    kind: Kind,
    count: usize,
) -> (&'static str, Cow<'static, str>, &'static str) {
    if kind == Kind::EmptyTrash {
        return (
            "Empty Trash?",
            "Permanently delete all items in Trash on mounted volumes?".into(),
            "Empty Trash",
        );
    }

    let items = if count == 1 { "item" } else { "items" };

    (
        "Delete permanently?",
        format!("Permanently delete {count} selected {items}?").into(),
        PERMANENT,
    )
}

impl Dialog {
    pub fn elevate(batch: bool, count: usize) -> Self {
        Self::Elevate {
            batch,
            count,
            confirm: ConfirmDialog::new()
                .icon(IconKind::Lock)
                .primary_label(PERMANENT)
                .destructive(),
        }
    }

    pub(super) fn confirm_mut(&mut self) -> Option<&mut ConfirmDialog> {
        match self {
            Self::Launcher(_, confirm)
            | Self::Run(_, confirm)
            | Self::Delete(_, _, confirm)
            | Self::Elevate { confirm, .. } => Some(confirm),
            _ => None,
        }
    }

    /// Confirmation widget with its title, body and accept label.
    pub(super) fn confirmation(&self) -> Option<Confirmation<'_>> {
        match self {
            Self::Launcher(entry, confirm) => Some((
                confirm,
                "Run this launcher?",
                format!(
                    "Only run files you trust. {}.desktop will start {}.",
                    entry.id,
                    entry.argv[0].to_string_lossy()
                )
                .into(),
                "Run",
            )),
            Self::Run(path, confirm) => Some((
                confirm,
                "Run this program?",
                format!(
                    "Only run files you trust. {} will start.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )
                .into(),
                "Run",
            )),
            Self::Delete(kind, paths, confirm) => {
                let (title, body, button) = delete_content(*kind, paths.len());
                Some((confirm, title, body, button))
            }
            Self::Elevate {
                batch,
                count,
                confirm,
            } => {
                let body = if *batch {
                    let others = count - 1;
                    let items = if others == 1 { "other" } else { "others" };
                    format!(
                        "Permanently delete this item and up to {others} {items} needing administrator rights? This cannot be undone."
                    )
                } else {
                    "Permanently delete 1 item with administrator rights? This cannot be undone."
                        .to_owned()
                };
                Some((
                    confirm,
                    "Delete with administrator rights?",
                    body.into(),
                    PERMANENT,
                ))
            }
            _ => None,
        }
    }
}

impl App {
    pub(in crate::app) fn open_launcher(&mut self, entry: Box<files_ops::launcher::Launcher>) {
        if entry.trusted {
            self.launch_application(&entry.id, entry.terminal, entry.argv, entry.directory);
        } else if self.ops.confirmation.is_none() {
            self.ops.confirmation = Some(Dialog::Launcher(
                entry,
                ConfirmDialog::new().icon(IconKind::Run),
            ));
            self.ops.sheet = true;
            self.operation_damage();
        }
    }

    /// Ask before running a file that is not an installed application.
    pub(in crate::app) fn confirm_run(&mut self, path: PathBuf) {
        if self.ops.confirmation.is_none() {
            self.ops.confirmation =
                Some(Dialog::Run(path, ConfirmDialog::new().icon(IconKind::Run)));
            self.ops.sheet = true;
            self.operation_damage();
        }
    }

    pub(in crate::app) fn resume_operation(&mut self, answer: Answer, all: Option<bool>) {
        if answer == Answer::Elevate
            && let Some(Dialog::Error { all: batch, .. }) = &self.ops.dialog
            && let Some(job) = &self.ops.paused
        {
            // Administrator deletes always ask a second time, with the count.
            let count = if *batch { job.remaining() } else { 1 };
            self.ops.confirmation = Some(Dialog::elevate(*batch, count));
            self.ops.sheet = true;
            self.operation_damage();
            return;
        }

        self.apply_answer(answer, all);
    }

    pub(super) fn apply_answer(&mut self, answer: Answer, all: Option<bool>) {
        if let Some(mut job) = self.ops.paused.take() {
            job.answer(answer, all);
            self.ops.dialog = None;
            self.ops.sheet = false;
            self.submit_operation(job);
            self.operation_damage();
        }
    }
}
