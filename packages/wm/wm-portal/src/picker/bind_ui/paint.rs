use super::{Areas, BindUi, Edit, Hit, Zone};
use crate::{
    picker::ui::{
        painter::{Painter, State},
        widgets::{Kind, SMALL},
    },
    shortcuts::trigger::Trigger,
};

use stilra_ui::{
    Rect,
    interact::State as RowState,
    widgets::{Modal, Row as UiRow},
};

impl BindUi {
    pub fn paint(
        &self,
        painter: &mut Painter<'_>,
        width: i32,
        height: i32,
        keyboard: bool,
        now: u64,
    ) {
        let backdrop = Rect::new(0, 0, width, height);
        let title = self.title();
        let modal = Modal::fit(painter.text, backdrop, &title, self.content_height());
        self.modal.set(Some(modal));
        modal.paint(&mut painter.brush(), &title);

        let Some(areas) = self.areas() else {
            return;
        };

        if let Some(search) = areas.search {
            self.paint_search(painter, search, keyboard);
        }

        self.paint_rows(painter, &areas, now);

        if !self.manage {
            self.paint_remember(painter, &areas, now);
        }

        self.paint_buttons(painter, &areas, now);
    }

    fn paint_search(&self, painter: &mut Painter<'_>, search: Rect, keyboard: bool) {
        stilra_ui::widgets::TextField::new(search)
            .rounded(8, 12)
            .style(SMALL)
            .placeholder("Search shortcuts")
            .paint(
                &mut painter.brush(),
                &self.query,
                keyboard && self.edit == Edit::Search,
            );
    }

    fn paint_remember(&self, painter: &mut Painter<'_>, areas: &Areas, now: u64) {
        // List row: label leading, switch on the trigger column's edge.
        let area = areas.remember;
        let tint = self.feedback.amount(Hit::Remember, now);
        let fill = painter.theme.card;
        painter.brush().tint(area.inset(-2), 7, fill, tint);
        let toggle = Rect::new(area.right() - 36, area.y + (area.height - 20) / 2, 36, 20);
        painter.toggle(toggle, self.remember, State::default());
        let text2 = painter.theme.text2;
        painter
            .brush()
            .label_left("Remember this choice", Modal::BODY, area, text2);
    }

    fn paint_buttons(&self, painter: &mut Painter<'_>, areas: &Areas, now: u64) {
        let deny = State {
            focus: self.zone == Zone::Deny,
            ..State::default()
        };

        let allow = State {
            focus: self.zone == Zone::Allow,
            ..State::default()
        };

        painter.button_feedback(
            areas.deny,
            if self.manage { "Cancel" } else { "Deny" },
            Kind::Secondary,
            deny,
            self.feedback.amount(Hit::Deny, now),
        );
        painter.button_feedback(
            areas.allow,
            if self.manage { "Save" } else { "Allow" },
            Kind::Primary,
            allow,
            self.feedback.amount(Hit::Allow, now),
        );
    }

    fn paint_rows(&self, painter: &mut Painter<'_>, areas: &Areas, now: u64) {
        let theme = painter.theme;

        if self.matches.is_empty() {
            painter.label(
                "No shortcuts found",
                SMALL,
                areas.rows.x,
                areas.rows.y + 12,
                theme.text2,
            );
        }

        for (row, index) in self.visible() {
            let item = &self.items[index];
            let area = self.trigger_area(areas, row - self.first);
            let text_width = area.x - areas.rows.x - 16;
            let cell = Rect::new(areas.rows.x - 2, area.y - 4, text_width + 2, 40);
            let mut brush = painter.brush();

            let entry = UiRow::new(cell, &item.description).style(Modal::BODY);

            if item.conflict {
                let lines = Rect::new(cell.x, cell.y + 2, cell.width, 36);
                let taken = "Taken by wm or another app";
                let conflict = UiRow::new(lines, &item.description)
                    .style(Modal::BODY)
                    .detail(taken)
                    .detail_style(SMALL)
                    .detail_ink(theme.danger);
                conflict.paint(&mut brush, RowState::default());
            } else {
                entry.paint(&mut brush, RowState::default());
            }

            let focused = row == self.row && self.zone == Zone::Rows;
            let capturing = focused && self.edit == Edit::Trigger;

            let text = if capturing {
                "Press keys...".to_owned()
            } else {
                describe(&item.trigger)
            };

            let state = State {
                focus: focused,
                ..State::default()
            };

            let kind = if capturing {
                Kind::Primary
            } else {
                Kind::Secondary
            };

            let text = painter.text.ellipsize(&text, SMALL, area.width - 12);
            painter.button_feedback(
                area,
                &text,
                kind,
                state,
                self.feedback.amount(Hit::Trigger(row), now),
            );

            if self.manage {
                let state = State {
                    disabled: item.trigger.is_empty(),
                    ..State::default()
                };

                painter.button_feedback(
                    self.remove_area(areas, row - self.first),
                    "Remove",
                    Kind::Secondary,
                    state,
                    self.feedback.amount(Hit::Remove(row), now),
                );
            }
        }
    }
}

/// `Ctrl+Alt+A` for a trigger, "Not set" for none.
fn describe(trigger: &str) -> String {
    match Trigger::parse(trigger) {
        Some(parsed) => parsed.description,
        None if trigger.is_empty() => "Not set".to_owned(),
        None => trigger.to_owned(),
    }
}
