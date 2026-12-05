//! Painting of the app tile popups: the context menu and the tooltip.

use super::{Painter, Rect, Style};
use crate::{Content, app_menu::AppMenu, app_tip::Tip};

impl Painter<'_> {
    pub fn app_menu(&mut self, body: Rect, menu: &AppMenu, content: &mut Content) {
        let theme = &content.config.theme;

        self.round(body, 14, theme.popover, 0);
        self.round(body, 14, theme.border, 1);

        for (index, row) in menu.rows.iter().enumerate() {
            let rect = AppMenu::row_rect(body, index);

            if menu.hover == Some(index) {
                self.round(rect, 8, theme.soft, 0);
            }

            if menu.selected == index && menu.hover.is_none() {
                self.round(rect, 8, theme.focus, 1);
            }

            let color = if row.enabled {
                theme.text1
            } else {
                theme.text3
            };
            let text = Rect::new(rect.x + 10, rect.y, rect.width - 20, rect.height);

            self.ui
                .label_left(&mut content.text, &row.label, Style::Workspace, text, color);
        }
    }

    pub fn app_tip(&mut self, body: Rect, tip: &Tip, content: &mut Content) {
        let theme = &content.config.theme;

        self.round(body, 14, theme.popover, 0);
        self.round(body, 14, theme.border, 1);

        let name = Rect::new(body.x + 12, body.y + 4, body.width - 24, 24);
        let count = Rect::new(body.x + 12, body.y + 26, body.width - 24, 22);

        self.ui.label_left(
            &mut content.text,
            &tip.name,
            Style::Workspace,
            name,
            theme.text1,
        );
        self.ui.label_left(
            &mut content.text,
            &tip.count_text(),
            Style::Workspace,
            count,
            theme.text2,
        );
    }
}
