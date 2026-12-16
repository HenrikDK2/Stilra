impl crate::State {
    /// The clock moved to a new minute: clock widgets, live timers, finished launches.
    pub(crate) fn minute_tick(&mut self, content: &mut crate::Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.calendar.month.today = content.clock.local_date;
            screen.invalidate_clock();
            screen.trim_rail_pixels();
        }

        self.live.tick();
    }
}
