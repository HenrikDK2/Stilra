use stilra_app::{ScrollFeed, ui::scroll::Scroller, wl::PointerEvent};

/// Frame interval to wake at while the scroll glides.
pub const FRAME_NS: u64 = 16_666_667;

/// Shared scroll animator for the results list. `Seek::scroll` stays the painted offset.
pub struct Scrolling {
    scroller: Scroller,
    feed: ScrollFeed,
    /// Largest offset, as of the last input that knew the layout.
    max: i32,
}

impl Default for Scrolling {
    /// Honors the session's reduced-motion preference: scrolls jump and ask for no frames.
    fn default() -> Self {
        Self {
            scroller: Scroller::new(ScrollFeed::tuning(ScrollFeed::session_animates())),
            feed: ScrollFeed::default(),
            max: 0,
        }
    }
}

impl Scrolling {
    /// Folds outside writes to `offset` (a new query, a reordered result) in as jumps.
    fn sync(&mut self, offset: &mut i32) {
        self.scroller.set_range(f64::from(self.max));

        if *offset != self.scroller.offset() {
            self.scroller.jump(f64::from(*offset));
        }

        *offset = self.scroller.offset();
    }

    /// Applies a scroll frame; returns whether the offset moved.
    pub fn input(&mut self, offset: &mut i32, max: i32, event: PointerEvent) -> bool {
        self.max = max;
        self.sync(offset);
        let before = *offset;
        self.feed.apply(&mut self.scroller, event);
        *offset = self.scroller.offset();

        *offset != before
    }

    /// Animates to the offset `target` picks from the current goal, chaining from a glide.
    pub fn reveal(
        &mut self,
        offset: &mut i32,
        max: i32,
        now: u64,
        target: impl FnOnce(i32) -> i32,
    ) {
        self.max = max;
        self.sync(offset);
        let goal = self.scroller.goal().round() as i32;
        let target = target(goal);

        if target != goal {
            self.scroller.scroll_to(now, f64::from(target));
        }
    }

    /// Advances to `now`; returns whether the offset moved and whether more frames are due.
    pub fn tick(&mut self, offset: &mut i32, now: u64) -> (bool, bool) {
        self.sync(offset);
        let animating = self.scroller.tick(now);
        let previous = std::mem::replace(offset, self.scroller.offset());

        (previous != *offset, animating)
    }
}
