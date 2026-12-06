use crate::{IconKind, Rect, Rgba, icon::Icons, interact::State, text::Style};

use super::{Brush, IconButton};

const INSET: i32 = 8;
const CARD_INSET: i32 = 4;
const HEADER: i32 = 28;
const GAP: i32 = 4;
const RADIUS: i32 = 12;

/// Shared layout, hit targets and painting for a row of window previews.
///
/// ```
/// use stilra_ui::{Rect, widgets::WindowPreviews};
/// let (width, height) = WindowPreviews::size(2);
/// let previews = WindowPreviews::new(Rect::new(0, 0, width, height), 2);
/// assert_eq!(previews.hit(16, 50), Some((0, false)));
/// ```
pub struct WindowPreviews {
    bounds: Rect,
    count: usize,
}

impl WindowPreviews {
    pub const IMAGE_SIZE: (i32, i32) = (214, 134);
    const CARD_WIDTH: i32 = Self::IMAGE_SIZE.0 + 2 * CARD_INSET;
    const CARD_HEIGHT: i32 = HEADER + Self::IMAGE_SIZE.1 + 2 * CARD_INSET;

    pub fn new(bounds: Rect, count: usize) -> Self {
        Self { bounds, count }
    }

    pub fn capacity(width: i32) -> usize {
        ((width - 2 * INSET + GAP) / (Self::CARD_WIDTH + GAP)).max(1) as usize
    }

    pub fn size(count: usize) -> (i32, i32) {
        if count == 0 {
            return (0, 0);
        }

        (
            2 * INSET + count as i32 * (Self::CARD_WIDTH + GAP) - GAP,
            2 * INSET + Self::CARD_HEIGHT,
        )
    }

    fn card(&self, index: usize) -> Rect {
        Rect::new(
            self.bounds.x + INSET + index as i32 * (Self::CARD_WIDTH + GAP),
            self.bounds.y + INSET,
            Self::CARD_WIDTH,
            Self::CARD_HEIGHT,
        )
    }

    fn close(card: Rect) -> Rect {
        Rect::new(card.right() - 27, card.y + 3, 24, 24)
    }

    /// Returns the card and whether the pointer is over its close button.
    pub fn hit(&self, x: i32, y: i32) -> Option<(usize, bool)> {
        (0..self.count).find_map(|index| {
            let card = self.card(index);
            card.contains(x, y)
                .then(|| (index, Self::close(card).contains(x, y)))
        })
    }

    pub fn paint(&self, brush: &mut Brush) {
        brush.popover(self.bounds, RADIUS, true);
    }

    /// Paint one card. The close button reserves space even when hidden.
    pub fn paint_card(
        &self,
        brush: &mut Brush,
        (icons, app): (&mut Icons, &str),
        title: &str,
        image: Option<((usize, usize), &[u32])>,
        (index, hover, selected): (usize, Option<bool>, bool),
    ) {
        let card = self.card(index);

        if hover.is_some() || selected {
            brush.painter.fill(
                card,
                8,
                Rgba {
                    alpha: 30,
                    ..brush.theme.text1
                },
            );
        }

        let icon = Rect::new(card.x + 7, card.y + 4, 20, 20);

        if !brush.painter.app_icon(icons, app, icon, 16) {
            brush
                .painter
                .glyph(0, IconKind::File, icon, 16, brush.theme.text2);
        }

        let close = Self::close(card);
        let label = Rect::new(icon.right() + 5, card.y, close.x - icon.right() - 9, HEADER);
        brush.label_ellipsized(title, Style::new(13, 500), label, brush.theme.text1);

        if let Some(hover) = hover {
            IconButton::new(close, IconKind::Close).paint(
                brush,
                State {
                    hover,
                    ..State::default()
                },
                1,
            );
        }

        if let Some(((width, height), pixels)) = image.filter(|((w, h), _)| *w != 0 && *h != 0) {
            let (max_width, max_height) = Self::IMAGE_SIZE;
            let (w, h) = (width as i64, height as i64);
            let (mw, mh) = (i64::from(max_width), i64::from(max_height));

            let (w, h) = if w * mh > h * mw {
                (mw, (h * mw / w).max(1))
            } else {
                ((w * mh / h).max(1), mh)
            };
            let frame = Rect::new(
                card.x + CARD_INSET,
                card.y + HEADER + CARD_INSET,
                max_width,
                max_height,
            );
            let image = frame.place(w as i32, h as i32, 0.5, 0.5);
            brush.painter.image(image, 6, (width, height), pixels);
        }
    }
}
