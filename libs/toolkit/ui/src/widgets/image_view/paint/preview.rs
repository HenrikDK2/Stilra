//! Embedded Files preview. The viewport and controls are independent of decode progress.
use super::{
    Brush, Button, Control, Frame, IconKind, ImageView, Layout, Modal, Rect, Style, image_bounds,
};

const INSET: i32 = 12;
const DETAIL: Style = Style::new(13, 400);

impl Layout {
    pub(super) fn preview(outer: Rect) -> Self {
        let card = outer.inset(INSET);
        let close = Rect::new(card.right() - 44, card.y + 8, 36, 36);
        let next = close.offset(-56, 0);
        let previous = next.offset(-112, 0);
        let stage = Rect::from_edges(
            card.x + INSET,
            close.bottom() + 8,
            card.right() - INSET,
            card.bottom() - INSET,
        );
        Self {
            outer,
            card,
            stage,
            buttons: [
                (Control::Open, Rect::default()),
                (Control::Previous, previous),
                (Control::Next, next),
                (Control::Close, close),
            ],
            standalone: false,
        }
    }
}

impl ImageView {
    pub(super) fn paint_preview(&self, brush: &mut Brush, layout: &Layout) {
        Modal::paint_scrim(brush, layout.outer);
        Modal::at(layout.card, 1).paint_card(brush);
        let [_, (_, previous), (_, next), (_, close)] = layout.buttons;
        let multiple = self.paths.len() > 1;
        let right = if multiple { previous.x } else { close.x };
        let title = Rect::from_edges(layout.card.x + 16, close.y, right - 16, close.bottom());
        let index = self.displayed_index();
        self.preview_title(brush, title, index);
        if multiple {
            let count = Rect::from_edges(previous.right(), previous.y, next.x, next.bottom());
            let total = self.paths.len();
            let position = if total > 999 {
                format!("{}/{total}", index + 1)
            } else {
                format!("{} of {total}", index + 1)
            };
            brush.label(&position, DETAIL, count, brush.theme.text1);
            brush.separator(Rect::new(close.x - 10, close.y + 8, 1, 20));
        }

        for (control, area) in layout.buttons {
            let button = match control {
                Control::Previous if multiple => Button::icon(area, IconKind::ChevronLeft, 0),
                Control::Next if multiple => Button::icon(area, IconKind::ChevronRight, 1),
                Control::Close => Button::glyph(area, IconKind::Close, 2, 20),
                _ => continue,
            };
            button.paint(brush, self.button_state(layout, control, area));
        }

        if let Some(frame) = &self.base {
            paint_picture(brush, layout.stage, frame);
        } else {
            let label = if self.failed {
                "This image could not be opened"
            } else {
                "Loading image…"
            };
            brush.label(label, Modal::BODY, layout.stage, brush.theme.text2);
        }
    }

    fn preview_title(&self, brush: &mut Brush, mut area: Rect, index: usize) {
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
}

fn paint_picture(brush: &mut Brush, stage: Rect, frame: &Frame) {
    // Fit once in buffer pixels. A small picture keeps a 1:1 mapping even at fractional scale.
    let stage = stage.scaled(brush.painter.scale());
    let size = (frame.image.width, frame.image.height);
    let image = if size.0 <= stage.width as usize && size.1 <= stage.height as usize {
        stage.place(size.0 as i32, size.1 as i32, 0.5, 0.5)
    } else {
        image_bounds(stage, size)
    };
    brush
        .painter
        .canvas
        .blit_premultiplied_opacity(&frame.image.pixels, size, image.raster(), 255);
}
