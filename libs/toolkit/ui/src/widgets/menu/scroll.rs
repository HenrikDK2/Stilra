//! Animated scroll of a menu that is taller than its surface: wheel, touchpad and key reveal.
//!
//! A host that never calls [`Menu::set_frame`] keeps the old behaviour: reveals jump and no
//! frames are asked for. A host that does feeds its frame clock before each paint, ticks the
//! menu there and requests another frame only while [`Menu::scroll_animating`].

use super::{Menu, popup::height_of};
use crate::{
    Rect,
    scroll::{Scroller, Tuning},
};

use super::popup::PopupItem;

/// Full height of a popup's rows and separators.
pub(super) fn content_height<'a>(count: usize, items: &impl Fn(usize) -> PopupItem<'a>) -> i32 {
    (0..count).map(|index| height_of(items(index))).sum()
}

impl Menu {
    /// Gives the menu the host's frame clock (monotonic nanoseconds) and motion preference.
    pub fn set_frame(&mut self, now: u64, animate: bool) {
        self.frame = Some((now, animate));
    }

    fn clock(&self) -> u64 {
        self.frame.map_or(0, |(now, _)| now)
    }

    pub fn scroll_animating(&self) -> bool {
        self.scroller.animating()
    }

    /// Advances the glide to the frame clock; returns whether the rows moved and whether more
    /// frames are due.
    pub fn scroll_tick(&mut self) -> (bool, bool) {
        self.sync_tuning();
        let animating = self.scroller.tick(self.clock());
        let moved = std::mem::replace(&mut self.scroll, self.scroller.offset()) != self.scroll;

        (moved, animating)
    }

    fn sync_tuning(&mut self) {
        let animate = matches!(self.frame, Some((_, true)));

        if self.scroller.tuning().animate != animate {
            self.scroller.set_tuning(if animate {
                Tuning::default()
            } else {
                Tuning::reduced()
            });
        }
    }

    /// Adopts the content range and any outside write to the offset.
    pub(super) fn sync_scroll(&mut self, max: i32) {
        self.sync_tuning();
        self.scroller.set_range(f64::from(max));

        if self.scroll != self.scroller.offset() {
            self.scroller.jump(f64::from(self.scroll));
        }

        self.scroll = self.scroller.offset();
    }

    /// Glides to `target`, or jumps when the host never gave a frame clock or motion is reduced.
    pub(super) fn scroll_to(&mut self, target: i32) {
        self.scroller.scroll_to(self.clock(), f64::from(target));
        self.scroll = self.scroller.offset();
    }

    /// Goal of the running glide, or the resting offset.
    pub(super) fn scroll_goal(&self) -> i32 {
        self.scroller.goal().round() as i32
    }

    /// Lets `apply` feed a wheel or touchpad frame to a [`Menu::paint_popup`] list; returns
    /// whether the rows moved at once.
    pub fn scroll_popup<'a>(
        &mut self,
        area: Rect,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
        apply: impl FnOnce(&mut Scroller),
    ) -> bool {
        let inner = area.inset(Self::POPUP_ROW_INSET);
        let max = (content_height(count, &items) - inner.height).max(0);
        self.sync_scroll(max);
        apply(&mut self.scroller);

        std::mem::replace(&mut self.scroll, self.scroller.offset()) != self.scroll
    }

    /// Same for a uniform-row list painted with [`Menu::paint_indexed`].
    pub fn scroll_list(
        &mut self,
        area: Rect,
        count: usize,
        apply: impl FnOnce(&mut Scroller),
    ) -> bool {
        let max = (self.content_height(count) - area.height).max(0);
        self.sync_scroll(max);
        apply(&mut self.scroller);

        std::mem::replace(&mut self.scroll, self.scroller.offset()) != self.scroll
    }
}
