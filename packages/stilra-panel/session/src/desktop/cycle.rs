//! Window cycling, focus queries, and test helpers on [`Desktop`].

use super::{Desktop, Toplevel, actions::AppIds};

impl Desktop {
    #[inline]
    pub fn has_active_window(&self, ids: &[String]) -> bool {
        self.windows
            .values()
            .any(|w| w.active && ids.contains(&w.app))
    }

    // Done is per window, so active flags may overlap until the next event.
    pub fn active_sequence_for(&self, ids: &[String]) -> Option<u64> {
        let ids = AppIds::new(ids);
        self.matching_windows(&ids)
            .filter(|window| window.active)
            .map(|window| window.seq)
            .min()
    }

    pub fn cycle_app(&self, ids: &[String], forward: bool, origin: Option<u64>) {
        if let Some(target) = self.cycle_target(ids, forward, origin)
            && let Some(handle) = &target.handle
        {
            self.activate_window(handle);
        }
    }

    #[doc(hidden)]
    pub fn cycle_target_seq(
        &self,
        ids: &[String],
        forward: bool,
        origin: Option<u64>,
    ) -> Option<u64> {
        self.cycle_target(ids, forward, origin)
            .map(|window| window.seq)
    }

    #[doc(hidden)]
    pub fn test_insert_window(
        &mut self,
        id: wayland_client::backend::ObjectId,
        app: &str,
        seq: u64,
        active: bool,
    ) {
        self.windows.insert(
            id,
            Toplevel {
                app: app.into(),
                seq,
                active,
                ..Default::default()
            },
        );
    }

    #[doc(hidden)]
    pub fn test_active_seq(&self) -> Option<u64> {
        self.windows.values().find(|w| w.active).map(|w| w.seq)
    }

    #[doc(hidden)]
    pub fn test_set_only_active(&mut self, seq: Option<u64>) {
        for w in self.windows.values_mut() {
            w.active = Some(w.seq) == seq;
        }
    }

    #[doc(hidden)]
    pub fn test_set_window_active(&mut self, id: &wayland_client::backend::ObjectId, active: bool) {
        if let Some(w) = self.windows.get_mut(id) {
            w.active = active;
        }
    }

    #[doc(hidden)]
    pub fn test_set_window_app(&mut self, id: &wayland_client::backend::ObjectId, app: &str) {
        if let Some(w) = self.windows.get_mut(id) {
            w.app = app.into();
        }
    }

    #[doc(hidden)]
    pub fn test_remove_window(&mut self, id: &wayland_client::backend::ObjectId) {
        self.remove_window(id);
    }

    #[doc(hidden)]
    pub fn test_clear_windows(&mut self) {
        self.windows.clear();
    }

    #[doc(hidden)]
    pub fn test_push_urgent(&mut self, workspace: usize, app: &str) {
        self.urgent[workspace].push(app.into());
    }

    #[doc(hidden)]
    pub fn test_commit_pending(
        &mut self,
        id: wayland_client::backend::ObjectId,
        update: TestPendingUpdate<'_>,
    ) -> bool {
        let pending = self.pending_windows.entry(id.clone()).or_default();
        if let Some(app) = update.app {
            pending.app = Some(app.into());
        }
        if let Some(title) = update.title {
            pending.title = Some(title.into());
        }
        if let Some(seq) = update.seq {
            pending.seq = seq;
        }
        if let Some(active) = update.active {
            pending.active = active;
        }
        if let Some(minimized) = update.minimized {
            pending.minimized = minimized;
        }
        self.commit_window(id)
    }

    fn cycle_target(
        &self,
        ids: &[String],
        forward: bool,
        origin: Option<u64>,
    ) -> Option<&Toplevel> {
        let ids = AppIds::new(ids);
        // A newer activation wins. An absent or regrouped anchor starts at the first window.
        let anchor = self
            .matching_windows(&ids)
            .filter(|window| window.active)
            .map(|window| window.seq)
            .min()
            .or_else(|| origin.filter(|_| !self.windows.values().any(|w| w.active)));
        let Some(active) = anchor.filter(|seq| self.matching_windows(&ids).any(|w| w.seq == *seq))
        else {
            return self.matching_windows(&ids).min_by_key(|w| w.seq);
        };

        // Prefer the nearest window in the requested direction, then wrap.
        if forward {
            self.matching_windows(&ids)
                .min_by_key(|w| (w.seq <= active, w.seq))
        } else {
            self.matching_windows(&ids)
                .max_by_key(|w| (w.seq < active, w.seq))
        }
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct TestPendingUpdate<'a> {
    pub app: Option<&'a str>,
    pub title: Option<&'a str>,
    pub seq: Option<u64>,
    pub active: Option<bool>,
    pub minimized: Option<bool>,
}
