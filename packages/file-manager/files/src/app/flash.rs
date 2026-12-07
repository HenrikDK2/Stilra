mod paint;
mod pointer;

pub(super) use pointer::TargetHit;

use std::{path::PathBuf, sync::Arc};

use stilra_app::{
    Runtime,
    ui::widgets::{ConfirmDialog, Decision, DialogCard},
    wl::KeyEvent,
};

use stilra_sys::eventfd::EventFd;
use stilra_udisks::flash::{Progress, Session, Target, Update};

use super::{App, bindings, layout::Layout};

const ROWS: usize = 3;

#[derive(Default)]
pub(super) struct Flash {
    wake: Option<Arc<EventFd>>,
    dialog: Option<Dialog>,
}

struct Dialog {
    session: Session,
    name: String,
    size: Option<u64>,
    targets: Vec<Target>,
    selected: Option<Target>,
    first: usize,
    step: Step,
    buttons: ConfirmDialog,
}

enum Step {
    Pick,
    Confirm(Target),
    Active(Target, Option<Progress>),
    Cancelling,
    Finished(Option<Target>, String),
    Ejecting(Target),
}

impl Flash {
    pub fn open(&self) -> bool {
        self.dialog.is_some()
    }
}

impl App {
    pub(super) fn register_flash(
        &mut self,
        runtime: &mut Runtime<'_, Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let wake = Arc::new(EventFd::new(0, false)?);
        runtime.on_readable(wake.clone(), |app, wake| {
            wake.read()?;
            app.flash_update();
            Ok(true)
        })?;
        self.flash.wake = Some(wake);

        Ok(())
    }

    pub(super) fn start_flash(&mut self, path: PathBuf) {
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
                self.damage.add(self.layout.list.area());
            }
            Err(error) => self.report(format!("Could not open flash dialog: {error}")),
        }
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
            dialog.update(update, &self.trace);
        }

        self.damage.add(self.layout.list.area());
    }

    pub(super) fn flash_key(&mut self, event: KeyEvent) -> bool {
        let Some(dialog) = &mut self.flash.dialog else {
            return false;
        };

        if matches!(dialog.step, Step::Pick) && matches!(event.sym, bindings::UP | bindings::DOWN) {
            dialog.move_selection(event.sym == bindings::DOWN);
        } else if let Some(decision) = dialog.buttons.key(event.key) {
            self.flash_decide(decision);
        }

        self.damage.add(self.layout.list.area());

        true
    }

    pub(super) fn flash_scroll(&mut self, delta: f64) -> bool {
        let Some(dialog) = &mut self.flash.dialog else {
            return false;
        };

        if matches!(dialog.step, Step::Pick) && delta != 0.0 {
            if delta < 0.0 {
                dialog.first = dialog.first.saturating_sub(1);
            } else {
                dialog.first = (dialog.first + 1).min(dialog.targets.len().saturating_sub(ROWS));
            }

            self.damage.add(self.layout.list.area());
        }

        true
    }

    pub(super) fn flash_click(&mut self, primary: bool, x: i32, y: i32) -> bool {
        let Some(dialog) = &mut self.flash.dialog else {
            return false;
        };

        let card = card(self.layout);

        if primary {
            if matches!(dialog.step, Step::Active(..) | Step::Ejecting(_))
                && card.footer().contains(x, y)
            {
                self.flash_decide(Decision::Cancel);
            } else if let Some(decision) = dialog.buttons.hit(x, y, card.footer()) {
                self.flash_decide(decision);
            } else if matches!(dialog.step, Step::Pick)
                && let Some(row) = (0..ROWS).find(|&row| target_row(card, row).contains(x, y))
            {
                dialog.select(dialog.first + row);
            }

            self.damage.add(self.layout.list.area());
        }

        true
    }

    fn flash_decide(&mut self, decision: Decision) {
        let Some(dialog) = &mut self.flash.dialog else {
            return;
        };

        if decision == Decision::Cancel {
            match dialog.step {
                Step::Active(..) | Step::Ejecting(_) => {
                    dialog.session.cancel();
                    dialog.step = Step::Cancelling;
                }
                Step::Cancelling => {}
                Step::Confirm(_) => {
                    dialog.step = Step::Pick;
                    dialog.buttons = ConfirmDialog::new();
                }
                _ => self.flash.dialog = None,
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
                dialog.session.flash(target.clone());
                dialog.step = Step::Active(target.clone(), None);
                dialog.buttons = ConfirmDialog::new();
            }
            Step::Finished(Some(target), _) if dialog.can_eject(target) => {
                dialog.session.eject(target.clone());
                dialog.step = Step::Ejecting(target.clone());
                dialog.buttons = ConfirmDialog::new();
            }
            _ => {}
        }
    }
}

