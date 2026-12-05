use super::{Painter, Rect, Style};
use crate::Content;
use stilra_color::Rgba;
use stilra_ui::{interact::State, widgets::Row};

impl Painter<'_> {
    pub fn notch(&mut self, width: i32, center: i32, rgba: Rgba) {
        use stilra_raster::{Color, FillRule, Mask, Path};
        let extent = self.scale.physical(width);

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
        self.ui.canvas.composite(
            mask,
            0,
            self.scale.physical(center) - extent / 2,
            Color::from(rgba),
        );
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

        self.ui.label(
            &mut content.text,
            title,
            Style::Workspace,
            heading,
            theme.text1,
        );

        for (index, row) in options
            .rows
            .iter()
            .enumerate()
            .skip(options.first())
            .take(3)
        {
            let rect = crate::details::Options::row_rect(area, index - options.first());

            let masked;
            let text = if index == options.selected
                && let Some((prompt, entry)) = &options.reply
            {
                match (prompt, entry.is_empty()) {
                    (crate::details::Prompt::Reply(_), true) => "Type reply…",
                    (crate::details::Prompt::Password(_), true) => "Password…",
                    (crate::details::Prompt::Reply(_), false) => entry,
                    (crate::details::Prompt::Password(_), false) => {
                        masked = "•".repeat(entry.chars().count());
                        &masked
                    }
                }
            } else {
                &row.label
            };

            let state = State {
                selected: index == options.selected,
                ..State::default()
            };

            Row::new(rect, text)
                .style(Style::Workspace)
                .active(row.active)
                .paint(&mut self.brush(&mut content.text, theme), state);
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
            self.ui.label(
                &mut content.text,
                &line[..end],
                Style::Workspace,
                area,
                theme.text1,
            );

            start += end;
        }

        if start < title.len() {
            let area = Rect::new(rect.x + 14, rect.height - 23, rect.width - 28, 18);

            self.ui.label(
                &mut content.text,
                "↓ More",
                Style::Date,
                area,
                theme.accent_text,
            );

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

            self.ui
                .label(&mut content.text, text, Style::Workspace, rect, theme.text1);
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

            self.ui
                .label(&mut content.text, value, Style::Workspace, area, color);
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
            Detail::Live | Detail::Calendar | Detail::AppTip(_) | Detail::AppMenu(_) => {}
            Detail::Status(control) => {
                let (title, value) = control.description(&content.services);

                label(title, 12, theme.text1);
                label(value, 52, theme.accent_text);
            }
        }
    }
}
