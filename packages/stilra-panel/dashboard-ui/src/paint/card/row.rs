//! One row of a detail card's list.

use super::{IconKind, Painter, Rect, Row, State, Style, TextStyle};
use panel_dashboard::details::Kind;
use stilra_ui::widgets::{Button, Row as ChoiceRow};

/// A list row's position among the rows and on screen.
#[derive(Clone, Copy)]
pub(super) struct RowSlot {
    pub index: usize,
    pub rect: Rect,
}

/// Pointer and keyboard feedback of one list row.
#[derive(Clone, Copy)]
pub(super) struct RowFeedback {
    pub tint: f32,
    pub focused: bool,
}

/// One list row: icon, label, and a note, lock or check at the right end.
pub(super) fn card_row<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    slot: RowSlot,
    row: &Row,
    feedback: RowFeedback,
    trust: bool,
) {
    let RowSlot { index, rect } = slot;
    let RowFeedback { tint, focused } = feedback;
    let theme = content.theme;

    if panel_dashboard::drawer::trust(row) {
        Button::new(rect.inset(3), &row.label)
            .kind(stilra_ui::widgets::Kind::Plain)
            .pointer_tint(tint)
            .paint(
                &mut painter.widgets(content.text, theme),
                State {
                    focus: focused,
                    ..State::default()
                },
            );
        return;
    }

    let text = |left: i32, right: i32| {
        Rect::new(
            rect.x + left,
            rect.y,
            rect.width - left - right,
            rect.height,
        )
    };

    match row.kind {
        Kind::Section => {
            let area = text(6, 6);

            painter.widgets(content.text, theme).label_left(
                &row.label,
                Style::Caption,
                area,
                theme.text3,
            );
            return;
        }
        Kind::Text => {
            painter.widgets(content.text, theme).label_left(
                &row.label,
                TextStyle::new(14, 400),
                text(6, 6),
                theme.text2,
            );
            return;
        }
        Kind::Property => return,
        // Painted by their own row painters.
        Kind::Level(..)
        | Kind::Notice { .. }
        | Kind::Line
        | Kind::Close
        | Kind::Button { .. }
        | Kind::Gap => return,
        Kind::Item => {}
    }

    ChoiceRow::choice(rect, &row.label, 200 + index % 24)
        .style(TextStyle::new(14, 400))
        .active(row.active)
        .highlight_active()
        .leading_icon(row.icon)
        .leading_badge(!matches!(row.icon, Some(IconKind::Wifi(_))))
        .trailing_icon(match row.icon {
            Some(IconKind::Wifi(_)) => Some(if row.secured {
                IconKind::Lock
            } else {
                IconKind::LockOpen
            }),
            _ => None,
        })
        .note(&row.note)
        .trailing_space(if trust { 64 } else { 0 })
        .pointer_tint(tint)
        .paint(
            &mut painter.widgets(content.text, theme),
            State {
                focus: focused,
                ..State::default()
            },
        );
}
