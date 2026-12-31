pub use files_dialogs::flash::{Dialog, Flash, ROWS, Step, TargetHit};

use std::path::PathBuf;

use files_app_state::{App, Host};
use files_menu::bindings;
use stilra_app::{
    ui::widgets::{ConfirmDialog, Decision},
    wl::KeyEvent,
};
use stilra_udisks::flash::{Session, Update};

pub trait FlashImpl {
    fn start_flash(&mut self, path: PathBuf);
    fn finish_flash_on_close(&mut self) -> bool;
    fn flash_update(&mut self);
    fn flash_key(&mut self, event: KeyEvent) -> bool;
    fn flash_scroll(&mut self, delta: f64) -> bool;
    fn flash_click(&mut self, primary: bool, x: i32, y: i32) -> bool;
}

trait Local {
    fn refresh_flash(&mut self);
    fn flash_decide(&mut self, decision: Decision);
}

impl<D: Host> FlashImpl for App<D> {
    fn start_flash(&mut self, path: PathBuf) {
        let Some(wake) = self.flash.wake.clone() else {
            return;
        };

        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();

        match Session::start(path, wake) {
            Ok(session) => {
                self.flash.dialog = Some(Dialog {
                    session,
                    name,
                    size: None,
                    targets: Vec::new(),
                    selected: None,
                    first: 0,
                    step: Step::Pick,
                    buttons: ConfirmDialog::new(),
                });
                self.refresh_flash();
            }
            Err(error) => self.report(format!("Could not open flash dialog: {error}")),
        }
    }

    fn finish_flash_on_close(&mut self) -> bool {
        self.flash_decide(Decision::Cancel);
        self.flash
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.step.waiting_for_ack())
    }

    fn flash_update(&mut self) {
        let Some(dialog) = &mut self.flash.dialog else {
            return;
        };

        let updates: Vec<_> = dialog.session.updates().collect();

        if updates.is_empty() {
            return;
        }

        for update in updates {
            dialog.update(update, |args| self.trace.emit(args));
        }

        self.refresh_flash();
    }

    fn flash_key(&mut self, event: KeyEvent) -> bool {
        let Some(dialog) = &mut self.flash.dialog else {
            return false;
        };

        if matches!(dialog.step, Step::Pick) && matches!(event.sym, bindings::UP | bindings::DOWN) {
            dialog.move_selection(event.sym == bindings::DOWN);
        } else if let Some(decision) = dialog.buttons.key(event.key) {
            self.flash_decide(decision);
        }

        self.refresh_flash();

        true
    }

    fn flash_scroll(&mut self, delta: f64) -> bool {
        let Some(dialog) = &mut self.flash.dialog else {
            return false;
        };

        if matches!(dialog.step, Step::Pick) && delta != 0.0 {
            if delta < 0.0 {
                dialog.first = dialog.first.saturating_sub(1);
            } else {
                dialog.first = (dialog.first + 1).min(dialog.targets.len().saturating_sub(ROWS));
            }

            self.refresh_flash();
        }

        true
    }

    fn flash_click(&mut self, primary: bool, x: i32, y: i32) -> bool {
        if !self.flash.open() {
            return false;
        }

        if primary && let Some(target) = self.flash.pointer_target(self.layout, x, y) {
            match target {
                TargetHit::Drive(index) => {
                    if let Some(dialog) = &mut self.flash.dialog {
                        dialog.select(index);
                    }
                }
                TargetHit::Pick(choice) | TargetHit::Confirm(choice) | TargetHit::Done(choice) => {
                    self.flash_decide(choice);
                }
                TargetHit::Cancel => self.flash_decide(Decision::Cancel),
            }
            self.refresh_flash();
        }

        true
    }
}

impl<D: Host> Local for App<D> {
    fn refresh_flash(&mut self) {
        self.damage.add(self.layout.full);
        self.refresh_main_feedback();
    }

    fn flash_decide(&mut self, decision: Decision) {
        let Some(dialog) = &mut self.flash.dialog else {
            return;
        };

        if decision == Decision::Cancel {
            if !dialog.step.cancel_writer(|| dialog.session.cancel()) {
                if matches!(dialog.step, Step::Confirm(_)) {
                    dialog.step = Step::Pick;
                    dialog.buttons = ConfirmDialog::new();
                } else {
                    self.flash.dialog = None;
                }
            }
            return;
        }

        match &dialog.step {
            Step::Pick if let Some(target) = &dialog.selected => {
                dialog.step = Step::Confirm(target.clone());
                dialog.buttons = ConfirmDialog::new().destructive();
                self.trace.emit(format_args!("files-flash-confirm"));
            }
            Step::Pick => self.trace.emit(format_args!("files-flash-disabled")),
            Step::Confirm(target) if dialog.targets.contains(target) => {
                match dialog.session.flash(target.clone()) {
                    Ok(()) => {
                        dialog.step = Step::Active(target.clone(), None);
                        dialog.buttons = ConfirmDialog::new();
                    }
                    Err(error) => dialog.update(Update::Unavailable(error.to_string()), |args| {
                        self.trace.emit(args)
                    }),
                }
            }
            Step::Finished(Some(target), _) if dialog.can_eject(target) => {
                match dialog.session.eject(target.clone()) {
                    Ok(()) => {
                        dialog.step = Step::Ejecting(target.clone());
                        dialog.buttons = ConfirmDialog::new();
                    }
                    Err(error) => dialog.update(Update::Unavailable(error.to_string()), |args| {
                        self.trace.emit(args)
                    }),
                }
            }
            _ => {}
        }
    }
}
