impl crate::State {
    /// The clock moved to a new minute: clock widgets, live timers, finished launches.
    pub(crate) fn minute_tick(&mut self, content: &mut crate::Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.calendar.month.today = content.clock.local_date;
            screen.invalidate_clock();
            screen.trim_rail_pixels();
        }

        self.live.tick();

        // opt-switch: owner=lead since=2026-12-17
        if stilra_sys::opt!("panel-minute-heap-trim")
            && self.screens.iter().all(|(_, s)| s.drawer.is_none())
        {
            stilra_sys::opt_active!("panel-minute-heap-trim");
            stilra_sys::memory::release_unused_heap();
        }
    }
}
