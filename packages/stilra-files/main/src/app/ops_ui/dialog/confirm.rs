use std::path::PathBuf;

use files_dialogs::dialog::Dialog;
use files_ops::fileops::Answer;
use stilra_app::ui::{IconKind, widgets::ConfirmDialog};

use super::super::App;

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
            let stamp = match Self::stamp_run_target(&path) {
                Ok(stamp) => stamp,
                Err(error) => {
                    self.report(error.to_string());
                    return;
                }
            };
            self.ops.confirmation = Some(Dialog::Run(
                path,
                stamp,
                ConfirmDialog::new().icon(IconKind::Run),
            ));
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
            self.resume_job(job);
            self.operation_damage();
        }
    }
}
