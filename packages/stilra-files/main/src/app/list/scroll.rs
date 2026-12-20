use super::List;
use crate::app::layout::Layout;

#[cfg(test)]
mod tests;

impl List {
    /// Folds layout changes and outside writes to `scroll` (navigation, resize, zoom) into the
    /// scroller as jumps, so the animator never fights them. An outside write is any `scroll`
    /// the scroller did not itself publish last.
    pub fn sync_scroller(&mut self, layout: Layout) {
        let max = layout.max_scroll(self.entries.visible().len());
        self.scroller.set_range(f64::from(max));

        if self.scroll != self.scroll_published {
            self.scroller.jump(f64::from(self.scroll));
            self.scroll = self.scroller.offset();
            self.scroll_published = self.scroll;
        }
    }

    /// Advances the animation and publishes its offset to `scroll`. Returns whether `scroll`
    /// moved and whether more frames are needed. Call [`List::sync_scroller`] first. While the
    /// glide runs, the offset floors to a multiple of `step` (see `stilra_app::scroll_step`)
    /// so each frame's change is whole physical pixels and can be copied at fractional scales.
    pub fn tick_scroller(&mut self, now: u64, step: i32) -> (bool, bool) {
        let animating = self.scroller.tick(now);
        let mut offset = self.scroller.offset();
        let remaining = (self.scroller.goal() - self.scroller.position()).abs();

        // opt-switch: owner=lead since=2026-12-17
        if animating
            && step > 1
            && remaining >= f64::from(step)
            && stilra_sys::opt!("scroll-snap-fractional")
        {
            stilra_sys::opt_active!("scroll-snap-fractional");
            offset -= offset % step;
        }

        let moved = offset != self.scroll;
        self.scroll = offset;
        self.scroll_published = offset;

        (moved, animating)
    }

    /// Next frame wakeup while the list scroll is animating without a pending Wayland frame.
    pub fn scroll_deadline(&self, now: u64, awaiting_frame: bool) -> Option<u64> {
        (!awaiting_frame && self.scroller.animating()).then_some(now + stilra_app::SCROLL_FRAME_NS)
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

    /// Preserves the scrolled viewport and focus after in-place entry removals.
    pub fn finish_removal(&mut self, layout: Layout, focus: crate::app::filter::Focus) {
        let count = self.entries.visible().len();
        self.scroll = self.scroll.clamp(0, layout.max_scroll(count));
        focus.restore(self);
    }
}
