//! Notification history rows: one entry card per notification with its image, summary,
//! full body wrapped to the text column, action buttons and a Mark read button.
//!
//! Lines and button widths are measured at logical size when the rows are built, so the
//! card geometry, hit areas and every output scale use the same layout.

use super::{Action, Kind, Row};
use crate::services::Services;
use std::borrow::Cow;
use std::cell::RefCell;
use stilra_raster::IconKind;
use stilra_ui::{Text, text::Style};

/// Entry head: image, application name and summary.
pub const HEAD: i32 = 54;
/// One body line.
pub const LINE: i32 = 18;
/// Button line under the body.
pub const ACTIONS: i32 = 42;
/// Padding under the last line of an entry card.
const PAD: i32 = 12;
/// Bottom padding plus the space before the next entry.
pub const GAP: i32 = PAD + 8;
/// Start of the text column from the entry card's left edge.
pub const TEXT: i32 = 64;
/// Entry card inset from the popover edges; the header switch ends at the same inset.
pub const INSET: i32 = 16;
/// Space between the text column and the entry card's right edge.
pub const TEXT_END: i32 = 12;
pub const BODY: Style = Style::new(13, 400);
pub const BUTTON: Style = stilra_ui::widgets::BUTTON;
/// Horizontal padding inside an action button.
const BUTTON_PAD: i32 = 14;
const BUTTON_GAP: i32 = 8;

thread_local! {
    /// Shaper used only to measure body lines and button labels while building rows.
    static MEASURE: RefCell<Text> = RefCell::new(Text::new("Inter", "monospace"));
}

pub const APP_ICON_SIZE: i32 = 32;

/// Width of the text column inside an entry card.
fn text_width(has_art: bool) -> i32 {
    if has_art {
        crate::drawer::CONTENT_WIDTH - 2 * INSET - TEXT - TEXT_END
    } else {
        crate::drawer::CONTENT_WIDTH - 2 * INSET - INSET - TEXT_END
    }
}

fn row(label: impl Into<String>, action: Option<Action>, kind: Kind) -> Row {
    Row {
        label: label.into(),
        action,
        active: false,
        kind,
        icon: None,
        secured: false,
        note: Cow::Borrowed(""),
    }
}

/// Clear all is last in keyboard order but outside the scrolling list.
pub fn has_clear_all(options: &super::Options) -> bool {
    matches!(
        options.rows.last().and_then(|row| row.action.as_ref()),
        Some(Action::ClearAll)
    )
}

/// Entries newest first, then Clear all below two or more.
pub(super) fn rows(services: &Services, mut ready: impl FnMut(&str) -> bool) -> Vec<Row> {
    let notifications = services.media.notifications();
    let mut rows = Vec::new();

    MEASURE.with_borrow_mut(|text| {
        for entry in notifications.history() {
            let has_art = entry.image.is_some() || ready(&entry.app);
            let tw = text_width(has_art);

            let lines: Vec<String> = if entry.body.is_empty() {
                Vec::new()
            } else {
                text.wrap(&entry.body, BODY, tw, usize::MAX).to_vec()
            };
            let mut actions: Vec<_> = entry
                .actions
                .iter()
                .filter(|action| entry.open && action.is_button())
                .collect();
            // The reply field opens under the selected row; keep it after the other buttons.
            actions.sort_by_key(|action| action.key == "inline-reply");

            let height = HEAD
                + LINE * lines.len() as i32
                + if actions.is_empty() { 0 } else { ACTIONS }
                + PAD;
            let mut head = row(
                entry.summary.clone(),
                None,
                Kind::Notice {
                    id: entry.id,
                    height: height.min(i32::from(i16::MAX)) as i16,
                    has_art,
                },
            );
            head.note = Cow::Owned(entry.app.clone());
            head.icon = Some(IconKind::Bell);
            rows.push(head);
            rows.push(row(
                "Mark read",
                Some(Action::Dismiss(entry.id)),
                Kind::Close,
            ));
            rows.extend(lines.into_iter().map(|line| row(line, None, Kind::Line)));

            let mut x = 0;

            for (index, action) in actions.into_iter().enumerate() {
                let width = text.measure(&action.label, BUTTON) + 2 * BUTTON_PAD;

                let command = if action.key == "inline-reply" {
                    Action::Reply(entry.id)
                } else {
                    Action::Notify(entry.id, action.key.clone())
                };
                let kind = Kind::Button {
                    x: x.min(i32::from(i16::MAX)) as i16,
                    width: width.min(text_width(has_art)) as i16,
                    first: index == 0,
                };

                rows.push(row(action.label.clone(), Some(command), kind));
                x += width + BUTTON_GAP;
            }

            rows.push(row("", None, Kind::Gap));
        }
    });

    if notifications.history().len() > 1 {
        rows.push(row("Clear all", Some(Action::ClearAll), Kind::Item));
    }

    rows
}
