//! Icon segments and their sliding selection highlight.
use super::{Brush, IconKind, Rect, Segmented, row_cell};

impl<const N: usize> Segmented<[IconKind; N]> {
    const SLIDE_NS: u64 = 150_000_000;

    /// Create icon segments with one sliding selection highlight.
    pub fn icons(icons: [IconKind; N], selected: usize) -> Self {
        assert!(selected < N);
        Self {
            items: icons,
            selected,
            slide: None,
        }
    }

    pub fn hit(&self, area: Rect, x: i32, y: i32) -> Option<usize> {
        if !area.contains(x, y) {
            return None;
        }

        (0..N).find(|&index| {
            let right = if index + 1 == N {
                area.right()
            } else {
                Self::cell(area, index).right()
            };
            x < right
        })
    }

    /// Retarget from the current highlight position. With motion off, snap to the segment.
    pub fn select(&mut self, selected: usize, now: u64, animate: bool) {
        assert!(selected < N);

        if !animate {
            self.slide = None;
        } else if selected != self.selected {
            self.slide = Some((self.position(now), now));
        }

        self.selected = selected;
    }

    /// Keep requesting compositor frames until the final position has been painted.
    pub fn needs_frame(&self) -> bool {
        self.slide.is_some()
    }

    pub fn paint(&mut self, brush: &mut Brush, area: Rect, now: u64) {
        self.paint_pointer_feedback(brush, area, now, |_| 0.0);
    }

    pub fn paint_pointer_feedback(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        now: u64,
        tint: impl Fn(usize) -> f32,
    ) {
        let theme = brush.theme;
        let position = self.position(now);
        let mut highlight = Self::cell(area, self.selected);
        let first = Self::cell(area, 0);
        highlight.x = first.x + (position * area.inset(2).width as f32 / N as f32) as i32;

        brush.painter.fill(area, 9, theme.card);
        brush.painter.fill(highlight, 7, theme.soft);

        for (index, &icon) in self.items.iter().enumerate() {
            let cell = Self::cell(area, index);
            brush.tint(cell, 7, theme.hover, tint(index));
            let weight = 1.0 - (index as f32 - position).abs().min(1.0);
            let ink = theme.text2.lerp(theme.accent_text, weight);
            brush.painter.file_symbol(icon, cell, 18, ink);
        }

        if self
            .slide
            .is_some_and(|(_, start)| now.saturating_sub(start) >= Self::SLIDE_NS)
        {
            self.slide = None;
        }
    }

    fn position(&self, now: u64) -> f32 {
        let target = self.selected as f32;
        let Some((origin, start)) = self.slide else {
            return target;
        };

        let progress = now.saturating_sub(start).min(Self::SLIDE_NS) as f32 / Self::SLIDE_NS as f32;

        origin + (target - origin) * progress * progress * (3.0 - 2.0 * progress)
    }

    fn cell(area: Rect, index: usize) -> Rect {
        let inner = area.inset(2);
        let left = inner.width * index as i32 / N as i32;
        let right = inner.width * (index + 1) as i32 / N as i32;

        row_cell(inner, left, right - left)
    }
}
