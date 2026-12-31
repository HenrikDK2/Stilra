pub mod paint;
pub mod pointer;
pub mod sheet;
pub mod step;

pub use pointer::TargetHit;
pub use sheet::{card, target_row};
pub use step::Step;

use std::{fmt, sync::Arc};

use stilra_app::ui::widgets::{ConfirmDialog, Decision};
use stilra_sys::eventfd::EventFd;
use stilra_udisks::flash::{Progress, Session, Target, Update};

use crate::layout::Layout;

pub const ROWS: usize = 3;

#[derive(Default)]
pub struct Flash {
    pub wake: Option<Arc<EventFd>>,
    pub dialog: Option<Dialog>,
}

pub struct Dialog {
    pub session: Session,
    pub name: String,
    pub size: Option<u64>,
    pub targets: Vec<Target>,
    pub selected: Option<Target>,
    pub first: usize,
    pub step: Step,
    pub buttons: ConfirmDialog,
}

impl Flash {
    pub fn open(&self) -> bool {
        self.dialog.is_some()
    }
}

impl Dialog {
    pub fn select(&mut self, index: usize) {
        if let Some(target) = self.targets.get(index).filter(|target| self.fits(target)) {
            self.selected = Some(target.clone());
        }
    }

    pub fn fits(&self, target: &Target) -> bool {
        self.size.is_some_and(|size| size <= target.size)
    }

    pub fn can_eject(&self, target: &Target) -> bool {
        self.targets
            .iter()
            .any(|current| current.same_drive(target) && current.can_eject())
    }

    pub fn move_selection(&mut self, down: bool) {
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

    pub fn update(&mut self, update: Update, mut trace: impl FnMut(fmt::Arguments<'_>)) {
        match update {
            Update::ImageReady(size) => {
                self.size = Some(size);
                trace(format_args!("files-flash-image bytes={size}"));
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

                trace(format_args!(
                    "files-flash-targets count={}",
                    self.targets.len()
                ));
            }
            Update::Progress(progress) => {
                if let Step::Active(_, current) = &mut self.step {
                    *current = Some(progress);
                }

                trace(format_args!(
                    "files-flash-progress verify={} bytes={}",
                    progress.verifying, progress.bytes
                ));
            }
            Update::Done => self.finish("Done".into(), trace),
            Update::Ejected => {
                self.step = Step::Finished(None, "Drive ejected".into());
                trace(format_args!("files-flash-ejected"));
            }
            Update::Unavailable(error) => {
                self.targets.clear();
                self.selected = None;
                self.step = Step::Pick;
                self.finish(format!("Failed: {error}"), trace);
            }
            Update::Failed(error) => self.finish(format!("Failed: {error}"), trace),
            Update::Cancelled => self.finish("Cancelled".into(), trace),
        }
    }

    fn finish(&mut self, label: String, mut trace: impl FnMut(fmt::Arguments<'_>)) {
        trace(format_args!("files-flash-result {label}"));
        self.step.finish(label);
        self.buttons = ConfirmDialog::new();
    }
}
