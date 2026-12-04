use super::{Painter, Rect, Style};
use crate::Content;
use panel_protocol::panel::wm_panel_v1::Origin;

pub(crate) fn calendar_bounds(height: i32, origin: Origin) -> Rect {
    let rows = if origin == Origin::Clock { 6 } else { 1 };
    let card_height = 66 + rows * 28;

    Rect::new(80, height - card_height, 332, card_height)
}

impl Painter<'_> {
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
