use super::{Painter, Rect, Style};
use crate::{
    Content,
    calendar::{Calendar, Geometry, Target},
};

use stilra_raster::IconKind;

impl Painter<'_> {
    /// Calendar popup body: big time, date, month title with navigation, month grid.
    pub fn calendar_popup(&mut self, content: &mut Content, calendar: &Calendar, body: Rect) {
        let theme = &content.config.theme;
        let geometry = Geometry {
            body,
            week_numbers: calendar.week_numbers,
        };

        self.round(body, 18, theme.popover, 0);
        self.round(body, 18, theme.border, 1);

        self.calendar_time(content, &geometry);
        let theme = &content.config.theme;

        self.brush(&mut content.text, theme).label_left(
            &content.clock.full_date,
            Style::Workspace,
            geometry.date(),
            content.config.theme.text2,
        );
        self.calendar_navigation(content, calendar, &geometry);
        self.calendar_grid(content, calendar, &geometry);
    }

    fn calendar_time(&mut self, content: &mut Content, geometry: &Geometry) {
        let theme = &content.config.theme;
        let clock = &content.clock;

        let hour = if content.config.clock12 {
            &clock.hour12
        } else {
            &clock.hour24
        };
        let time = geometry.time();

        for (offset, text, color) in [
            (0, hour.as_str(), theme.text1),
            (42, ":", theme.accent_text),
            (84, clock.minute.as_str(), theme.text1),
        ] {
            let digits = Rect::new(time.x + offset, time.y, 64, time.height);

            self.ui
                .label(&mut content.text, text, Style::DrawerTime, digits, color);
        }
    }

    /// Month title, the Today pill (only away from the current month) and prev/next.
    fn calendar_navigation(
        &mut self,
        content: &mut Content,
        calendar: &Calendar,
        geometry: &Geometry,
    ) {
        let theme = &content.config.theme;
        let hovered = |target| calendar.hover == Some(target);

        self.brush(&mut content.text, theme).label_left(
            &calendar.month.shown().month_year(),
            Style::Workspace,
            geometry.title(),
            theme.text1,
        );

        if calendar.month.away() {
            let pill = geometry.today();

            let fill = if hovered(Target::Today) {
                theme.hover
            } else {
                theme.soft
            };

            self.round(pill, 14, fill, 0);
            self.ui.label(
                &mut content.text,
                "Today",
                Style::Date,
                pill,
                theme.accent_text,
            );
        }

        for (id, target, rect, icon) in [
            (
                300,
                Target::Previous,
                geometry.previous(),
                IconKind::ChevronLeft,
            ),
            (301, Target::Next, geometry.next(), IconKind::ChevronRight),
        ] {
            if hovered(target) {
                self.round(rect, 8, theme.hover, 0);
            }

            self.icon(id, icon, rect, 14, theme.text2);
        }
    }

    fn calendar_grid(&mut self, content: &mut Content, calendar: &Calendar, geometry: &Geometry) {
        let theme = &content.config.theme;
        let shown = calendar.month.shown();

        for (column, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .into_iter()
            .enumerate()
        {
            self.ui.label(
                &mut content.text,
                name,
                Style::Date,
                geometry.column(column),
                theme.text3,
            );
        }

        for (row, week) in shown.month_grid().iter().enumerate() {
            if geometry.week_numbers {
                let number = week[0].iso_week().1;
                let digits = [b'0' + number / 10, b'0' + number % 10];

                self.ui.label(
                    &mut content.text,
                    std::str::from_utf8(&digits).unwrap_or_default(),
                    Style::Date,
                    geometry.week_number(row),
                    theme.text3,
                );
            }

            for (column, day) in week.iter().enumerate() {
                let cell = geometry.cell(row, column).inset(2);
                let today = *day == calendar.month.today;

                let color = if today {
                    theme.ink
                } else if day.month == shown.month {
                    theme.text1
                } else {
                    theme.text3
                };

                if today {
                    self.round(cell, 8, theme.accent, 0);
                } else if calendar.hover == Some(Target::Day(row, column)) {
                    self.round(cell, 8, theme.hover, 0);
                }

                if calendar.month.selected == Some(*day) {
                    self.round(cell, 8, theme.accent_text, 1);
                }

                let digits = [b'0' + day.day / 10, b'0' + day.day % 10];
                let text =
                    std::str::from_utf8(&digits[usize::from(day.day < 10)..]).unwrap_or_default();

                self.ui
                    .label(&mut content.text, text, Style::Workspace, cell, color);
            }
        }
    }
}
