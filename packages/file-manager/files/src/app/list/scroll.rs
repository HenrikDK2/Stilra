use super::List;
use crate::app::layout::Layout;

impl List {
    /// Folds layout changes and outside writes to `scroll` (navigation, resize, zoom) into the
    /// scroller as jumps, so the animator never fights them. An outside write is any `scroll`
    /// the scroller did not itself publish last.
    pub fn sync_scroller(&mut self, layout: Layout) {
        let max = layout.list.max_scroll(self.entries.visible().len());
        self.scroller.set_range(f64::from(max));

        if self.scroll != self.scroll_published {
            self.scroller.jump(f64::from(self.scroll));
            self.scroll = self.scroller.offset();
            self.scroll_published = self.scroll;
        }
    }

    /// Advances the animation and publishes its offset to `scroll`. Returns whether `scroll`
    /// moved and whether more frames are needed. Call [`List::sync_scroller`] first.
    pub fn tick_scroller(&mut self, now: u64) -> (bool, bool) {
        let animating = self.scroller.tick(now);
        let offset = self.scroller.offset();
        let moved = offset != self.scroll;
        self.scroll = offset;
        self.scroll_published = offset;

        (moved, animating)
    }

    /// Animates just far enough to show `index`, chaining from any scroll already under way.
    pub fn reveal(&mut self, index: usize, layout: Layout, now: u64) {
        self.reveal_with(index, layout, now, 0);
    }

    /// Like [`List::reveal`], also keeping `extra` pixels below the cell in view.
    pub fn reveal_with(&mut self, index: usize, layout: Layout, now: u64, extra: i32) {
        self.sync_scroller(layout);
        let goal = self.scroller.goal().round() as i32;
        let target = layout.list.reveal_with(index, goal, extra);

        if target != goal {
            self.scroller.scroll_to(now, f64::from(target));
            // Reduced motion and far jumps move at once; keep the painted offset in step.
            self.scroll = self.scroller.offset();
            self.scroll_published = self.scroll;
        }
    }
}
