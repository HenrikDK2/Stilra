mod paint;

use std::path::PathBuf;

use files_ops::fileops::{Answer, Details, Job, Kind};
use stilra_app::{
    ui::{
        Rect,
        widgets::{ConfirmDialog, Decision},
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
    Delete(Vec<PathBuf>, ConfirmDialog),
    Conflict {
        details: Box<Details>,
        all: bool,
        focus: usize,
    },
    Error {
        message: String,
        history: bool,
        focus: usize,
    },
}

impl Dialog {
    pub fn large_extract() -> Self {
        Self::LargeExtract { focus: 0 }
    }

    pub fn delete(paths: Vec<PathBuf>) -> Self {
        Self::Delete(paths, ConfirmDialog::new().destructive())
    }

    pub fn conflict(details: Box<Details>) -> Self {
        let focus = if details.replace_allowed
            && !details.folders()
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

    pub fn error(message: String, history: bool) -> Self {
        Self::Error {
            message,
            history,
            focus: 0,
        }
    }

    fn choices(&self) -> &'static [(Answer, &'static str)] {
        match self {
            Self::LargeExtract { .. } => {
                &[(Answer::Cancel, "Cancel"), (Answer::Proceed, "Extract")]
            }
            Self::Conflict { details, .. }
                if details.same_file || (!details.replace_allowed && !details.folders()) =>
            {
                &[(Answer::Skip, "Skip (S)"), (Answer::Keep, "Keep both (K)")]
            }

            Self::Conflict { details, .. } if details.folders() => &[
                (Answer::Skip, "Skip (S)"),
                (Answer::Keep, "Keep both (K)"),
                (Answer::Merge, "Merge (M)"),
            ],
            Self::Conflict { .. } => &[
                (Answer::Skip, "Skip (S)"),
                (Answer::Keep, "Keep both (K)"),
                (Answer::Replace, "Replace (R)"),
            ],
            Self::Error { history: true, .. } => {
                &[(Answer::Retry, "Retry (R)"), (Answer::Cancel, "Cancel")]
            }
            Self::Error { .. } => &[
                (Answer::Retry, "Retry (R)"),
                (Answer::Skip, "Skip (S)"),
                (Answer::Cancel, "Cancel"),
            ],
            Self::Delete(..) => &[],
        }
    }

    fn all(&self) -> Option<bool> {
        match self {
            Self::Conflict {
                all: true, details, ..
            } => Some(details.folders()),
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
            Self::Delete(..) => None,
        }
    }
}

pub(super) fn sheet(layout: Layout) -> Rect {
    let list = layout.list.area();
    let width = (list.width - 24).clamp(1, 600);

    Rect::new(
        list.x + (list.width - width) / 2,
        list.y + (list.height - 210) / 2,
        width,
        210,
    )
}

fn footer(card: Rect) -> Rect {
    Rect::new(card.x + 16, card.bottom() - 50, card.width - 32, 34)
}

fn checkbox(card: Rect) -> Rect {
    Rect::new(card.x + 16, card.y + 120, card.width - 32, 30)
}

fn choice_rect(footer: Rect, count: usize, index: usize) -> Rect {
    let stride = footer.width / count as i32;
    Rect::new(
        footer.x + stride * index as i32,
        footer.y,
        stride - 4,
        footer.height,
    )
}

impl App {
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

        if let Some(Dialog::Delete(_, confirm)) = self.ops.confirmation.as_mut() {
            if let Some(decision) = confirm.key(event.key) {
                self.delete_decision(decision);
            }
        } else if event.sym == bindings::ESC {
            self.hide_operation_sheet();
        } else if let Some(dialog) = self.ops.dialog.as_mut() {
            match event.sym {
                bindings::TAB | bindings::RIGHT => dialog.focus(1),
                bindings::LEFT => dialog.focus(-1),
                32 if let Dialog::Conflict { all, details, .. } = dialog
                    && details.other_conflicts > 0 =>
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

        if self
            .ops
            .pill(self.layout)
            .is_some_and(|pill| pill.contains(x, y))
        {
            self.ops.sheet = !self.ops.sheet;
            self.operation_damage();
            return true;
        }

        if !self.ops.sheet {
            return false;
        }

        let card = sheet(self.layout);

        match self.ops.confirmation.as_mut().or(self.ops.dialog.as_mut()) {
            Some(Dialog::Delete(_, confirm)) => {
                if let Some(decision) = confirm.hit(x, y, footer(card)) {
                    self.delete_decision(decision);
                }
            }
            Some(Dialog::Conflict { all, details, .. })
                if details.other_conflicts > 0 && checkbox(card).contains(x, y) =>
            {
                *all = !*all
            }

            Some(dialog) => {
                let choices = dialog.choices();

                if let Some((_, &(answer, _))) = choices.iter().enumerate().find(|(index, _)| {
                    choice_rect(footer(card), choices.len(), *index).contains(x, y)
                }) {
                    let all = dialog.all();
                    self.resume_operation(answer, all);
                }
            }
            None if footer(card).contains(x, y)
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

    fn delete_decision(&mut self, decision: Decision) {
        let dialog = self.ops.confirmation.take();
        self.ops.sheet = self.ops.paused.is_some();

        if decision == Decision::Accept
            && let Some(Dialog::Delete(paths, _)) = dialog
        {
            self.enqueue(Job::new(Kind::Delete, paths, None));
        }
    }
}
