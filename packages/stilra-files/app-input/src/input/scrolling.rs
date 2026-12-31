use stilra_app::{ScrollFeed, wl::PointerEvent};
use stilra_sys::time::monotonic_ns;

use files_app_state::{App, Host};
use files_view::{paint::ScrollPaint, theme::Animations};

use super::marquee::MarqueeImpl;

pub trait ScrollingImpl {
    fn scroll_list(&mut self, event: PointerEvent);
    fn grab_scroll(&mut self);
    fn scroll_tick(&mut self, now: u64);
    fn apply_scroll(&mut self, now: u64);
    fn sync_scroll_tuning(&mut self);
}

impl<D: Host> ScrollingImpl for App<D> {
    /// Feeds a scroll frame to the list's scroller and applies the first step.
    fn scroll_list(&mut self, event: PointerEvent) {
        self.navigation.folder_sizes.cancel_lookahead();
        self.sync_scroll_tuning();
        self.list.sync_scroller(self.layout);
        self.input.scroll_feed.apply(&mut self.list.scroller, event);
        self.apply_scroll(monotonic_ns());
    }

    /// Stops a fling or glide where it is, for a click or key press.
    fn grab_scroll(&mut self) {
        self.list.scroller.grab(monotonic_ns());
    }

    /// Adopts outside writes to the offset, then moves the list to the animator's position for
    /// `now`. Runs every frame; keeps frames coming only while the scroll moves.
    fn scroll_tick(&mut self, now: u64) {
        self.sync_scroll_tuning();
        self.list.sync_scroller(self.layout);
        self.apply_scroll(now);
    }

    fn apply_scroll(&mut self, now: u64) {
        let step = stilra_app::scroll_step(self.window.target.scale());
        let (changed, animating) = self.list.tick_scroller(now, step);

        if !changed && !animating {
            return;
        }

        self.navigation.folder_sizes.cancel_lookahead();

        if changed {
            let (x, y) = self.input.at;
            self.list.hovered = self.list.hit(self.layout, x, y);
            self.refresh_marquee();

            if let ScrollPaint::Copy { pending, .. } = &mut self.scroll_paint {
                *pending = true;
            } else {
                self.damage.add(self.layout.list.area());
            }
        }
    }

    fn sync_scroll_tuning(&mut self) {
        let animate = self.settings.animations == Animations::On;

        if self.list.scroller.tuning().animate != animate {
            self.list.scroller.set_tuning(ScrollFeed::tuning(animate));
        }
    }
}
