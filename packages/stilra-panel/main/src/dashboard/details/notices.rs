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
/// Most body lines rendered per notification entry in history.
const MAX_BODY_LINES: usize = 16;
/// Most UTF-8 bytes of notification body passed to the shaper per entry.
const MAX_BODY_BYTES: usize = 2048;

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

/// Truncate `body` to at most `MAX_BODY_BYTES` on a valid UTF-8 boundary so a huge
/// notification cannot stall the UI thread while shaping.
fn bounded_body(body: &str) -> &str {
    if body.len() <= MAX_BODY_BYTES {
        return body;
    }

    let mut end = MAX_BODY_BYTES;
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    &body[..end]
}

fn wrap_body(text: &mut Text, body: &str, width: i32) -> Vec<String> {
    if body.is_empty() {
        Vec::new()
    } else {
        text.wrap(bounded_body(body), BODY, width, MAX_BODY_LINES)
            .to_vec()
    }
}

fn entry_height(line_count: usize, has_actions: bool) -> i16 {
    let lines = i32::try_from(line_count)
        .unwrap_or(i32::MAX)
        .saturating_mul(LINE);
    HEAD.saturating_add(lines)
        .saturating_add(if has_actions { ACTIONS } else { 0 })
        .saturating_add(PAD)
        .clamp(0, i32::from(i16::MAX)) as i16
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

            let lines = wrap_body(text, &entry.body, tw);
            let mut actions: Vec<_> = entry
                .actions
                .iter()
                .filter(|action| entry.open && action.is_button())
                .collect();
            // The reply field opens under the selected row; keep it after the other buttons.
            actions.sort_by_key(|action| action.key == "inline-reply");

            let height = entry_height(lines.len(), !actions.is_empty());
            let mut head = row(
                entry.summary.clone(),
                None,
                Kind::Notice {
                    id: entry.id,
                    height,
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

            let mut x = 0i32;

            for (index, action) in actions.into_iter().enumerate() {
                let width = text
                    .measure(&action.label, BUTTON)
                    .saturating_add(2 * BUTTON_PAD)
                    .clamp(0, tw);

                let command = if action.key == "inline-reply" {
                    Action::Reply(entry.id)
                } else {
                    Action::Notify(entry.id, action.key.clone())
                };
                let kind = Kind::Button {
                    x: x.clamp(0, i32::from(i16::MAX)) as i16,
                    width: width.clamp(0, i32::from(i16::MAX)) as i16,
                    first: index == 0,
                };

                rows.push(row(action.label.clone(), Some(command), kind));
                x = x.saturating_add(width).saturating_add(BUTTON_GAP);
            }

            rows.push(row("", None, Kind::Gap));
        }
    });

    if notifications.history().len() > 1 {
        rows.push(row("Clear all", Some(Action::ClearAll), Kind::Item));
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_notification_body_wraps_within_line_and_height_bounds() {
        let mut text = Text::new("Inter", "monospace");
        let width = text_width(false);

        // Many newlines (would otherwise produce 10_000 lines and overflow i16 height).
        let many_lines = "line\n".repeat(10_000);
        let wrapped = wrap_body(&mut text, &many_lines, width);
        assert!(wrapped.len() <= MAX_BODY_LINES);
        let height = entry_height(wrapped.len(), true);
        assert!(height > 0 && height <= i16::MAX);

        // Single huge multi-byte UTF-8 paragraph without newlines.
        let huge_utf8 = "é".repeat(MAX_BODY_BYTES * 4);
        assert!(bounded_body(&huge_utf8).len() <= MAX_BODY_BYTES);
        let wrapped_utf8 = wrap_body(&mut text, &huge_utf8, width);
        assert!(wrapped_utf8.len() <= MAX_BODY_LINES);

        // Saturating height never wraps negative even on extreme line counts.
        assert_eq!(entry_height(usize::MAX, true), i16::MAX);
    }
}
