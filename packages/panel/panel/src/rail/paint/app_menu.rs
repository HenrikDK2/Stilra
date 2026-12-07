//! Painting of the app and tray context menus.

use super::{Painter, Rect};
use crate::{Content, app_menu::AppMenu};

impl Painter<'_> {
    pub fn app_menu(&mut self, body: Rect, menu: &mut AppMenu, content: &mut Content, sample: u64) {
        for page in &mut menu.parent_pages {
            page.view.pointer_feedback(page.feedback, sample);
            page.view.paint_popup(
                &mut self.brush(&mut content.text, &content.config.theme),
                page.bounds.intersection(body),
                Some(&mut content.icons),
                page.rows.len(),
                |index| page.rows[index].popup(),
            );
        }

        menu.view.pointer_feedback(menu.feedback, sample);
        menu.view.paint_popup(
            &mut self.brush(&mut content.text, &content.config.theme),
            menu.bounds.intersection(body),
            Some(&mut content.icons),
            menu.rows.len(),
            |index| menu.rows[index].popup(),
        );
    }
}
