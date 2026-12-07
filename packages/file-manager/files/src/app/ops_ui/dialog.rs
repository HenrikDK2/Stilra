mod paint;
mod pointer;

pub(in crate::app) use pointer::Target;

use std::{borrow::Cow, path::PathBuf};

use files_ops::fileops::{Answer, Details, Job, Kind};
use stilra_app::{
    ui::{
        Rect, Text,
        widgets::{ButtonStrip, ConfirmDialog, Decision, DialogCard},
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
    Delete(Kind, Vec<PathBuf>, ConfirmDialog),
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
        Self::Delete(Kind::Delete, paths, ConfirmDialog::new().destructive())
    }

    pub fn empty_trash() -> Self {
        Self::Delete(
            Kind::EmptyTrash,
            Vec::new(),
            ConfirmDialog::new().destructive().roomy(),
        )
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

pub(super) fn sheet(layout: Layout) -> DialogCard {
    DialogCard::centered(layout.list.area(), 600, 210)
}

fn delete_content(kind: Kind, count: usize) -> (&'static str, Cow<'static, str>, &'static str) {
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
        "Delete permanently",
    )
}

impl Operations {
    pub(in crate::app) fn dialog_card(
        &self,
        layout: Layout,
        text: &mut Text,
    ) -> Option<DialogCard> {
        if !self.sheet {
            return None;
        }

        match self.visible_dialog()? {
            Dialog::Delete(kind, paths, confirm) => {
                let (title, body, _) = delete_content(*kind, paths.len());
                Some(confirm.card(text, layout.list.area(), title, &body))
            }
            Dialog::Conflict { .. } => Some(DialogCard::centered(layout.list.area(), 420, 210)),
            _ => None,
        }
    }
}

fn actions(card: DialogCard, dialog: &Dialog) -> ButtonStrip {
    let buttons = ButtonStrip::new(card.footer(), dialog.choices().len());

    if matches!(dialog, Dialog::Conflict { .. }) {
        buttons.trailing(114)
    } else {
        buttons
    }
}

fn checkbox(card: DialogCard) -> Rect {
    card.row(120, 30)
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

        if let Some(Dialog::Delete(_, _, confirm)) = self.ops.confirmation.as_mut() {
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

        let card = self
            .ops
            .dialog_card(self.layout, &mut self.text)
            .unwrap_or_else(|| sheet(self.layout));

        match self.ops.confirmation.as_mut().or(self.ops.dialog.as_mut()) {
            Some(Dialog::Delete(_, _, confirm)) => {
                if let Some(decision) = confirm.hit(x, y, confirm.footer(card)) {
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

                if let Some(index) = actions(card, dialog).hit(x, y) {
                    let answer = choices[index].0;
                    let all = dialog.all();
                    self.resume_operation(answer, all);
                }
            }
            None if card.footer().contains(x, y)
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
            && let Some(Dialog::Delete(kind, paths, _)) = dialog
        {
            self.enqueue(Job::new(kind, paths, None));
        }
    }
}
