//! Painting of the app and tray context menus.

use super::{Painter, Rect};
use crate::{Content, app_menu::AppMenu};

impl Painter<'_> {
    pub fn app_menu(&mut self, body: Rect, menu: &mut AppMenu, content: &mut Content, sample: u64) {
        let (stack, rows) = menu.split();
        stack.paint(
            &mut self.brush(&mut content.text, &content.config.theme),
            body,
            Some(&mut content.icons),
            &rows,
            sample,
        );
    }
}
