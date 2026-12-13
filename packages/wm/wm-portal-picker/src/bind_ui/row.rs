use super::{Areas, BindUi, Edit, GAP, Hit, REMOVE, ROW, STACKED, Zone, paint::BODY};
use crate::{bind::BindItem, trigger::Trigger};
use stilra_ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, Kind, Modal, Tooltip},
};

const INSETS: i32 = 64;
const MOD_WIDTH: i32 = 94;
const LABEL_GAP: i32 = 24;
const CONFLICT: &str = "Already in use";

impl BindUi {
    pub(super) fn modifiers_area(area: Rect) -> Rect {
        Rect::new(
            area.right() - 44 - MOD_WIDTH,
            area.center().1 - 16,
            MOD_WIDTH - 4,
            32,
        )
    }

    /// Keep a uniform pitch while scrolling or filtering. A single short
    /// command needs no second line.
    pub(super) fn row_height(&self, brush: &mut Brush, width: i32) -> i32 {
        let [item] = self.items.as_slice() else {
            return STACKED;
        };
        let remove = if self.manage { REMOVE + GAP } else { 0 };
        let content = width - INSETS - remove - MOD_WIDTH;
        let (_, width) = keycaps(brush, &description(item));
        if label_width(brush, item) + LABEL_GAP + width <= content {
            ROW
        } else {
            STACKED
        }
    }

    pub(super) fn paint_rows(&self, brush: &mut Brush, areas: &Areas, now: u64) {
        let theme = brush.theme;
        brush.frame(areas.rows, 10, theme.card, None);
        if self.matches.is_empty() {
            brush.label_at(
                "No shortcuts found",
                BODY,
                areas.rows.x + 16,
                areas.rows.center().1 - BODY.line() / 2,
                theme.text2,
            );
            return;
        }
        let mut overflow = None;
        for (row, index) in self.visible() {
            let item = &self.items[index];
            let area = self.trigger_area(areas, row - self.first);
            if row > self.first {
                brush.separator(Rect::new(area.x + 12, area.y, areas.rows.width - 24, 1));
            }
            brush.tint(
                area.inset(4),
                8,
                theme.hover,
                self.feedback.amount(Hit::Trigger(row), now),
            );
            let focused = row == self.row && self.zone == Zone::Rows && self.edit != Edit::Search;
            let edit = area.place(24, 24, 1.0, 0.5);
            let edit = Rect {
                x: edit.x - 12,
                ..edit
            };
            Button::glyph(edit, IconKind::Edit, 2, 18)
                .radius(6)
                .focus_gap(4)
                .paint(
                    brush,
                    State {
                        focus: focused,
                        ..State::default()
                    },
                );
            Button::new(Self::modifiers_area(area), "Modifiers")
                .kind(Kind::Secondary)
                .pointer_tint(self.feedback.amount(Hit::Modifiers(row), now))
                .paint(
                    brush,
                    State {
                        disabled: item.trigger.is_empty(),
                        ..State::default()
                    },
                );
            let content = Rect::new(
                area.x + 16,
                area.y,
                area.width - INSETS - MOD_WIDTH,
                area.height,
            );
            let label = paint_row(brush, content, item, focused && self.edit == Edit::Trigger);
            if self
                .feedback
                .hovered()
                .map_or(focused && self.nav == super::Navigation::Keyboard, |hit| {
                    hit == Hit::Trigger(row)
                })
            {
                overflow = Some((label, &item.description));
            }
            if self.manage {
                Button::new(self.remove_area(areas, row - self.first), "Remove")
                    .kind(Kind::Secondary)
                    .pointer_tint(self.feedback.amount(Hit::Remove(row), now))
                    .paint(
                        brush,
                        State {
                            disabled: item.trigger.is_empty(),
                            ..State::default()
                        },
                    );
            }
        }
        if let Some((label, text)) = overflow {
            let bounds = Rect::new(
                areas.rows.x,
                areas.rows.y - 100,
                areas.rows.width,
                areas.rows.height + 100,
            );
            Tooltip::new(text)
                .style(BODY)
                .overflow_name(brush, label, bounds);
        }
    }
}

fn description(item: &BindItem) -> String {
    if item.trigger.is_empty() {
        "Set shortcut".to_string()
    } else {
        Trigger::parse(&item.trigger)
            .map_or_else(|| "Invalid shortcut".to_owned(), |t| t.description)
    }
}

fn label_width(brush: &mut Brush, item: &BindItem) -> i32 {
    let scale = brush.painter.scale();
    let label = brush.text.measure(&item.description, BODY.scaled(scale));
    let conflict = if item.conflict {
        brush.text.measure(CONFLICT, Modal::BODY.scaled(scale))
    } else {
        0
    };
    scale.logical_ceil(label.max(conflict))
}

fn keycaps<'a>(brush: &mut Brush, trigger: &'a str) -> (Vec<(&'a str, i32)>, i32) {
    let scale = brush.painter.scale();
    let caps: Vec<_> = trigger
        .split('+')
        .map(|s| {
            let width = scale.logical_ceil(brush.text.measure(s, Modal::BODY.scaled(scale)));
            (s, (width + 16).max(28))
        })
        .collect();
    let width = caps.iter().map(|(_, width)| width).sum::<i32>() + (caps.len() as i32 - 1) * 6;
    (caps, width)
}

fn paint_row(brush: &mut Brush, area: Rect, item: &BindItem, capturing: bool) -> Rect {
    let theme = brush.theme;
    let trigger = description(item);
    let (caps, width) = keycaps(brush, &trigger);
    let stacked = label_width(brush, item) + LABEL_GAP + width > area.width;
    let (label, keys) = if stacked {
        let label = Rect::new(area.x, area.y + 12, area.width, 20);
        let keys = Rect::new(area.x, label.bottom() + 10, area.width, 28);
        (label, keys)
    } else {
        let label = Rect {
            width: area.width - width - LABEL_GAP,
            ..area
        };
        (label, area.place(width, 28, 1., 0.5))
    };
    let label = if item.conflict && stacked {
        let status = label.place(100, 20, 1., 0.);
        brush.label_right(CONFLICT, Modal::BODY, status, theme.danger);
        Rect {
            width: label.width - 108,
            ..label
        }
    } else if item.conflict {
        let first = label.place(label.width, 40, 0., 0.5);
        brush.label_left(
            CONFLICT,
            Modal::BODY,
            Rect {
                y: first.y + 20,
                height: 20,
                ..first
            },
            theme.danger,
        );
        Rect {
            height: 20,
            ..first
        }
    } else {
        label
    };
    brush.label_left(&item.description, BODY, label, theme.text1);
    if capturing {
        brush.label_right("Press keys…", Modal::BODY, keys, theme.accent);
    } else if item.trigger.is_empty() || width > keys.width {
        brush.label_right(&trigger, Modal::BODY, keys, theme.text2);
    } else {
        let mut x = keys.right() - width;
        for (name, width) in caps {
            let cap = Rect::new(x, keys.y, width, keys.height);
            brush.frame(cap, 6, theme.card, Some(theme.border));
            brush.label(name, Modal::BODY, cap, theme.text1);
            x += width + 6;
        }
    }
    label
}
