//! Painting of the app and tray context menus.

use super::{Painter, Rect};
use crate::{Content, app_menu::AppMenu};

pub fn app_menu(
    painter: &mut Painter,
    body: Rect,
    menu: &mut AppMenu,
    content: &mut Content,
    sample: u64,
) {
    let (stack, rows) = menu.split();
    stack.paint(
        &mut painter.widgets(&mut content.text, &content.config.theme),
        body,
        Some(&mut content.icons),
        &rows,
        sample,
    );
}