impl Dialog {
    fn select(&mut self, index: usize) {
        if let Some(target) = self.targets.get(index).filter(|target| self.fits(target)) {
            self.selected = Some(target.clone());
        }
    }

    fn fits(&self, target: &Target) -> bool {
        self.size.is_some_and(|size| size <= target.size)
    }

    fn can_eject(&self, target: &Target) -> bool {
        self.targets
            .iter()
            .any(|current| current.same_drive(target) && current.can_eject())
    }

    fn move_selection(&mut self, down: bool) {
        let current = self
            .selected
            .as_ref()
            .and_then(|target| self.targets.iter().position(|row| row == target));

        let next = if down {
            (current.map_or(0, |index| index + 1)..self.targets.len())
                .find(|&index| self.fits(&self.targets[index]))
        } else {
            (0..current.unwrap_or(self.targets.len()))
                .rev()
                .find(|&index| self.fits(&self.targets[index]))
        };

        if let Some(index) = next {
            self.first = self.first.clamp(index.saturating_sub(ROWS - 1), index);
            self.select(index);
        }
    }

    fn update(&mut self, update: Update, trace: &super::Trace) {
        match update {
            Update::ImageReady(size) => {
                self.size = Some(size);
                trace.emit(format_args!("files-flash-image bytes={size}"));
            }
            Update::Targets(targets) => {
                self.targets = targets;
                self.first = self.first.min(self.targets.len().saturating_sub(ROWS));

                if self
                    .selected
                    .as_ref()
                    .is_some_and(|target| !self.targets.contains(target))
                {
                    self.selected = None;
                }

                trace.emit(format_args!(
                    "files-flash-targets count={}",
                    self.targets.len()
                ));
            }
            Update::Progress(progress) => {
                if let Step::Active(_, current) = &mut self.step {
                    *current = Some(progress);
                }

                trace.emit(format_args!(
                    "files-flash-progress verify={} bytes={}",
                    progress.verifying, progress.bytes
                ));
            }
            Update::Done => self.finish("Done".into(), trace),
            Update::Ejected => {
                self.step = Step::Finished(None, "Drive ejected".into());
                trace.emit(format_args!("files-flash-ejected"));
            }
            Update::Failed(error) => self.finish(format!("Failed: {error}"), trace),
            Update::Cancelled => self.finish("Cancelled".into(), trace),
        }
    }

    fn finish(&mut self, label: String, trace: &super::Trace) {
        let target = match &self.step {
            Step::Active(target, _) | Step::Ejecting(target) => Some(target.clone()),
            _ => None,
        };

        trace.emit(format_args!("files-flash-result {label}"));
        self.step = Step::Finished(target, label);
        self.buttons = ConfirmDialog::new();
    }
}

fn card(layout: Layout) -> DialogCard {
    DialogCard::centered(layout.list.area(), 520, 322)
}

fn target_row(card: DialogCard, index: usize) -> stilra_app::ui::Rect {
    card.row(101 + index as i32 * 46, 42)
}
