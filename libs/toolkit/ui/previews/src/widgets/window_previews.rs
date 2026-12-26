use std::ops::Range;

use crate::{IconKind, Rect, Rgba, ViewportGrid};
use crate::{grid::Step, icon::Icons, interact::State, text::Style};

use super::{Brush, Button};

const INSET: i32 = 8;
const CARD_INSET: i32 = 4;
const HEADER: i32 = 28;
const GAP: i32 = 4;
const RADIUS: i32 = 12;
const GRID_INSET: i32 = 12;
const GRID_GAP: i32 = 16;
const SCROLL_GUTTER: i32 = 12;

/// Action hit in the current preview layout, carrying its card index.
/// ```text
/// use stilra_ui_previews::widgets::{PreviewAction, WindowPreviews};
/// let previews = WindowPreviews::new(1);
/// assert_eq!(previews.hit_action(16, 50), Some(PreviewAction::Activate(0)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewAction {
    Activate(usize),
    Close(usize),
}

/// A preview row for one or two windows, or a compact scrollable grid for larger groups.
///
/// ```text
/// use stilra_ui_previews::widgets::WindowPreviews;
/// let mut previews = WindowPreviews::new(6);
/// previews.resize((800, 600));
/// assert_eq!(previews.visible(), 0..4);
/// assert_eq!(previews.hit(16, 50), Some((0, false)));
/// ```
pub struct WindowPreviews {
    bounds: Rect,
    available: (i32, i32),
    count: usize,
    grid: ViewportGrid,
    image: (i32, i32),
    scroll: i32,
}

impl WindowPreviews {
    pub fn new(count: usize) -> Self {
        Self::fit(count, (i32::MAX, i32::MAX))
    }

    fn fit(count: usize, available: (i32, i32)) -> Self {
        let compact = count > 2;

        let (inset, gap, gutter, image_width, image_height, max_rows) = if compact {
            (GRID_INSET, GRID_GAP, SCROLL_GUTTER, 160, 100, 2)
        } else {
            (INSET, GAP, 0, 214, 134, 1)
        };
        let max_width = available.0.saturating_sub(2 * inset + gutter).max(1);
        let max_height = available.1.saturating_sub(2 * inset).max(1);
        let card_width = image_width + 2 * CARD_INSET;
        let header = HEADER + 2 * CARD_INSET;
        let card_height = image_height + header;

        let columns = if count >= 2 && max_width >= 2 * card_width + gap {
            2
        } else {
            1
        };

        let rows = if max_rows == 2 && max_height >= 2 * card_height + gap {
            2
        } else {
            1
        };
        let card_width = card_width.min(max_width);
        let card_height = card_height.min(max_height);
        let width = columns * card_width + (columns - 1) * gap;
        let height = rows * card_height + (rows - 1) * gap;
        let grid = ViewportGrid::in_rect(Rect::new(inset, inset, width, height))
            .columns(columns)
            .row_height(card_height)
            .gap(gap);

        Self {
            bounds: Rect::new(0, 0, width + 2 * inset + gutter, height + 2 * inset),
            available,
            count,
            grid,
            image: (
                (card_width - 2 * CARD_INSET).max(1),
                (card_height - header).max(1),
            ),
            scroll: 0,
        }
    }

    pub fn size(&self) -> (i32, i32) {
        if self.count == 0 {
            (0, 0)
        } else {
            (self.bounds.width, self.bounds.height)
        }
    }

    pub fn image_size(&self) -> (i32, i32) {
        self.image
    }

    fn card(&self, index: usize) -> Rect {
        self.grid.cell(index, self.scroll)
    }

    fn compact(&self) -> bool {
        self.count > 2
    }

    pub fn resize(&mut self, available: (i32, i32)) {
        if self.available != available {
            self.reflow(self.count, available);
        }
    }

    pub fn set_count(&mut self, count: usize) {
        if self.count != count {
            self.reflow(count, self.available);
        }
    }

    fn reflow(&mut self, count: usize, available: (i32, i32)) {
        let first = self.visible().start.min(count.saturating_sub(1));
        *self = Self::fit(count, available);
        let top = self.grid.cell(first, 0).y - self.grid.area().y;
        self.scroll = self.grid.scroll_rows(count, 0, self.grid.row_at(top));
    }

    pub fn visible(&self) -> Range<usize> {
        self.grid.visible(self.count, self.scroll)
    }

    pub fn step(&self, index: usize, direction: Step) -> usize {
        if self.compact() {
            return self.grid.step(index, self.count, direction);
        }

        match direction {
            Step::Left | Step::Up => index.saturating_sub(1),
            Step::Right | Step::Down => (index + 1).min(self.count.saturating_sub(1)),
        }
    }

    pub fn reveal(&mut self, index: usize) {
        self.scroll = self.grid.reveal(index, self.scroll);
    }

    pub fn scroll_rows(&mut self, rows: i32) -> bool {
        let old = self.scroll;
        self.scroll = self.grid.scroll_rows(self.count, self.scroll, rows);

        old != self.scroll
    }

