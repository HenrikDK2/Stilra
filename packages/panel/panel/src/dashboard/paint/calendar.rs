use super::{Painter, Rect, Style};
use crate::{
    Content,
    calendar::{Calendar, Geometry, Target},
};

use stilra_raster::IconKind;
use stilra_ui::{
    interact::State,
    widgets::{Button, CalendarDay},
};

impl Painter<'_> {
    /// Calendar popup body: big time, date, month title with navigation, month grid.
    pub fn calendar_popup(
        &mut self,
        content: &mut Content,
        calendar: &Calendar,
        (glass, body): (Rect, Rect),
        sample: u64,
    ) {
        if glass.is_empty() {
            return;
        }

        let theme = &content.config.theme;
        let geometry = Geometry {
            body,
            week_numbers: calendar.week_numbers,
        };

        self.brush(&mut content.text, theme).shadowed_panel_glass(
            glass,
            crate::drawer::POPOVER_RADIUS,
            crate::drawer::POPOVER_SHADOW,
            theme.glass,
        );
        // A 4 px inset fits inside the 12 px arcs, even as the reveal shrinks.
        self.clip_to(glass.inset(crate::drawer::POPOVER_RADIUS / 3));

        self.calendar_time(content, &geometry);
        let theme = &content.config.theme;

        self.brush(&mut content.text, theme).label_left(
            &content.clock.full_date,
            Style::Row,
            geometry.date(),
            content.config.theme.text2,
        );
        self.calendar_navigation(content, calendar, &geometry, sample);
        self.calendar_grid(content, calendar, &geometry, sample);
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

            self.brush(&mut content.text, theme)
                .label(text, Style::DrawerTime, digits, color);
        }
    }

    /// Month title, the Today pill (only away from the current month) and prev/next.
    fn calendar_navigation(
        &mut self,
        content: &mut Content,
        calendar: &Calendar,
        geometry: &Geometry,
        sample: u64,
    ) {
        let theme = &content.config.theme;

        self.brush(&mut content.text, theme).label_left(
            &calendar.month.shown().month_year(),
            Style::Title,
            geometry.title(),
            theme.text1,
        );

        if calendar.month.away() {
            let pill = geometry.today();

            let mut brush = self.brush(&mut content.text, theme);
            brush.painter.fill(pill, 14, theme.soft);
            brush.tint(
                pill,
                14,
                theme.hover,
                calendar.pointer.amount(Target::Today, sample),
            );
            brush.label("Today", Style::Date, pill, theme.accent_text);

            if calendar.focus == Some(Target::Today) {
                brush.painter.focus_ring(pill, 14, theme);
            }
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
            Button::glyph(rect, icon, id, 14)
                .pointer_tint(calendar.pointer.amount(target, sample))
                .paint(
                    &mut self.brush(&mut content.text, theme),
                    State {
                        focus: calendar.focus == Some(target),
                        ..State::default()
                    },
                );
        }
    }

    fn calendar_grid(
        &mut self,
        content: &mut Content,
        calendar: &Calendar,
        geometry: &Geometry,
        sample: u64,
    ) {
        let theme = &content.config.theme;
        let shown = calendar.month.shown();

        for (column, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .into_iter()
            .enumerate()
        {
            self.brush(&mut content.text, theme).label(
                name,
                Style::Caption,
                geometry.column(column),
                theme.text3,
            );
        }

        for (row, week) in shown.month_grid().iter().enumerate() {
            if geometry.week_numbers {
                let number = week[0].iso_week().1;
                let digits = [b'0' + number / 10, b'0' + number % 10];

                self.brush(&mut content.text, theme).label(
                    std::str::from_utf8(&digits).unwrap_or_default(),
                    Style::Caption,
                    geometry.week_number(row),
                    theme.text3,
                );
            }

            for (column, day) in week.iter().enumerate() {
                let digits = [b'0' + day.day / 10, b'0' + day.day % 10];
                let text =
                    std::str::from_utf8(&digits[usize::from(day.day < 10)..]).unwrap_or_default();
                let state = State {
                    selected: calendar.month.selected == Some(*day),
                    focus: calendar.focus == Some(Target::Day(row, column)),
                    ..State::default()
                };

                CalendarDay::new(geometry.cell(row, column), text)
                    .today(*day == calendar.month.today)
                    .outside_month(day.month != shown.month)
                    .paint_feedback(
                        &mut self.brush(&mut content.text, theme),
                        state,
                        Some(calendar.pointer.amount(Target::Day(row, column), sample)),
                    );
            }
        }
    }
}
