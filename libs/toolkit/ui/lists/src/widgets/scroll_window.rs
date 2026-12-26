mod details;
pub use details::DetailList;

use std::ops::Range;

use crate::scroll::{Scroller, Tuning};

/// Pixel scroll of a fixed-pitch row list behind a window of `rows` rows, animated by the shared
/// [`Scroller`]. The host feeds wheel and touchpad frames through [`ScrollWindow::feed`], ticks
/// it each frame and requests another frame only while [`ScrollWindow::animating`].
///
/// ```
/// use stilra_ui_lists::widgets::ScrollWindow;
/// let mut window = ScrollWindow::new(30, 6, 40);
/// window.reveal(10, 0);
/// while window.tick(window.clock() + 8_000_000).1 {}
/// assert_eq!(window.offset(), 30 * 5);
/// ```
#[derive(Clone, Debug)]
pub struct ScrollWindow {
    scroller: Scroller,
    offset: i32,
    pitch: i32,
    height: i32,
    count: usize,
}

impl ScrollWindow {
    pub fn new(pitch: i32, rows: usize, count: usize) -> Self {
        let pitch = pitch.max(1);
        Self::with_height(pitch, rows.max(1) as i32 * pitch, count)
    }

    /// Use the full viewport when its edges can cut through two different rows.
    pub fn with_height(pitch: i32, height: i32, count: usize) -> Self {
        let mut window = Self {
            scroller: Scroller::default(),
            offset: 0,
            pitch: pitch.max(1),
            height: height.max(1),
            count,
        };

        window.set_count(count);

        window
    }

    /// Largest offset, in pixels.
    pub fn max(&self) -> i32 {
        (self.count as i32 * self.pitch - self.height).max(0)
    }

    pub fn set_count(&mut self, count: usize) {
        self.count = count;
        self.scroller.set_range(f64::from(self.max()));
        self.offset = self.scroller.offset();
    }

    /// Reduced motion makes every scroll a jump.
    pub fn set_animate(&mut self, animate: bool) {
        if self.scroller.tuning().animate != animate {
            self.scroller.set_tuning(if animate {
                Tuning::default()
            } else {
                Tuning::reduced()
            });
            self.offset = self.scroller.offset();
        }
    }

    /// Time of the animator's last event or tick, nanoseconds.
    pub fn clock(&self) -> u64 {
        self.scroller.clock()
    }

    /// Painted offset in pixels.
    pub fn offset(&self) -> i32 {
        self.offset
    }

    /// First row that shows at all.
    pub fn first(&self) -> usize {
        (self.offset / self.pitch) as usize
    }

    /// Rows that show at least partly; paint them clipped to the window.
    pub fn visible(&self) -> Range<usize> {
        let end = (self.offset + self.height - 1) / self.pitch + 1;
        self.first()..(end as usize).min(self.count)
    }

    /// Top of `index` relative to the window top.
    pub fn row_top(&self, index: usize) -> i32 {
        index as i32 * self.pitch - self.offset
    }

    /// Row under `y`, measured from the window top, when it lies inside the window.
    pub fn row_at(&self, y: i32) -> Option<usize> {
        if y < 0 || y >= self.height {
            return None;
        }

        let index = (y + self.offset) / self.pitch;

        ((index as usize) < self.count).then_some(index as usize)
    }

    /// Lets `apply` drive the animator (a wheel or touchpad frame); returns whether the offset
    /// moved at once.
    pub fn feed(&mut self, apply: impl FnOnce(&mut Scroller)) -> bool {
        apply(&mut self.scroller);

        std::mem::replace(&mut self.offset, self.scroller.offset()) != self.offset
    }

    /// Animates just far enough to show `index`, chaining from a scroll under way.
    pub fn reveal(&mut self, index: usize, now: u64) {
        let goal = self.scroller.goal().round() as i32;
        let top = index as i32 * self.pitch;
        let window = self.height;

        let target = if self.pitch > window && (top..=top + self.pitch - window).contains(&goal) {
            goal
        } else if top < goal {
            top
        } else if top + self.pitch > goal + window {
            top + self.pitch - window
        } else {
            goal
        };

        if target != goal {
            self.scroller.scroll_to(now, f64::from(target));
            self.offset = self.scroller.offset();
        }
    }

    /// Jumps to row `first` without animation (a new filter, a reset).
    pub fn jump_to_row(&mut self, first: usize) {
        self.scroller.jump(first as f64 * f64::from(self.pitch));
        self.offset = self.scroller.offset();
    }

    pub fn animating(&self) -> bool {
        self.scroller.animating()
    }

    /// Advances to `now`; returns whether the offset moved and whether more frames are due.
    pub fn tick(&mut self, now: u64) -> (bool, bool) {
        let animating = self.scroller.tick(now);
        let moved = std::mem::replace(&mut self.offset, self.scroller.offset()) != self.offset;

        (moved, animating)
    }
}

#[cfg(test)]
mod tests;
