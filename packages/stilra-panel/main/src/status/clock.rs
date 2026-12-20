impl crate::State {
    /// Release spare SHM slots, idle shape/text caches, and unused heap once overlays are closed.
    pub(crate) fn trim_idle_memory(&mut self, content: &mut crate::Content) {
        if !self
            .screens
            .iter()
            .all(|(_, s)| s.drawer.is_none() && s.popup.is_none())
        {
            return;
        }

        // PERF: reclaim spare SHM slots, shape masks, text caches, and glibc heap on idle/close.
        for (_, screen) in self.screens.iter_mut() {
            screen.trim_idle_caches();
        }
        self.screens.trim_released();
        content.text.trim_idle();

        // opt-switch: owner=lead since=2026-12-17
        if stilra_sys::opt!("panel-minute-heap-trim") {
            stilra_sys::opt_active!("panel-minute-heap-trim");
            stilra_sys::memory::release_unused_heap();
        }
    }

    /// The clock moved to a new minute: clock widgets, live timers, finished launches.
    pub(crate) fn minute_tick(&mut self, content: &mut crate::Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.calendar.month.set_today(content.clock.local_date);
            screen.invalidate_clock();
            screen.trim_idle_caches();
        }

        self.live.tick();
        self.trim_idle_memory(content);
    }
}
