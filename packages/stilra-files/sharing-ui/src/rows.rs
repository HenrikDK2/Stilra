//! Row painters shared by the popover's lines.
use super::paint::{LABEL, choice};
use files_ops::devices::sharing::Access;
use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{CopyFeedback, Dropdown, PropertyRow, Row},
};

pub(super) fn icon_label(brush: &mut Brush, row: Rect, icon: IconKind, label: &str, width: i32) {
    Row::choice(row, label, 0)
        .style(LABEL)
        .leading_icon(Some(icon))
        .highlight_active()
        .trailing_space(width)
        .paint(brush, State::default());
}

/// The current local network and whether it is private.
pub(super) fn here_row(
    brush: &mut Brush,
    row: Rect,
    (name, private, wifi): (&str, bool, bool),
    (state, tint, width): (State, f32, i32),
) {
    let icon = if wifi {
        IconKind::Wifi(3)
    } else {
        IconKind::Ethernet
    };
    icon_label(brush, row, icon, name, width);
    let value = if private { "Private" } else { "Public" };
    dropdown(brush, row, value, (state, tint, width));
}

pub(super) fn dropdown(
    brush: &mut Brush,
    row: Rect,
    label: &str,
    (state, tint, width): (State, f32, i32),
) {
    let state = State {
        disabled: false,
        ..state
    };
    Dropdown::new(choice(row, width), 4)
        .in_menu(row)
        .paint_feedback(brush, label, state, Some(tint));
}

pub(super) fn device_row(
    brush: &mut Brush,
    row: Rect,
    (name, detail): (&str, &str),
    (value, state, tint, width): (&str, State, f32, i32),
) {
    Row::choice(row, name, 0)
        .style(Style::new(13, 400))
        .leading_icon(Some(IconKind::Monitor))
        .detail(detail)
        .trailing_space(width)
        .paint(brush, State::default());
    dropdown(brush, row, value, (state, tint, width));
}

/// A copyable value; Address stands out.
pub(super) fn property(
    brush: &mut Brush,
    (index, row): (usize, Rect),
    (icon, label, value): (IconKind, &str, &str),
    (state, copied): (State, Option<CopyFeedback>),
) {
    let mut property = PropertyRow::new(row, label, value, 200 + index).icon(icon);
    if label == "Address" {
        property = property
            .value_style(Style::new(14, 500))
            .ink(brush.theme.text1);
    }
    property
        .feedback(copied.unwrap_or(CopyFeedback::Idle))
        .paint(brush, state);
}

pub(super) fn secret_row(
    brush: &mut Brush,
    (index, row): (usize, Rect),
    secret: &str,
    (state, copied): (State, Option<CopyFeedback>),
) {
    let row = Rect {
        x: row.x + 16,
        width: row.width - 16,
        ..row
    };
    PropertyRow::new(row, "Password", secret, 200 + index)
        .icon(IconKind::Lock)
        .value_style(Style::mono(13))
        .feedback(copied.unwrap_or(CopyFeedback::Idle))
        .paint(brush, state);
}

/// The sign-in name to give a person.
pub(super) fn account_row(
    brush: &mut Brush,
    (index, row): (usize, Rect),
    account: &str,
    (state, copied): (State, Option<CopyFeedback>),
) {
    let row = Rect {
        x: row.x + 16,
        width: row.width - 16,
        ..row
    };
    PropertyRow::new(row, "Username", account, 200 + index)
        .icon(IconKind::Properties)
        .value_style(Style::mono(13))
        .feedback(copied.unwrap_or(CopyFeedback::Idle))
        .paint(brush, state);
}

/// One line per person: name, a quiet note and their permission.
pub(super) fn person(
    brush: &mut Brush,
    row: Rect,
    (name, note, access): (&str, &str, Access),
    (state, tint, width): (State, f32, i32),
) {
    let theme = brush.theme;
    let label = Rect::from_edges(row.x + 28, row.y, choice(row, width).x - 8, row.bottom());
    let ink = if note == "Blocked" {
        theme.text3
    } else {
        theme.text1
    };
    brush.label_left(name, LABEL, label, ink);
    let after = Rect {
        x: label.x + brush.text.measure(name, LABEL) + 10,
        ..label
    };
    brush.label_left(note, Style::new(12, 400), after, theme.text2);
    let value = if access == Access::ReadWrite {
        "Can edit"
    } else {
        "Can view"
    };
    dropdown(brush, row, value, (state, tint, width));
}
