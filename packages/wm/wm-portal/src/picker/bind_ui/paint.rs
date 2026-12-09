use super::{Areas, BindUi, Edit, Hit, Zone};
use crate::{
    picker::ui::{
        painter::{Painter, State},
        widgets::{Kind, SMALL},
    },
    shortcuts::trigger::Trigger,
};

use stilra_ui::text::Style;

const TITLE: Style = Style::new(17, 650);

impl BindUi {
    pub fn paint(
        &self,
        painter: &mut Painter<'_>,
        width: i32,
        height: i32,
        keyboard: bool,
        now: u64,
    ) {
        let areas = self.areas(width, height);
        let theme = painter.theme;
        let dialog = areas.dialog;

        painter.dialog(dialog);

        let title = if self.manage {
            format!("Shortcuts for {}", self.app_id)
        } else {
            format!("{} wants to set shortcuts", self.app_id)
        };
        let title = painter.text.ellipsize(&title, TITLE, dialog.width - 48);

        painter.label(&title, TITLE, dialog.x + 24, dialog.y + 22, theme.text1);
        painter.label(
            "Enter or click a shortcut, then press a key or mouse button. Delete clears.",
            SMALL,
            dialog.x + 24,
            dialog.y + 54,
            theme.text3,
        );

        self.paint_search(painter, &areas, keyboard);
        self.paint_rows(painter, &areas, now);

        if !self.manage {
            self.paint_remember(painter, &areas, now);
        }

        self.paint_buttons(painter, &areas, now);
    }

    fn paint_search(&self, painter: &mut Painter<'_>, areas: &Areas, keyboard: bool) {
        stilra_ui::widgets::TextField::new(areas.search)
            .rounded(8, 12)
            .style(SMALL)
            .placeholder("Search shortcuts (Ctrl+F)")
            .paint(
                &mut painter.brush(),
                &self.query,
                keyboard && self.edit == Edit::Search,
            );
    }

    fn paint_remember(&self, painter: &mut Painter<'_>, areas: &Areas, now: u64) {
        let area = Self::remember_area(areas);
        let tint = self.feedback.amount(Hit::Remember, now);
        let fill = painter.theme.card;
        painter.brush().tint(area.inset(-2), 7, fill, tint);
        painter.toggle(areas.remember, self.remember, State::default());
        painter.label(
            "Remember my choice (R)",
            SMALL,
            areas.remember.right() + 12,
            areas.remember.y + 2,
            painter.theme.text2,
        );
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
                areas.dialog.x + 24,
                areas.search.bottom() + 12,
                theme.text2,
            );
        }

        for (row, index) in self.visible() {
            let item = &self.items[index];
            let area = self.trigger_area(areas, row - self.first);
            let text_width = area.x - areas.dialog.x - 40;
            let label = painter.text.ellipsize(&item.description, SMALL, text_width);

            painter.label(&label, SMALL, areas.dialog.x + 24, area.y + 2, theme.text1);

            if item.conflict {
                painter.label(
                    "Taken by wm or another app",
                    SMALL,
                    areas.dialog.x + 24,
                    area.y + 18,
                    theme.danger,
                );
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
