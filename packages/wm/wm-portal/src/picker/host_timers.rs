//! Thumbnail subscriptions and the host's single timer: thumbnail pacing and
//! consent arming.
use super::{host::Host, images::Subject, model::Tab, thumbs};
use std::time::Duration;

impl Host {
    /// Subjects whose thumbnails the current tab shows.
    pub(super) fn sync_thumbs(&mut self) {
        let (Some(link), Some(active)) = (&mut self.link, &self.active) else {
            return;
        };

        let catalog = &link.state.feed.catalog;

        let wanted: Vec<Subject> = match (active.surface.is_some(), active.model.tab) {
            (false, _) | (_, Tab::Region) => Vec::new(),
            (true, Tab::Windows) => catalog
                .toplevels
                .iter()
                .filter(|toplevel| !toplevel.excluded())
                .map(|toplevel| Subject::Window(toplevel.handle))
                .collect(),
            (true, Tab::Screens) => catalog
                .outputs
                .iter()
                .map(|output| Subject::Output(output.name.clone()))
                .collect(),
        };

        let queue = link.queue.handle();

        link.state.thumbs.sync(&link.share, &wanted, &queue);
        let _ = link.connection.flush();
    }

    pub(super) fn tick_thumbs(&mut self) {
        let due = self
            .next_tick
            .is_some_and(|at| std::time::Instant::now() >= at);

        if let (true, Some(link)) = (due, &mut self.link) {
            link.state.thumbs.tick();
            self.next_tick = None;
            let _ = link.connection.flush();
        }
    }

    /// Arms the single timer for the next thumbnail tick or consent arming.
    pub(super) fn schedule(&mut self) {
        let thumbs_active = self
            .link
            .as_ref()
            .is_some_and(|link| link.state.thumbs.active());

        if thumbs_active && self.next_tick.is_none() {
            self.next_tick = Some(
                std::time::Instant::now()
                    + Duration::from_millis(thumbs::INTERVAL_MS) / super::host_wm::time_scale(),
            );
        }

        let now = std::time::Instant::now();
        let next = [self.next_tick.filter(|_| thumbs_active), self.arm_at]
            .into_iter()
            .flatten()
            .min();

        if let (Some(timer), Some(next)) = (&self.timer, next) {
            let wait = next.saturating_duration_since(now).as_nanos().max(1) as u64;

            let _ = timer.set(wait);
        }
    }

    pub(super) fn arm_consent(&mut self) {
        let due = self
            .arm_at
            .is_some_and(|at| std::time::Instant::now() >= at);

        if let (true, Some(consent)) = (due, &mut self.consent) {
            consent.consent.arm();
            self.arm_at = None;
            consent.surface.invalidate();
            self.paint_all(false);
        }
    }
}
