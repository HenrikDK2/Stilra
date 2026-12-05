use crate::{Content, State};

impl State {
    /// Advances the queued icon loads by one bounded step on an idle turn; repaints the
    /// dock widgets and detail cards showing an icon once it is cached.
    pub(super) fn load_icon(&mut self, content: &mut Content) {
        let start = std::time::Instant::now();
        let finished = content.icons.load_next();
        let elapsed = start.elapsed();

        let loaded = finished.as_ref().and_then(Option::as_ref);

        if let Some(app_id) = loaded {
            for screen in self.screens.values_mut() {
                screen.invalidate_app_icon(app_id);
            }
        }

        // Entries, retained bytes, whether a repaint follows, and the step time in ns;
        // printed when an icon finishes. Every step prints its own time.
        if content.measure {
            eprintln!("icon-step {}", elapsed.as_nanos());

            if finished.is_some() {
                eprintln!(
                    "icon-cache {} {} {} {}",
                    content.icons.entries(),
                    content.icons.retained_bytes(),
                    u8::from(loaded.is_some()),
                    elapsed.as_nanos()
                );
            }
        }
    }

    /// Signals the benchmark once the icon queue drains and all its repaints are committed.
    pub(super) fn report_icons_idle(&self, content: &Content, pending: &mut bool) {
        if *pending
            && !content.icons.has_pending()
            && self
                .screens
                .values()
                .all(|screen| !screen.dirty.iter().any(|dirty| *dirty))
        {
            eprintln!("panel-icons-idle");
            *pending = false;
        }
    }
}
