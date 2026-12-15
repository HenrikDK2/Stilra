//! Title, picture size, zoom indicator and buttons.

use super::{Control, ImageView, Layout};
use crate::{
    IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{Brush, Button, Kind},
};

const DETAIL: Style = Style::new(13, 400);

impl ImageView {
    pub(super) fn paint_header(&self, brush: &mut Brush, layout: &Layout, now: u64) {
        let multiple = self.paths.len() > 1;
        let controls = self.controls(layout);
        let [(_, zoom), (_, previous), (_, next), ..] = controls;
        let close = layout.button(Control::Close);
        let title = Rect::from_edges(layout.card.x + 16, close.y, zoom.x - 16, close.bottom());
        let index = self.displayed_index();
        self.paint_title(brush, title, index);

        if self.base.is_some() {
            self.paint_zoom(brush, layout, zoom, now);
        }

        if multiple {
            let count = Rect::from_edges(previous.right(), previous.y, next.x, next.bottom());
            let total = self.paths.len();
            let position = if total > 999 {
                format!("{}/{total}", index + 1)
            } else {
                format!("{} of {total}", index + 1)
            };
            brush.label(&position, DETAIL, count, brush.theme.text1);
        }

        if let Some(separator) = layout.separator(multiple) {
            brush.separator(separator);
        }

        for (control, area) in controls {
            let button = match control {
                Control::Previous if multiple => Button::icon(area, IconKind::ChevronLeft, 0),
                Control::Next if multiple => Button::icon(area, IconKind::ChevronRight, 1),
                Control::Open if layout.standalone => Button::glyph(area, IconKind::Folder, 2, 18),
                Control::Close => Button::glyph(area, IconKind::Close, 3, 20),
                _ => continue,
            };
            button.paint(brush, self.button_state(layout, control, area));
        }
    }

    fn paint_title(&self, brush: &mut Brush, mut area: Rect, index: usize) {
        if let Some(frame) = &self.base
            && area.width >= 176
        {
            let info = if self.loading() {
                "Loading…".to_owned()
            } else {
                format!("{} × {}", frame.image.width, frame.image.height)
            };
            let detail = Rect::new(area.right() - 112, area.y, 112, area.height);
            brush.label_right(&info, DETAIL, detail, brush.theme.text2);
            area.width -= 128;
        }

        let name = self
            .paths
            .get(index)
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy());
        brush.label_left(
            name.as_deref().unwrap_or("Image Viewer"),
            Style::new(14, 400),
            area,
            brush.theme.text1,
        );
    }

    /// The zoom as a percentage. It is tinted while zoomed in; a click toggles fit.
    fn paint_zoom(&self, brush: &mut Brush, layout: &Layout, area: Rect, now: u64) {
        let scale = self
            .geometry(layout)
            .map_or(1.0, |geometry| self.zoom.place(geometry, now).scale);
        let label = format!("{}%", (scale * 100.0).round());
        let mut button = Button::new(area, &label).kind(Kind::Plain).radius(8);

        if self.zoom.zoomed() {
            button = button
                .fill(brush.theme.soft)
                .ink_color(brush.theme.accent_text);
        }

        let state: State = self.button_state(layout, Control::Zoom, area);
        button.paint(brush, state);
    }
}
