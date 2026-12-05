use super::{Painter, Rect, Style};
use crate::Content;
use stilra_color::Rgba;

impl Painter<'_> {
    pub fn notch(&mut self, width: i32, center: i32, rgba: Rgba) {
        use stilra_raster::{Color, FillRule, Mask, Path};
        let extent = width * self.scale;

        if extent <= 0 {
            return;
        }

        let mask = self.notch.get_or_insert_with(|| {
            let mut path = Path::new();
            let side = extent as f32;
            path.move_to(side, 0.);
            path.line_to(0., side * 0.5);
            path.line_to(side, side);
            path.close();
            let mut mask = Mask::new(extent as usize, extent as usize);
            mask.fill(&path, FillRule::NonZero);
            mask
        });
        self.ui
            .canvas
            .composite(mask, 0, center * self.scale - extent / 2, Color::from(rgba));
    }

    pub fn options(
        &mut self,
        area: Rect,
        options: &crate::details::Options,
        content: &mut Content,
    ) {
        let theme = &content.config.theme;
        self.round(area, 18, theme.popover, 0);
        self.round(area, 18, theme.border, 1);
        let Some(control) = options.control else {
            return;
        };

        let (title, _) = control.description(&content.services);
        let heading = Rect::new(area.x + 12, area.y + 2, area.width - 24, 22);

        if let Some(label) = content
            .text
            .label(title, Style::Workspace, heading.height, self.scale)
        {
            label.draw(&mut self.ui.canvas, heading, theme.text1, self.scale);
        }

        for (index, row) in options
            .rows
            .iter()
            .enumerate()
            .skip(options.first())
            .take(3)
        {
            let rect = crate::details::Options::row_rect(area, index - options.first());

            if row.active {
                self.round(rect, 8, theme.soft, 0);
            }

            if index == options.selected {
                self.round(rect, 8, theme.focus, 1);
            }

            let text = if index == options.selected
                && let Some((_, entry)) = &options.reply
            {
                if entry.is_empty() {
                    "Type reply…"
                } else {
                    entry
                }
            } else {
                &row.label
            };

            if let Some(label) =
                content
                    .text
                    .ellipsized(text, Style::Workspace, rect.inset(2), self.scale)
            {
                label.draw(&mut self.ui.canvas, rect, theme.text1, self.scale);
            }
        }
    }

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

            let area = Rect::new(rect.x + 14, 14 + row * 22, rect.width - 28, 22);
            let end = content
                .text
                .line_end(line, Style::Workspace, area, self.scale);
            if let Some(label) =
                content
                    .text
                    .label(&line[..end], Style::Workspace, area.height, self.scale)
            {
                label.draw(&mut self.ui.canvas, area, theme.text1, self.scale);
            }

            start += end;
        }

        if start < title.len() {
            let area = Rect::new(rect.x + 14, rect.height - 23, rect.width - 28, 18);

            if let Some(label) = content
                .text
                .label("↓ More", Style::Date, area.height, self.scale)
            {
                label.draw(&mut self.ui.canvas, area, theme.accent_text, self.scale);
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
        options: &crate::details::Options,
        content: &mut Content,
    ) {
        if !options.rows.is_empty() {
            self.options(area, options, content);
            return;
        }

        let crate::popup::Detail::Status(control) = detail else {
            return;
        };

        let theme = &content.config.theme;
        self.round(area, 14, theme.popover, 0);
        let (title, value) = control.description(&content.services);

        for (row, text) in [title, value].into_iter().enumerate() {
            let rect = Rect::new(
                area.x + 8,
                area.y + area.height / 4 * (1 + row as i32),
                area.width - 16,
                24,
            );

            if let Some(label) = content
                .text
                .label(text, Style::Workspace, rect.height, self.scale)
            {
                label.draw(&mut self.ui.canvas, rect, theme.text1, self.scale);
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
            let area = Rect::new(rect.x + 12, y, rect.width - 24, 24);

            if let Some(label) =
                content
                    .text
                    .label(value, Style::Workspace, area.height, self.scale)
            {
                label.draw(&mut self.ui.canvas, area, color, self.scale);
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
                label(SHORTCUTS[number - 1], rect.height - 30, theme.text2);
                let area = Rect::new(rect.x + 40, 35, rect.width - 80, rect.height - 70);
                self.round(area, 4, theme.card, 0);

                for window in &desktop.sketch[number - 1] {
                    let tile = Rect::new(
                        area.x + window.x * area.width / 65535,
                        area.y + window.y * area.height / 65535,
                        (window.width * area.width / 65535).max(1),
                        (window.height * area.height / 65535).max(1),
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
