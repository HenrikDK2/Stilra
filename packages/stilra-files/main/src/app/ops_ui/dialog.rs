mod choices;
mod confirm;
mod conflict;
mod human;
mod modal;
mod paint;
mod pointer;
mod ring;
#[cfg(test)]
mod tests;

pub(in crate::app) use modal::{Layer, checkbox};
pub(in crate::app) use pointer::Target;

use std::path::PathBuf;

use files_ops::fileops::{Answer, Details, Job, Kind, Stamp};
use stilra_app::{
    ui::{
        IconKind, Rect,
        widgets::{ConfirmDialog, Decision, Modal},
    },
    wl::KeyEvent,
};

use super::{
    super::{bindings, layout::Layout},
    App, Operations,
};

pub(super) enum Dialog {
    LargeExtract {
        focus: usize,
    },
    Launcher(Box<files_ops::launcher::Launcher>, ConfirmDialog),
    /// Running a program that is not an installed application.
    Run(PathBuf, Stamp, ConfirmDialog),
    Delete(Kind, Box<Job>, ConfirmDialog),
    Conflict {
        details: Box<Details>,
        all: bool,
        focus: usize,
    },
    Error {
        /// Plain-language summary; `message` is the raw path and system text.
        human: String,
        message: String,
        history: bool,
        focus: usize,
        /// The failed job's kind when administrator rights can finish it.
        elevate: Option<Kind>,
        /// Batch the job's remaining permission errors into one prompt.
        all: bool,
    },
    /// Second confirmation before an elevated permanent delete.
    Elevate {
        batch: bool,
        count: usize,
        confirm: ConfirmDialog,
    },
}

impl Dialog {
    pub fn large_extract() -> Self {
        Self::LargeExtract { focus: 0 }
    }

    pub fn delete(paths: Box<Job>) -> Self {
        Self::Delete(
            Kind::Delete,
            paths,
            ConfirmDialog::new()
                .icon(IconKind::Trash)
                .primary_label(confirm::PERMANENT)
                .destructive(),
        )
    }

    pub fn empty_trash() -> Self {
        Self::Delete(
            Kind::EmptyTrash,
            Box::new(Job::new(Kind::EmptyTrash, Vec::new(), None)),
            ConfirmDialog::new().icon(IconKind::Trash).destructive(),
        )
    }

    pub fn conflict(details: Box<Details>) -> Self {
        let focus = if details.replace_allowed
            && !details.folders()
            && !details.type_mismatch()
            && !details.same_file
            && details.newer()
        {
            2
        } else {
            0
        };

        Self::Conflict {
            details,
            all: false,
            focus,
        }
    }

    pub fn error(kind: Kind, message: String, history: bool, elevate: Option<Kind>) -> Self {
        let mut dialog = Self::Error {
            human: human::summary(kind, &message),
            message,
            history,
            focus: 0,
            elevate,
            all: false,
        };

        // Retry stays the default answer; the administrator action never is.
        let retry = dialog
            .choices()
            .iter()
            .position(|&(a, _)| a == Answer::Retry);

        if elevate.is_none()
            && let Some(index) = retry
            && let Self::Error { focus, .. } = &mut dialog
        {
            *focus = index;
        }

        dialog
    }

    fn all(&self) -> Option<bool> {
        match self {
            Self::Conflict {
                all: true, details, ..
            } if !details.type_mismatch() => Some(details.folders()),
            _ => None,
        }
    }

    fn focus(&mut self, offset: isize) {
        let len = self.choices().len();

        if let Self::Conflict { focus, .. }
        | Self::Error { focus, .. }
        | Self::LargeExtract { focus } = self
        {
            *focus = (*focus as isize + offset).rem_euclid(len as isize) as usize;
        }
    }

    fn selected(&self) -> Option<Answer> {
        match self {
            Self::Conflict { focus, .. }
            | Self::Error { focus, .. }
            | Self::LargeExtract { focus } => Some(self.choices()[*focus].0),
            Self::Launcher(..) | Self::Run(..) | Self::Delete(..) | Self::Elevate { .. } => None,
        }
    }
}

pub(super) fn sheet(layout: Layout) -> Rect {
    Modal::centered(layout.dialog, 600, 210)
}

impl App {
    pub(in crate::app) fn confirm_empty_trash(&mut self) {
        if !self.sidebar.can_empty_trash() {
            return;
        }

        self.ops.confirmation = Some(Dialog::empty_trash());
        self.ops.sheet = true;
        self.operation_damage();
    }

