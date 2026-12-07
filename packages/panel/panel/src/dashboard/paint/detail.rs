use super::{Painter, Rect, Style};
use crate::Content;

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
        self.brush(&mut content.text, theme).popover(rect, 0, true);
        let mut label = |value: &str, y, color| {
            let area = Rect::new(rect.x + 12, y, rect.width - 24, 24);

            self.brush(&mut content.text, theme)
                .label(value, Style::Workspace, area, color);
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
            Detail::Live
            | Detail::Calendar
            | Detail::AppTip(_)
            | Detail::AppMenu(_)
            | Detail::Previews(_)
            | Detail::Status(_) => {}
        }
    }
}
