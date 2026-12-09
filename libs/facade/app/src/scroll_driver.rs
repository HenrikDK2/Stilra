use crate::{ScrollFeed, ui::scroll::Scroller, wl::seat::PointerEvent};

/// Frame interval to wake at while a scroll glides and the surface has no frame callback.
pub const FRAME_NS: u64 = 16_666_667;

/// Shared scroll animator for a surface that keeps its own integer offset: wheel, touchpad, keys
/// and reveal all animate through one [`Scroller`]. The surface's `offset` stays the painted
/// position; any other write to it is adopted as a jump, so resizes and navigation never fight
/// the animation.
///
/// Idle costs nothing: [`ScrollDriver::tick`] reports whether more frames are due, so a surface
/// requests one only while the scroll moves.
///
/// ```
/// use stilra_app::ScrollDriver;
/// let mut driver = ScrollDriver::default();
/// let mut offset = 0;
/// driver.step(&mut offset, 2000, true, 0, 72.0);
/// let (moved, more) = driver.tick(&mut offset, 2000, true, 8_000_000);
/// assert!(moved && more && offset > 0);
/// ```
#[derive(Default)]
pub struct ScrollDriver {
    scroller: Scroller,
    feed: ScrollFeed,
}

impl ScrollDriver {
    /// Adopts range, motion preference and outside writes to `offset`.
    fn sync(&mut self, offset: &mut i32, max: i32, animate: bool) {
        if self.scroller.tuning().animate != animate {
            self.scroller.set_tuning(ScrollFeed::tuning(animate));
        }

        self.scroller.set_range(f64::from(max));

        if *offset != self.scroller.offset() {
            self.scroller.jump(f64::from(*offset));
        }

        *offset = self.scroller.offset();
    }

    /// Applies a pointer scroll frame; returns whether the offset moved right now.
    pub fn input(
        &mut self,
        offset: &mut i32,
        max: i32,
        animate: bool,
        event: PointerEvent,
    ) -> bool {
        self.sync(offset, max, animate);
        let before = *offset;
        self.feed.apply(&mut self.scroller, event);
        *offset = self.scroller.offset();

        *offset != before
    }

    /// Animates by `delta` pixels from the current goal, for keys and paging.
    pub fn step(&mut self, offset: &mut i32, max: i32, animate: bool, now: u64, delta: f64) {
        self.sync(offset, max, animate);
        self.scroller.scroll_by(now, delta);
        *offset = self.scroller.offset();
    }

    /// Animates to the offset `target` picks from the current goal, chaining from a glide.
    pub fn reveal(
        &mut self,
        offset: &mut i32,
        max: i32,
        animate: bool,
        now: u64,
        target: impl FnOnce(i32) -> i32,
    ) {
        self.sync(offset, max, animate);
        let goal = self.scroller.goal().round() as i32;
        let target = target(goal);

        if target != goal {
            self.scroller.scroll_to(now, f64::from(target));
            *offset = self.scroller.offset();
        }
    }

    /// Stops a fling or glide where it is, for a click or key press.
    pub fn grab(&mut self, now: u64) {
        self.scroller.grab(now);
    }

    /// True while frames are needed.
    pub fn animating(&self) -> bool {
        self.scroller.animating()
    }

    /// Advances to `now`; returns whether the offset moved and whether more frames are due.
    pub fn tick(&mut self, offset: &mut i32, max: i32, animate: bool, now: u64) -> (bool, bool) {
        self.sync(offset, max, animate);
        let animating = self.scroller.tick(now);
        let previous = std::mem::replace(offset, self.scroller.offset());

        (previous != *offset, animating)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn glides_settles_and_goes_idle() {
        let mut driver = ScrollDriver::default();
        let mut offset = 0;
        driver.step(&mut offset, 500, true, 0, 72.0);
        let mut last = 0;
        let mut now = 0;

        while {
            now += 8 * MS;
            let (_, more) = driver.tick(&mut offset, 500, true, now);
            assert!(offset >= last && offset <= 72, "monotonic ease-out");
            last = offset;
            more
        } {
            assert!(now < 2_000 * MS);
        }

        assert_eq!(offset, 72);
        assert!(!driver.animating());
        assert_eq!(
            driver.tick(&mut offset, 500, true, now + 8 * MS),
            (false, false)
        );
    }

    #[test]
    fn clamps_at_both_ends() {
        let mut driver = ScrollDriver::default();
        let mut offset = 0;
        driver.step(&mut offset, 40, true, 0, 500.0);
        driver.tick(&mut offset, 40, true, 2_000 * MS);
        assert_eq!(offset, 40);
        driver.step(&mut offset, 40, true, 2_001 * MS, -500.0);
        driver.tick(&mut offset, 40, true, 4_000 * MS);
        assert_eq!(offset, 0);
    }

    #[test]
    fn reduced_motion_jumps_without_frames() {
        let mut driver = ScrollDriver::default();
        let mut offset = 0;
        driver.step(&mut offset, 500, false, 0, 72.0);
        assert_eq!(offset, 72);
        assert!(!driver.animating());
    }

    #[test]
    fn outside_writes_become_jumps() {
        let mut driver = ScrollDriver::default();
        let mut offset = 0;
        driver.step(&mut offset, 500, true, 0, 300.0);
        offset = 10;
        let (_, more) = driver.tick(&mut offset, 500, true, 8 * MS);
        assert!(!more && offset == 10);
    }
}
