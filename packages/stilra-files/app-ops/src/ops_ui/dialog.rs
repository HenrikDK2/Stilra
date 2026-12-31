pub mod confirm;

use files_app_state::{App, Host};
use files_dialogs::dialog::{Dialog, checkbox, modal, sheet};
use files_menu::bindings;
use files_ops::fileops::Answer;
use stilra_app::{ui::widgets::Decision, wl::KeyEvent};

use super::{
    OpsUiImpl,
    compress::input::CompressInputImpl,
    dialog::confirm::DialogConfirmImpl,
    extract::{ExtractImpl, keys::ExtractKeysImpl},
    names::NamesImpl,
    queue::QueueImpl,
};
use crate::open_with::OpenWithImpl;

pub trait OpsDialogImpl {
    fn confirm_empty_trash(&mut self);
    fn operation_key(&mut self, event: KeyEvent) -> bool;
    fn operation_click(&mut self, x: i32, y: i32) -> bool;
}

trait Local {
    fn confirmation_decision(&mut self, decision: Decision);
}

impl<D: Host> OpsDialogImpl for App<D> {
    fn confirm_empty_trash(&mut self) {
        if !self.sidebar.can_empty_trash() {
            return;
        }

        self.ops.confirmation = Some(Dialog::empty_trash());
        self.ops.sheet = true;
        self.operation_damage();
    }

    fn operation_key(&mut self, event: KeyEvent) -> bool {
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

    fn operation_click(&mut self, x: i32, y: i32) -> bool {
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
}

impl<D: Host> Local for App<D> {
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
