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
    pub fn paint(&self, painter: &mut Painter<'_>, width: i32, height: i32) {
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
            "Enter or click a shortcut, then press its keys. Delete clears it.",
            SMALL,
            dialog.x + 24,
            dialog.y + 54,
            theme.text3,
        );

        self.paint_search(painter, &areas);
        self.paint_rows(painter, &areas);

        if !self.manage {
            self.paint_remember(painter, &areas);
        }

        self.paint_buttons(painter, &areas);
    }

    fn paint_search(&self, painter: &mut Painter<'_>, areas: &Areas) {
        let query = if self.query.is_empty() {
            "Search shortcuts (Ctrl+F)"
        } else {
            &self.query
        };
        let label = painter
            .text
            .ellipsize(query, SMALL, areas.search.width - 24);
        let state = State {
            hover: self.hover == Some(Hit::Search),
            focus: self.edit == Edit::Search,
            ..State::default()
        };

        painter.button(areas.search, &label, Kind::Secondary, state);
    }

    fn paint_remember(&self, painter: &mut Painter<'_>, areas: &Areas) {
        painter.toggle(areas.remember, self.remember, State::default());
        painter.label(
            "Remember my choice (R)",
            SMALL,
            areas.remember.right() + 12,
            areas.remember.y + 2,
            painter.theme.text2,
        );
    }

    fn paint_buttons(&self, painter: &mut Painter<'_>, areas: &Areas) {
        let deny = State {
            hover: self.hover == Some(Hit::Deny),
            focus: self.zone == Zone::Deny,
            ..State::default()
        };

        let allow = State {
            hover: self.hover == Some(Hit::Allow),
            focus: self.zone == Zone::Allow,
            ..State::default()
        };

        painter.button(
            areas.deny,
            if self.manage { "Cancel" } else { "Deny" },
            Kind::Secondary,
            deny,
        );
        painter.button(
            areas.allow,
            if self.manage { "Save" } else { "Allow" },
            Kind::Primary,
            allow,
        );
    }

    fn paint_rows(&self, painter: &mut Painter<'_>, areas: &Areas) {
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
                hover: self.hover == Some(Hit::Trigger(row)),
                focus: focused,
                ..State::default()
            };

            let kind = if capturing {
                Kind::Primary
            } else {
                Kind::Secondary
            };

            let text = painter.text.ellipsize(&text, SMALL, area.width - 12);
            painter.button(area, &text, kind, state);

            if self.manage {
                let state = State {
                    hover: self.hover == Some(Hit::Remove(row)),
                    disabled: item.trigger.is_empty(),
                    ..State::default()
                };

                painter.button(
                    self.remove_area(areas, row - self.first),
                    "Remove",
                    Kind::Secondary,
                    state,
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
