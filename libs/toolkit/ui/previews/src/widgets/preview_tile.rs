use super::Brush;
use crate::{Rect, interact::State, text::Style};

/// A selectable thumbnail with a centered aspect-fit image and one caption.
/// ```text
/// use stilra_ui_previews::{Rect, widgets::PreviewTile};
/// let tile = PreviewTile::new(Rect::new(0, 0, 280, 205), "Document");
/// assert_eq!(tile.preview().width, 264);
/// ```
pub struct PreviewTile<'a> {
    area: Rect,
    title: &'a str,
    image: Option<((usize, usize), &'a [u32])>,
}

impl<'a> PreviewTile<'a> {
    pub const INSET: i32 = 8;
    pub const CHROME_HEIGHT: i32 = 40;

    pub fn new(area: Rect, title: &'a str) -> Self {
        Self {
            area,
            title,
            image: None,
        }
    }

    pub fn with_image(mut self, size: (usize, usize), pixels: &'a [u32]) -> Self {
        self.image = Some((size, pixels));
        self
    }

    pub fn preview(&self) -> Rect {
        let inner = self.area.inset(Self::INSET);
        Rect::new(
            inner.x,
            inner.y,
            inner.width,
            self.area.height - Self::CHROME_HEIGHT,
        )
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        self.paint_feedback(brush, state, None);
    }

    /// Draw a tile with a sampled pointer tint.
    pub fn paint_feedback(&self, brush: &mut Brush, state: State, tint: Option<f32>) {
        let theme = brush.theme;

        if state.selected || (tint.is_none() && state.hover) {
            brush.painter.fill(self.area, 7, theme.card);
        }

        if !state.disabled
            && let Some(amount) = tint
        {
            let color = if state.selected {
                theme.hover
            } else {
                theme.card
            };
            brush.tint(self.area, 7, color, amount);
        }

        let preview = self.preview();
        brush.painter.fill(preview, 4, theme.card);

        if let Some((size, pixels)) = self.image {
            brush.painter.image_fit(preview, 4, size, pixels);
        }

        let caption = Rect::new(preview.x, preview.bottom() + 8, preview.width, 16);

        let ink = if state.disabled {
            theme.text3
        } else {
            theme.text1
        };
        brush.label_left(self.title, Style::new(13, 400), caption, ink);

        if state.selected || state.focus {
            brush.painter.ring(self.area, 7, 1, theme.accent);
        }
    }
}
