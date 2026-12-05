use super::{Painter, Rect, Style};
use crate::Content;
use stilra_color::Rgba;

impl Painter<'_> {
    pub fn media_title(
        &mut self,
        rect: Rect,
        content: &mut Content,
        title: &str,
        page: &mut usize,
    ) {
        const LINES_PER_PAGE: usize = 3;
        const LINE_HEIGHT: i32 = 20;
        let theme = &content.config.theme;
        self.round(rect, 18, theme.popover, 0);
        self.round(rect, 18, theme.border, 1);
        let width = rect.width - 24;
        let style = stilra_ui::text::Style::from(Style::Title).scaled(self.scale);
        let lines = content
            .text
            .wrap(title, style, self.scale.physical(width), 128);
        let count = lines.len().div_ceil(LINES_PER_PAGE).max(1);
        *page = (*page).min(count - 1);
        let visible: Vec<_> = lines
            .iter()
            .skip(*page * LINES_PER_PAGE)
            .take(LINES_PER_PAGE)
            .cloned()
            .collect();

        for (index, line) in visible.iter().enumerate() {
            let area = Rect::new(
                rect.x + 12,
                rect.y + 12 + index as i32 * LINE_HEIGHT,
                width,
                LINE_HEIGHT,
            );
            self.ui
                .label_left(&mut content.text, line, Style::Title, area, theme.text1);
        }

        if count > 1 {
            let position = format!("{} / {count}", *page + 1);
            let area = Rect::new(rect.x + 12, rect.y + 76, width, LINE_HEIGHT);
            self.ui.label(
                &mut content.text,
                &position,
                Style::Caption,
                area,
                theme.text2,
            );
        }
    }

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
