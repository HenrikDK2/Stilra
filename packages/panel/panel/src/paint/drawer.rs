use super::{Painter, Rect, Style};
use crate::Content;
use stilra_panel_protocol::panel::wm_panel_v1::Origin;
use stilra_ui::{
    interact::State,
    widgets::{Button, Slider},
};

impl Painter<'_> {
    pub fn drawer(
        &mut self,
        content: &mut Content,
        origin: Origin,
        layout: crate::drawer::Layout,
        hover: Option<usize>,
        focus: Option<usize>,
    ) {
        if !self.clip.intersects(layout.glass) {
            return;
        }

        let theme = &content.config.theme;
        self.round(layout.glass, 20, theme.glass, 0);
        self.round(layout.glass, 20, theme.border, 1);

        if self.clip.intersects(layout.header) {
            self.drawer_header(content, layout.header);
        }

        self.drawer_controls(content, origin, layout, hover, focus);

        if self.clip.intersects(layout.calendar) {
            self.calendar(content, origin, layout.calendar);
        }
    }

    fn drawer_controls(
        &mut self,
        content: &mut Content,
        origin: Origin,
        layout: crate::drawer::Layout,
        hover: Option<usize>,
        focus: Option<usize>,
    ) {
        use crate::providers::Status;

        if layout
            .controls
            .iter()
            .any(|rect| rect.inset(-2).intersects(self.clip))
        {
            let indicators = content.services.indicators();

            for (i, (&control, rect)) in crate::drawer::CONTROLS
                .iter()
                .zip(layout.controls)
                .enumerate()
            {
                if !layout.tiles.shown(i) || !self.clip.intersects(rect.inset(-2)) {
                    continue;
                }

                let theme = &content.config.theme;

                let indicator = indicators.iter().flatten().find(|indicator| {
                    crate::popup::Control::from_icon(indicator.icon) == Some(control)
                });
                let card = Button::tile(rect, theme.card).focus_gap(2);
                let state = State {
                    hover: hover == Some(i),
                    focus: focus == Some(i),
                    ..State::default()
                };

                let mut brush = self.brush(&mut content.text, theme);

                card.backdrop(&mut brush, state);
                card.hover(&mut brush, state);
                card.focus(&mut brush, state);

                if control == crate::popup::Control::Notifications && origin == Origin::Clock {
                    self.open_notification(content, rect);
                    continue;
                }

                let (title, value) = control.description(&content.services);

                self.icon(
                    100 + i,
                    indicator
                        .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon),
                    Rect::new(rect.x + 4, rect.y, 26, rect.height),
                    18,
                    if indicator.is_some() {
                        theme.accent_text
                    } else {
                        theme.text3
                    },
                );
                self.icon(
                    120 + i,
                    stilra_raster::IconKind::ChevronRight,
                    Rect::new(rect.x + rect.width - 24, rect.y, 18, rect.height),
                    12,
                    theme.text3,
                );

                let compact = i < 6 && origin == Origin::Clock;

                let title = if (8..=9).contains(&i) && !value.is_empty() {
                    value
                } else {
                    title
                };
                let area = Rect::new(rect.x + 30, rect.y, rect.width - 56, rect.height);

                if !compact {
                    let ink = if indicator.is_some() {
                        theme.text1
                    } else {
                        theme.text3
                    };

                    self.ui
                        .label_ellipsized(&mut content.text, title, Style::Workspace, area, ink);
                }

                if let Some(level) = indicator.and_then(|indicator| indicator.percent) {
                    let track =
                        Rect::new(rect.x + 36, rect.y + rect.height - 5, rect.width - 48, 3);

                    Slider::new(track, level).paint(&mut self.brush(&mut content.text, theme));
                }
            }
        }
    }

    fn drawer_header(&mut self, content: &mut Content, rect: Rect) {
        let theme = &content.config.theme;

        let time = if content.config.clock12 {
            &content.clock.hour12
        } else {
            &content.clock.hour24
        };

        for (offset, text, color) in [
            (0, time.as_str(), theme.text1),
            (42, ":", theme.accent_text),
            (84, &content.clock.minute, theme.text1),
        ] {
            let height = rect.height * 3 / 4;

            let digits = Rect::new(rect.x + offset, rect.y, 64, height);

            self.ui
                .label(&mut content.text, text, Style::DrawerTime, digits, color);
        }

        let date = Rect::new(rect.x, rect.y + rect.height * 3 / 4, 150, rect.height / 4);

        self.ui.label(
            &mut content.text,
            &content.clock.full_date,
            Style::Workspace,
            date,
            theme.text2,
        );
    }

    fn calendar(&mut self, content: &mut Content, origin: Origin, glass: Rect) {
        let theme = &content.config.theme;
        self.round(glass, 14, theme.card, 0);
        let date = content.clock.local_date;
        let weeks = date.month_grid();
        let visible = |week: &&[panel_system::Date; 7]| {
            if origin == Origin::Clock {
                week.iter().any(|day| day.month == date.month)
            } else {
                week.contains(&date)
            }
        };

        let header = 46.min(glass.height / 2);
        let step = (glass.height - header - 6).max(1) / weeks.iter().filter(visible).count() as i32;
        let first = glass.y + header;

        for (row, week) in weeks.iter().filter(visible).enumerate() {
            if let Some(column) = week.iter().position(|day| *day == date) {
                let cell = Rect::new(
                    133 + column as i32 * 37,
                    first + row as i32 * step,
                    34,
                    step.min(24),
                );
                self.round(cell, 8, theme.accent, 0);
            }
        }

        let mut label = |text: &str, rect: Rect, color| {
            self.ui
                .label(&mut content.text, text, Style::Workspace, rect, color);
        };

        label(
            &content.clock.month,
            Rect::new(98, glass.y + 2, 146, glass.height.min(24)),
            theme.text1,
        );

        for (index, day) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .into_iter()
            .enumerate()
        {
            label(
                day,
                Rect::new(
                    132 + index as i32 * 37,
                    glass.y + header / 2,
                    36,
                    header / 2,
                ),
                theme.text3,
            );
        }

        let mut top = first;

        for week in weeks.iter().filter(visible) {
            if content.config.iso {
                let number = week[0].iso_week().1;
                let digits = [b'0' + number / 10, b'0' + number % 10];
                label(
                    std::str::from_utf8(&digits).unwrap(),
                    Rect::new(98, top, 32, step.min(24)),
                    theme.text3,
                );
            }

            for (column, day) in week.iter().enumerate() {
                let color = if day == &date {
                    theme.ink
                } else if day.month == date.month {
                    theme.text1
                } else {
                    theme.text3
                };
                let digits = [b'0' + day.day / 10, b'0' + day.day % 10];
                let text = std::str::from_utf8(&digits[usize::from(day.day < 10)..]).unwrap();
                label(
                    text,
                    Rect::new(132 + column as i32 * 37, top, 36, step.min(24)),
                    color,
                );
            }

            top += step;
        }
    }
}