    pub(in super::super) fn operation_key(&mut self, event: KeyEvent) -> bool {
        if self.compress_key(event) {
            return true;
        }

        if self.extract_key(event) {
            return true;
        }

        if self.ops.name.is_some() {
            return self.name_key(event);
        }

        if !self.ops.sheet {
            return false;
        }

        if let Some(confirm) = self.ops.confirmation.as_mut().and_then(Dialog::confirm_mut) {
            if let Some(decision) = confirm.key(event.key) {
                self.confirmation_decision(decision);
            }
        } else if event.sym == bindings::ESC {
            self.hide_operation_sheet();
        } else if let Some(dialog) = self.ops.dialog.as_mut() {
            match event.sym {
                sym if event.mods.reverse_tab(sym) => dialog.focus(-1),
                bindings::LEFT => dialog.focus(-1),
                bindings::TAB | bindings::RIGHT => dialog.focus(1),
                32 if let Dialog::Conflict { all, details, .. } = dialog
                    && details.other_conflicts > 0 =>
                {
                    *all = !*all
                }

                32 if let Dialog::Error {
                    all,
                    elevate: Some(_),
                    ..
                } = dialog =>
                {
                    *all = !*all
                }

                symbol => {
                    let answer = match symbol {
                        bindings::ENTER => dialog.selected(),
                        115 => Some(Answer::Skip),
                        107 => Some(Answer::Keep),
                        109 => Some(Answer::Merge),
                        114 if matches!(dialog, Dialog::Error { .. }) => Some(Answer::Retry),
                        114 => Some(Answer::Replace),
                        _ => None,
                    };

                    if let Some(answer) = answer
                        && dialog.choices().iter().any(|&(choice, _)| choice == answer)
                    {
                        let all = dialog.all();
                        self.resume_operation(answer, all);
                    }
                }
            }
        }

        self.ops.sync_ring();
        self.operation_damage();

        true
    }

    pub(in super::super) fn operation_click(&mut self, x: i32, y: i32) -> bool {
        if self.compress_click(x, y) {
            return true;
        }

        if self.extract_click(x, y) {
            return true;
        }

        if self.ops.pill_hit(self.layout, x, y) {
            if self.ops.sheet {
                self.hide_operation_sheet();
            } else {
                self.ops.sheet = true;
                self.operation_damage();
            }
            return true;
        }

        if !self.ops.sheet {
            return false;
        }

        let card = self
            .ops
            .dialog_card(self.layout, &mut self.text)
            .unwrap_or_else(|| sheet(self.layout));

        match self.ops.confirmation.as_mut().or(self.ops.dialog.as_mut()) {
            Some(
                Dialog::Launcher(_, confirm)
                | Dialog::Run(_, _, confirm)
                | Dialog::Delete(_, _, confirm)
                | Dialog::Elevate { confirm, .. },
            ) => {
                if let Some(decision) = confirm.hit(x, y, confirm.footer(card)) {
                    self.confirmation_decision(decision);
                }
            }
            Some(Dialog::Error {
                all,
                elevate: Some(_),
                ..
            }) if checkbox(card).contains(x, y) => *all = !*all,
            Some(Dialog::Conflict { all, details, .. })
                if details.other_conflicts > 0 && checkbox(card).contains(x, y) =>
            {
                *all = !*all
            }

            Some(dialog) => {
                let choices = dialog.choices();
                let hit = modal::answers(card, dialog)
                    .iter()
                    .position(|rect| rect.contains(x, y));

                if let Some(index) = hit {
                    let answer = choices[index].0;
                    let all = dialog.all();
                    self.resume_operation(answer, all);
                }
            }
            None if modal::cancel_progress(card).contains(x, y)
                && let Some(active) = &self.ops.active =>
            {
                active.progress.cancel();
                self.hide_operation_sheet();
            }

            None => self.hide_operation_sheet(),
        }

        self.operation_damage();

        true
    }

    fn confirmation_decision(&mut self, decision: Decision) {
        let dialog = self.ops.confirmation.take();
        self.ops.sheet = self.ops.paused.is_some();

        if decision == Decision::Accept {
            match dialog {
                Some(Dialog::Launcher(entry, _)) => {
                    self.launch_application(&entry.id, entry.terminal, entry.argv, entry.directory)
                }
                Some(Dialog::Run(path, stamp, _)) => self.run_file(&path, stamp),
                Some(Dialog::Delete(_, job, _)) => {
                    self.enqueue(*job);
                }
                Some(Dialog::Elevate { batch, .. }) => {
                    let answer = if batch {
                        Answer::ElevateAll
                    } else {
                        Answer::Elevate
                    };
                    self.apply_answer(answer, None);
                }
                _ => {}
            }
        }
    }
}
