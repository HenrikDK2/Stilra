//! Operation sheets on the shared [`Modal`]: content-sized frosted card,
//! leading title, stacked content and one trailing action row.

use files_ops::fileops::Kind as OperationKind;
use stilra_app::ui::{
    Rect, Text,
    widgets::{DialogCard, Modal},
};

use super::{Dialog, Layout, Operations};

/// File name line of a conflict, then one line each for Existing and Incoming.
const NAME: i32 = 24;
const ROW: i32 = 28;
/// Checkbox row at the bottom of the content.
const CHECK: i32 = 32;
const GAP: i32 = 8;
const MAX_BODY: usize = 3;
pub(super) const MAX_DETAIL: usize = 4;
const MAX_HINT: usize = 2;
const PROGRESS: i32 = 34;
pub(super) const CANCEL_PROGRESS: &str = "Cancel operation";
pub(super) const LARGE_EXTRACT: &str =
    "Expanded size exceeds 1 GiB and is over 1,000 times the archive size.";

/// Which part of a modal a surface draws: everything on the main surface when
/// no glass layer exists, else the scrim there and the card on the glass layer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Layer {
    All,
    Scrim,
    Card,
}

impl Layer {
    pub(in crate::app) fn scrim(self) -> bool {
        self != Self::Card
    }

    pub(in crate::app) fn card(self) -> bool {
        self != Self::Scrim
    }
}

pub(super) fn elevate_hint(kind: OperationKind) -> &'static str {
    if kind == OperationKind::Trash {
        "Administrator rights cannot move it to Trash; they delete it permanently."
    } else {
        "Administrator rights can delete it permanently."
    }
}

impl Dialog {
    pub(super) fn title(&self) -> &'static str {
        match self {
            Self::LargeExtract { .. } => "Extract a large archive?",
            Self::Conflict { .. } => "Name already in use",
            Self::Error { .. } => "File operation stopped",
            Self::Delete(..) | Self::Elevate { .. } => "",
        }
    }

    pub(super) fn labels(&self) -> Vec<&'static str> {
        self.choices().iter().map(|&(_, label)| label).collect()
    }
}

/// Modal laid out in an already sized sheet `card` (global or surface-local).
pub(super) fn modal(card: DialogCard) -> Modal {
    Modal::at(card.bounds(), 1)
}

pub(super) fn answers(card: DialogCard, dialog: &Dialog) -> Vec<Rect> {
    modal(card).action_row(&dialog.labels())
}

/// The "apply to all" checkbox row, last in the content.
pub(in crate::app) fn checkbox(card: DialogCard) -> Rect {
    let content = modal(card).content();

    Rect::new(content.x, content.bottom() - CHECK, content.width, CHECK)
}

pub(super) fn cancel_progress(card: DialogCard) -> Rect {
    modal(card).action_row(&[CANCEL_PROGRESS])[0]
}

fn wrapped(text: &mut Text, body: &str, width: i32, max_lines: usize) -> i32 {
    let width = Modal::wrap_width(width);

    text.wrap(body, Modal::BODY, width, max_lines).len() as i32
}

impl Operations {
    /// The sheet's card in the file list `area`, sized to what it shows.
    pub(super) fn sheet_modal(&self, area: Rect, text: &mut Text) -> Modal {
        let dialog = self.visible_dialog();
        let width = dialog.map_or(Modal::WIDTH, |dialog| Modal::width_for(&dialog.labels()));
        let inner = Modal::inner(width);

        let content = match dialog {
            Some(Dialog::LargeExtract { .. }) => {
                wrapped(text, LARGE_EXTRACT, inner, MAX_BODY) * Modal::BODY_LINE
            }
            Some(Dialog::Conflict { details, .. }) => {
                let check = if details.other_conflicts > 0 {
                    GAP + CHECK
                } else {
                    0
                };

                NAME + GAP + 2 * ROW + check
            }
            Some(Dialog::Error {
                human,
                message,
                elevate,
                ..
            }) => {
                let human = wrapped(text, human, inner, MAX_BODY) * Modal::BODY_LINE;
                let raw = Modal::detail_lines(text, message, inner, MAX_DETAIL);
                let elevated = elevate.map_or(0, |kind| {
                    let hint = Modal::detail_lines(text, elevate_hint(kind), inner, MAX_HINT);

                    GAP + hint * Modal::DETAIL_LINE + GAP + CHECK
                });

                human + GAP / 2 + raw * Modal::DETAIL_LINE + elevated
            }
            Some(Dialog::Delete(..) | Dialog::Elevate { .. }) | None => PROGRESS,
        };

        Modal::new(area, width, 1, content)
    }
}

/// Conflict content rows: file name, Existing, Incoming.
pub(super) fn conflict_rows(card: DialogCard) -> [Rect; 3] {
    let content = modal(card).content();
    let row = |y, height| Rect::new(content.x, y, content.width, height);
    let existing = content.y + NAME + GAP;

    [
        row(content.y, NAME),
        row(existing, ROW),
        row(existing + ROW, ROW),
    ]
}

pub(super) fn progress_row(card: DialogCard) -> Rect {
    let content = modal(card).content();

    Rect::new(content.x, content.y, content.width, 20)
}

pub(super) const DETAIL_GAP: i32 = GAP / 2;
pub(super) const HINT_GAP: i32 = GAP;

impl Operations {
    pub(in crate::app) fn dialog_card(
        &self,
        layout: Layout,
        text: &mut Text,
    ) -> Option<DialogCard> {
        if !self.sheet {
            return None;
        }

        let area = layout.list.area();

        // Every sheet is one content-sized modal on the frosted dialog surface.
        match self.visible_dialog() {
            Some(dialog @ (Dialog::Delete(..) | Dialog::Elevate { .. })) => {
                let (confirm, title, body, _) = dialog.confirmation()?;
                Some(confirm.card(text, area, title, &body))
            }
            _ => Some(self.sheet_modal(area, text).card()),
        }
    }
}
