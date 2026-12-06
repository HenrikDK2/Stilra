//! Painting of the app tile popups: the context menu and the tooltip.

use super::{Painter, Rect, Style};
use crate::{Content, app_menu::AppMenu, app_tip::Tip};

impl Painter<'_> {
    pub fn app_menu(&mut self, body: Rect, menu: &AppMenu, content: &mut Content) {
        let theme = &content.config.theme;

        self.brush(&mut content.text, theme).popover(body, 0, true);

        menu.view
            .paint_actions(body, menu.rows.len(), |index, rect, state| {
                let row = &menu.rows[index];

                if row.separator {
                    self.round(
                        Rect::new(rect.x + 10, rect.y + rect.height / 2, rect.width - 20, 1),
                        0,
                        theme.separator,
                        0,
                    );
                    return;
                }

                if state.hover {
                    self.round(rect, 8, theme.soft, 0);
                }

                if state.focus {
                    self.round(rect, 8, theme.focus, 1);
                }

                let color = if row.enabled {
                    theme.text1
                } else {
                    theme.text3
                };
                let mut text = Rect::new(rect.x + 10, rect.y, rect.width - 20, rect.height);

                if let Some(icon) = &row.icon {
                    let area = Rect::new(text.x, text.y + (text.height - 16) / 2, 16, 16);

                    if (icon.name.is_empty()
                        || !self.ui.app_icon(&mut content.icons, &icon.name, area, 16))
                        && let Some(pixels) = &icon.pixels
                    {
                        self.ui.pixel_icon(pixels, area);
                    }

                    text.x += 22;
                    text.width -= 22;
                }

                self.brush(&mut content.text, theme).label_left(
                    &row.label,
                    Style::Workspace,
                    text,
                    color,
                );
            });
    }

    pub fn app_tip(&mut self, body: Rect, tip: &Tip, content: &mut Content) {
        let theme = &content.config.theme;

        self.brush(&mut content.text, theme)
            .popover(body, 14, false);
        self.round(body, 14, theme.border, 1);

        let name = Rect::new(body.x + 12, body.y + 4, body.width - 24, 24);
        let count = Rect::new(body.x + 12, body.y + 26, body.width - 24, 22);

        self.brush(&mut content.text, theme).label_left(
            &tip.name,
            Style::Workspace,
            name,
            theme.text1,
        );
        self.brush(&mut content.text, theme).label_left(
            &tip.count_text(),
            Style::Workspace,
            count,
            theme.text2,
        );
    }
}
