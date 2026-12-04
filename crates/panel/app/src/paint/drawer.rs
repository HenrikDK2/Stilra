use super::{Painter, Rect, Style};
use crate::Content;
use panel_protocol::panel::wm_panel_v1::Origin;

pub(crate) fn calendar_bounds(height: i32, origin: Origin) -> Rect {
    let rows = if origin == Origin::Clock { 6 } else { 1 };
    let card_height = 66 + rows * 28;

    Rect::new(80, height - card_height, 332, card_height)
}

impl Painter<'_> {
    pub fn detail(
        &mut self,
        rect: Rect,
        detail: crate::popup::Detail,
        content: &mut Content,
        desktop: &crate::desktop::Desktop,
    ) {
        use crate::popup::Detail;
        let theme = &content.config.theme;
        self.round(rect, 18, theme.popover, 0);
        self.round(rect, 18, theme.border, 1);
        let mut label = |value: &str, y, color| {
            let area = Rect::new(12, y, rect.w - 24, 24);

            if let Some(label) = content
                .text
                .label(value, Style::Workspace, area.h, self.scale)
            {
                label.draw(&mut self.canvas, area, color, self.scale);
            }
        };

        match detail {
            Detail::Workspace(number) => {
                const SHORTCUTS: [&str; 10] = [
                    "Super+1", "Super+2", "Super+3", "Super+4", "Super+5", "Super+6", "Super+7",
                    "Super+8", "Super+9", "Super+0",
                ];
                label(
                    if desktop.modes[number - 1] {
                        "Floating"
                    } else {
                        "Tiling"
                    },
                    6,
                    theme.text1,
                );
                label(SHORTCUTS[number - 1], rect.h - 30, theme.text2);
                let area = Rect::new(40, 35, rect.w - 80, rect.h - 70);
                self.round(area, 4, theme.card, 0);

                for window in &desktop.sketch[number - 1] {
                    let tile = Rect::new(
                        area.x + window.x * area.w / 65535,
                        area.y + window.y * area.h / 65535,
                        (window.w * area.w / 65535).max(1),
                        (window.h * area.h / 65535).max(1),
                    );
                    self.round(tile, 2, theme.accent_text, 1);
                }
            }
            Detail::Status(control) => {
                let (title, value) = control.description(&content.services);

                label(title, 12, theme.text1);
                label(value, 52, theme.accent_text);
            }
        }
    }

    pub fn calendar(&mut self, content: &mut Content, origin: Origin) {
        let glass = calendar_bounds(self.height, origin);

        if !self.clip.intersects(glass) {
            return;
        }

        let theme = &content.config.theme;
        self.round(glass, 20, theme.glass, 0);
        self.round(glass, 20, theme.border, 1);
        self.round(glass.inset(14), 14, theme.card, 0);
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

        let mut top = glass.y + 44;

        for week in date.month_grid() {
            if origin == Origin::Status && !week.contains(&date) {
                continue;
            }

            if content.config.iso {
                let number = week[0].iso_week().1;
                let digits = [b'0' + number / 10, b'0' + number % 10];
                label(
                    std::str::from_utf8(&digits).unwrap(),
                    Rect::new(98, top, 32, 24),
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
                    Rect::new(132 + column as i32 * 37, top, 36, 24),
                    color,
                );
            }

            top += 28;
        }
    }
}