    /// Area the cards scroll in; paint cards clipped to it.
    pub fn viewport(&self) -> Rect {
        self.grid.area()
    }

    /// Pixel scroll offset.
    pub fn offset(&self) -> i32 {
        self.scroll
    }

    pub fn max_offset(&self) -> i32 {
        self.grid.max_scroll(self.count)
    }

    /// Adopt a pixel offset from a scroll animator, clamped to the content.
    pub fn set_offset(&mut self, offset: i32) {
        self.scroll = offset.clamp(0, self.max_offset());
    }

    /// Offset that brings `index` into view when the scroll sits at `from`.
    pub fn reveal_from(&self, index: usize, from: i32) -> i32 {
        self.grid.reveal(index, from)
    }

    /// Offset a press at `(x, y)` in the scrollbar gutter asks for, on a row boundary.
    pub fn seek_offset(&self, x: i32, y: i32) -> Option<i32> {
        if !self.scrollbar_hit(x, y) {
            return None;
        }

        let track = self.track();
        let last = self.grid.row_at(self.max_offset());
        let row = ((y - track.y) * last + track.height / 2) / track.height;

        Some(self.grid.scroll_rows(self.count, 0, row))
    }

    fn track(&self) -> Rect {
        let area = self.grid.area();
        Rect::new(area.right() + 8, area.y, 4, area.height)
    }

    /// Scroll toward the point pressed in the scrollbar gutter.
    pub fn seek(&mut self, x: i32, y: i32) -> bool {
        let max = self.grid.max_scroll(self.count);
        let track = self.track();

        if !self.scrollbar_hit(x, y) {
            return false;
        }

        let last = self.grid.row_at(max);
        let row = ((y - track.y) * last + track.height / 2) / track.height;

        self.scroll_rows(row - self.grid.row_at(self.scroll))
    }

    /// Hit area for the scrollbar's seek action.
    pub fn scrollbar_hit(&self, x: i32, y: i32) -> bool {
        self.compact()
            && self.grid.max_scroll(self.count) != 0
            && self.track().inset(-6).contains(x, y)
    }

    fn close(card: Rect) -> Rect {
        Rect::new(card.right() - 27, card.y + 3, 24, 24)
    }

    /// Returns the card and whether the pointer is over its close button.
    pub fn hit(&self, x: i32, y: i32) -> Option<(usize, bool)> {
        self.hit_action(x, y).map(|action| match action {
            PreviewAction::Activate(index) => (index, false),
            PreviewAction::Close(index) => (index, true),
        })
    }

    pub fn hit_action(&self, x: i32, y: i32) -> Option<PreviewAction> {
        let index = self.grid.hit(x, y, self.scroll, self.count)?;

        Some(if Self::close(self.card(index)).contains(x, y) {
            PreviewAction::Close(index)
        } else {
            PreviewAction::Activate(index)
        })
    }

    pub fn paint(&self, brush: &mut Brush, scrollbar_tint: f32) {
        brush.popover(self.bounds, RADIUS, true);

        let max = self.grid.max_scroll(self.count);

        if self.compact() && max > 0 {
            let track = self.track();
            brush.painter.fill(
                track,
                2,
                Rgba {
                    alpha: 30,
                    ..brush.theme.text2
                },
            );
            brush.scroll_thumb(track, self.scroll, max);
            brush.tint(
                track,
                2,
                Rgba {
                    alpha: 90,
                    ..brush.theme.text1
                },
                scrollbar_tint,
            );
        }
    }

    /// Paint one card. The close button reserves space even when hidden.
    pub fn paint_card(
        &self,
        brush: &mut Brush,
        (icons, app): (&mut Icons, &str),
        title: &str,
        image: Option<((usize, usize), &[u32])>,
        (index, hover, selected, (card_tint, close_tint)): (usize, bool, bool, (f32, f32)),
    ) {
        let card = self.card(index);

        brush.tint(
            card,
            8,
            Rgba {
                alpha: 47,
                ..brush.theme.text1
            },
            if selected {
                0.65_f32.max(card_tint)
            } else {
                card_tint
            },
        );

        if selected && self.compact() {
            brush.painter.focus_ring_gap(card, 8, 3, brush.theme);
        }

        let icon = Rect::new(card.x + 7, card.y + 4, 20, 20);

        if !brush.painter.app_icon(icons, app, icon, 16) {
            brush
                .painter
                .glyph(0, IconKind::File, icon, 16, brush.theme.text2);
        }

        let close = Self::close(card);
        let label = Rect::new(icon.right() + 5, card.y, close.x - icon.right() - 9, HEADER);
        brush.label_left(title, Style::new(13, 500), label, brush.theme.text1);

        if hover || self.compact() || card_tint > 0.0 {
            Button::icon(close, IconKind::Close, 1)
                .pointer_tint(close_tint)
                .paint(brush, State::default());
        }

        if let Some(((width, height), pixels)) = image.filter(|((w, h), _)| *w != 0 && *h != 0) {
            let (max_width, max_height) = self.image;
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
