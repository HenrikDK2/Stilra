use super::{Painter, Rect, Style};
use crate::Content;
use panel_protocol::panel::wm_panel_v1::Origin;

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
        let theme = &content.config.theme;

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
                if !self.clip.intersects(rect.inset(-2)) {
                    continue;
                }

                let indicator = indicators.iter().flatten().find(|indicator| {
                    crate::popup::Control::from_icon(indicator.icon) == Some(control)
                });
                self.round(rect, 10, theme.card, 0);

                if hover == Some(i) {
                    self.round(rect, 10, theme.hover, 0);
                }

                if focus == Some(i) {
                    self.round(rect.inset(-2), 12, theme.focus, 2);
                }

                let (title, value) = control.description(&content.services);

                self.icon(
                    100 + i,
                    indicator
                        .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon),
                    Rect::new(rect.x + 4, rect.y, 26, rect.h),
                    18,
                    if indicator.is_some() {
                        theme.accent_text
                    } else {
                        theme.text3
                    },
                );
                self.icon(
                    120 + i,
                    shared_raster::IconKind::ChevronRight,
                    Rect::new(rect.x + rect.w - 24, rect.y, 18, rect.h),
                    12,
                    theme.text3,
                );

                let compact = i < 4 && origin == Origin::Clock;

                let title = if i == 8 {
                    "System"
                } else if (6..=7).contains(&i) && !value.is_empty() {
                    value
                } else {
                    title
                };
                let area = Rect::new(rect.x + 30, rect.y, rect.w - 56, rect.h);

                if !compact
                    && let Some(label) =
                        content
                            .text
                            .shortened(title, Style::Workspace, area, self.scale)
                {
                    label.draw(
                        &mut self.canvas,
                        area,
                        if indicator.is_some() {
                            theme.text1
                        } else {
                            theme.text3
                        },
                        self.scale,
                    );
                }

                if let Some(level) = indicator.and_then(|indicator| indicator.percent) {
                    let track = Rect::new(rect.x + 36, rect.y + rect.h - 5, rect.w - 48, 3);
                    self.round(track, 1, theme.track, 0);
                    self.round(
                        Rect::new(
                            track.x,
                            track.y,
                            track.w * i32::from(level.min(100)) / 100,
                            track.h,
                        ),
                        1,
                        theme.accent,
                        0,
                    );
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
            (28, ":", theme.accent_text),
            (56, &content.clock.minute, theme.text1),
        ] {
            if let Some(label) = content.text.label(text, Style::Time, rect.h, self.scale) {
                label.draw(
                    &mut self.canvas,
                    Rect::new(rect.x + offset, rect.y, 36, rect.h),
                    color,
                    self.scale,
                );
            }
        }

        if let Some(label) =
            content
                .text
                .label(&content.clock.date, Style::Workspace, rect.h, self.scale)
        {
            label.draw(
                &mut self.canvas,
                Rect::new(rect.x + 98, rect.y, 120, rect.h),
                theme.text2,
                self.scale,
            );
        }
    }

    fn calendar(&mut self, content: &mut Content, origin: Origin, glass: Rect) {
        let theme = &content.config.theme;
        self.round(glass, 14, theme.card, 0);
        let date = content.clock.local_date;
        let mut label = |text: &str, rect: Rect, color| {
            if let Some(label) = content
                .text
                .label(text, Style::Workspace, rect.h, self.scale)
            {
                label.draw(&mut self.canvas, rect, color, self.scale);
            }
        };

        let months = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        label(
            months[usize::from(date.month - 1)],
            Rect::new(94, glass.y + 16, 304, 28),
            theme.text1,
        );

        let rows = if origin == Origin::Clock { 6 } else { 1 };
        let step = (glass.h - 38).max(rows) / rows;
        let mut top = glass.y + 38.min(glass.h / 2);

        for week in date.month_grid() {
            if origin == Origin::Status && !week.contains(&date) {
                continue;
            }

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
                    theme.accent_text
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
