use super::{Painter, Rect, Style};
use crate::Content;

impl Painter<'_> {
    pub fn media_title(
        &mut self,
        rect: Rect,
        content: &mut Content,
        offset: usize,
    ) -> Option<usize> {
        use crate::providers::Status;
        let theme = &content.config.theme;
        self.round(rect, 18, theme.popover, 0);
        self.round(rect, 18, theme.border, 1);
        let title = content.services.track_title();
        let mut start = offset;

        for row in 0..3 {
            let line = title.get(start..)?;

            if line.is_empty() {
                return None;
            }

            let area = Rect::new(14, 14 + row * 22, rect.w - 28, 22);
            let end = content
                .text
                .line_end(line, Style::Workspace, area, self.scale);
            if let Some(label) =
                content
                    .text
                    .label(&line[..end], Style::Workspace, area.h, self.scale)
            {
                label.draw(&mut self.canvas, area, theme.text1, self.scale);
            }

            start += end;
        }

        if start < title.len() {
            let area = Rect::new(14, rect.h - 23, rect.w - 28, 18);

            if let Some(label) = content
                .text
                .label("↓ More", Style::Date, area.h, self.scale)
            {
                label.draw(&mut self.canvas, area, theme.accent_text, self.scale);
            }

            Some(start)
        } else {
            None
        }
    }

    pub fn inline_detail(
        &mut self,
        area: Rect,
        detail: crate::popup::Detail,
        content: &mut Content,
    ) {
        let crate::popup::Detail::Status(control) = detail else {
            return;
        };

        let theme = &content.config.theme;
        self.round(area, 14, theme.popover, 0);
        let (title, value) = control.description(&content.services);

        for (row, text) in [title, value].into_iter().enumerate() {
            let rect = Rect::new(
                area.x + 8,
                area.y + area.h / 4 * (1 + row as i32),
                area.w - 16,
                24,
            );

            if let Some(label) = content
                .text
                .label(text, Style::Workspace, rect.h, self.scale)
            {
                label.draw(&mut self.canvas, rect, theme.text1, self.scale);
            }
        }
    }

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
}
