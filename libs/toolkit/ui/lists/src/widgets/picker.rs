use crate::{Rect, interact::State, text::Style};

use super::{Brush, Button, Row, ScrollWindow};

/// A full-page choice list with shared hit bounds, selection and keyboard movement. Rows
/// scroll by pixels on the shared animator; the host feeds wheel frames through
/// [`PickerList::window_mut`], ticks it per frame and asks for another frame only while it
/// animates.
///
/// ```
/// use stilra_ui_lists::widgets::PickerList;
/// let mut picker = PickerList::new(40);
/// picker.step(7, 0);
/// assert_eq!(picker.selected(), Some(7));
/// ```
pub struct PickerList {
    window: ScrollWindow,
    selected: usize,
    count: usize,
    rows: usize,
}

const PITCH: i32 = 33;
const TOP: i32 = 48;

impl PickerList {
    pub fn new(count: usize) -> Self {
        Self {
            window: ScrollWindow::new(PITCH, 10, count),
            selected: 0,
            count,
            rows: 10,
        }
    }

    /// The pixel scroll: wheel and touchpad frames, frame ticks, reduced motion.
    pub fn window_mut(&mut self) -> &mut ScrollWindow {
        &mut self.window
    }

    pub fn selected(&self) -> Option<usize> {
        (self.selected < self.count).then_some(self.selected)
    }

    /// Moves the selection and glides just far enough to show it.
    pub fn step(&mut self, delta: isize, now: u64) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.count.saturating_sub(1));
        self.window.reveal(self.selected, now);
    }

    /// The rows' viewport inside `area`; list content paints clipped to it.
    pub fn viewport(&self, area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.y + TOP,
            area.width,
            self.rows as i32 * PITCH - 1,
        )
    }

    fn row(&self, area: Rect, index: usize) -> Rect {
        Rect::new(
            area.x,
            area.y + TOP + self.window.row_top(index),
            area.width,
            32,
        )
    }

    pub fn back(area: Rect) -> Rect {
        Rect::new(area.right() - 76, area.y, 76, 32)
    }

    pub fn hit(&self, area: Rect, x: i32, y: i32) -> Option<usize> {
        if !self.viewport(area).contains(x, y) {
            return None;
        }

        let index = self.window.row_at(y - area.y - TOP)?;

        self.row(area, index).contains(x, y).then_some(index)
    }

    pub fn paint<'a>(
        &self,
        brush: &mut Brush,
        area: Rect,
        title: &str,
        label: impl Fn(usize) -> Option<&'a str>,
    ) {
        self.paint_feedback(brush, area, title, label, (0.0, |_| 0.0));
    }

    pub fn paint_feedback<'a>(
        &self,
        brush: &mut Brush,
        area: Rect,
        title: &str,
        label: impl Fn(usize) -> Option<&'a str>,
        (back, tint): (f32, impl Fn(usize) -> f32),
    ) {
        brush.label_ellipsized(
            title,
            Style::new(17, 650),
            Rect {
                height: 32,
                width: (area.width - 85).max(0),
                ..area
            },
            brush.theme.text1,
        );
        Button::new(Self::back(area), "Back")
            .pointer_tint(back)
            .paint(brush, State::default());

        let clip = brush.painter.clip();
        brush
            .painter
            .set_clip(clip.intersection(self.viewport(area)));

        for index in self.window.visible() {
            if let Some(text) = label(index) {
                let row = self.row(area, index);
                brush.tint(row, 7, brush.theme.hover, tint(index));
                Row::new(row, text)
                    .active(index == self.selected)
                    .paint(brush, State::default());
            }
        }

        brush.painter.set_clip(clip);

        let first = self.window.first();

        let summary = if self.count == 0 {
            "No choices available".to_owned()
        } else {
            format!(
                "{}–{} of {}",
                first + 1,
                (first + self.rows).min(self.count),
                self.count
            )
        };

        let summary_area = Rect {
            y: area.y + 54 + self.rows as i32 * PITCH,
            height: 23,
            ..area
        };

        brush.label_left(
            &summary,
            Style::new(12, 500),
            summary_area,
            brush.theme.text2,
        );
    }
}

#[test]
fn hit_stays_inside_painted_picker_at_every_row_phase() {
    let area = Rect::new(4, 8, 300, 450);
    let mut picker = PickerList::new(40);
    let clip = picker.viewport(area);
    for offset in 0..PITCH {
        picker
            .window_mut()
            .feed(|scroll| scroll.jump(f64::from(offset)));
        assert_eq!(picker.hit(area, 5, clip.bottom()), None);
        for y in clip.y..clip.bottom() {
            assert_eq!(
                picker.hit(area, 5, y),
                (0..40).find(|&index| picker.row(area, index).contains(5, y))
            );
        }
    }
}
