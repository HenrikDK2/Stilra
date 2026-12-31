//! Foreign-toplevel sends only changed fields. Move incoming strings at Done so
//! state and output updates leave the last committed title and app ID in place.

use super::{Desktop, ObjectId, dock_eligible};

impl Desktop {
    /// Mark rail changes and report whether open previews need a title refresh.
    pub(super) fn commit_window(&mut self, id: ObjectId) -> bool {
        let pending = self.pending_windows.entry(id.clone()).or_default();

        if pending
            .app
            .as_deref()
            .is_some_and(|app| !dock_eligible(app))
        {
            // A hidden prompt can become eligible again without another Title.
            if pending.title.is_none()
                && let Some(window) = self.windows.get_mut(&id)
            {
                pending.title = Some(std::mem::take(&mut window.title));
            }

            self.remove_window(&id);
            return false;
        }

        let committed = self.windows.entry(id).or_insert_with(|| {
            self.changed = true;
            Default::default()
        });

        if committed.app.is_empty() {
            self.launches
                .mapped_app(pending.app.as_deref().unwrap_or_default());
        }

        let previous_app = pending.app.take().and_then(|app| {
            (committed.app != app).then(|| std::mem::replace(&mut committed.app, app))
        });
        self.window_icons.changed |= previous_app.is_some();

        let title_changed = pending.title.take().is_some_and(|title| {
            if committed.title == title {
                return false;
            }

            committed.title = title;
            true
        });

        self.updates.focus |= committed.active != pending.active;
        self.changed |= previous_app.is_some()
            || committed.minimized != pending.minimized
            || committed.seq != pending.seq
            || committed.handle != pending.handle;
        committed.active = pending.active;
        committed.minimized = pending.minimized;
        committed.handle.clone_from(&pending.handle);
        committed.seq = pending.seq;

        if let Some(app) = previous_app.filter(|app| !app.is_empty()) {
            self.prune_running_image(&app);
        }

        title_changed
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn partial_batches_move_strings_and_preserve_omitted_fields() {
        let id = ObjectId::null();
        let mut desktop = Desktop::default();
        let pending = desktop.pending_windows.entry(id.clone()).or_default();
        pending.app = Some("firefox".into());
        pending.title = Some("Tab".into());
        pending.seq = 5;
        let app = pending.app.as_ref().unwrap().as_ptr();
        let title = pending.title.as_ref().unwrap().as_ptr();
        desktop.commit_window(id.clone());
        assert_eq!(desktop.windows[&id].app.as_ptr(), app);
        assert_eq!(desktop.windows[&id].title.as_ptr(), title);
        assert!(desktop.pending_windows[&id].app.is_none());
        assert!(desktop.pending_windows[&id].title.is_none());

        // WM sends Done after output changes even without a new state or title.
        desktop.window_icons.changed = false;
        desktop.commit_window(id.clone());
        desktop.pending_windows.get_mut(&id).unwrap().active = true;
        desktop.commit_window(id.clone());
        assert_eq!(desktop.windows[&id].title, "Tab");
        assert_eq!(desktop.windows[&id].app, "firefox");
        assert!(!desktop.window_icons.changed);

        desktop.pending_windows.get_mut(&id).unwrap().title = Some(String::new());
        assert_eq!(desktop.windows[&id].title, "Tab");
        desktop.commit_window(id.clone());
        assert!(desktop.windows[&id].title.is_empty());
        assert!(desktop.windows[&id].active);
        assert_eq!(desktop.windows[&id].seq, 5);

        desktop.pending_windows.get_mut(&id).unwrap().app = Some("firefox".into());
        desktop.commit_window(id.clone());
        assert!(!desktop.window_icons.changed);
        assert_eq!(desktop.windows[&id].app.as_ptr(), app);
    }

    #[test]
    fn only_rail_changes_require_a_new_dock_plan() {
        let id = ObjectId::null();
        let mut desktop = Desktop::default();
        assert!(!desktop.commit_window(id.clone()));
        assert!(std::mem::take(&mut desktop.changed));

        let pending = desktop.pending_windows.get_mut(&id).unwrap();
        pending.title = Some("Final".into());
        assert!(desktop.commit_window(id.clone()));
        assert_eq!(desktop.windows[&id].title, "Final");
        assert!(!desktop.changed);

        desktop.pending_windows.get_mut(&id).unwrap().title = Some("Final".into());
        assert!(!desktop.commit_window(id.clone()));
        assert!(!desktop.commit_window(id.clone()));
        assert!(!desktop.changed);

        desktop.pending_windows.get_mut(&id).unwrap().active = true;
        assert!(!desktop.commit_window(id.clone()));
        assert!(std::mem::take(&mut desktop.updates.focus));
        assert!(!desktop.changed);
        desktop.pending_windows.get_mut(&id).unwrap().minimized = true;
        desktop.commit_window(id.clone());
        assert!(std::mem::take(&mut desktop.changed));
        desktop.pending_windows.get_mut(&id).unwrap().app = Some("foot".into());
        desktop.commit_window(id.clone());
        assert!(desktop.changed);
        desktop.pending_windows.get_mut(&id).unwrap().title = Some(String::new());
        assert!(desktop.commit_window(id));
        assert!(desktop.changed);
    }

    #[test]
    fn excluded_app_keeps_title_until_eligible_again() {
        let id = ObjectId::null();
        let mut desktop = Desktop::default();
        desktop.pending_windows.entry(id.clone()).or_default().title = Some("Prompt".into());
        desktop.commit_window(id.clone());
        desktop.pending_windows.get_mut(&id).unwrap().app = Some("stilra-polkit".into());
        desktop.commit_window(id.clone());
        desktop.commit_window(id.clone());
        assert_eq!(desktop.window_count(), 0);

        desktop.pending_windows.get_mut(&id).unwrap().app = Some("editor".into());
        desktop.commit_window(id.clone());
        assert_eq!(desktop.windows[&id].title, "Prompt");
        assert_eq!(desktop.windows[&id].app, "editor");
    }
}
