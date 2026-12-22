//! A focus switch alone leaves grouping, opening order and workspace labels intact.

use super::Desktop;
use crate::rail::widgets::{Kind, Rail};

impl Rail {
    pub(crate) fn update_focus(&mut self, desktop: &Desktop, dirty: &mut [bool]) {
        let start = self.dock_start();
        for (index, app) in self.plan.apps.iter().enumerate() {
            let slot = start + index;
            if let Kind::Dock(windows) = &mut self.widgets[slot].kind {
                let focused = desktop
                    .windows
                    .values()
                    .any(|w| w.active && app.ids.contains(&w.app));
                dirty[slot + 1] |= windows.focused != focused;
                windows.focused = focused;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rail::widgets::Plan, status::providers::Demo};
    use std::os::unix::net::UnixStream;
    use stilra_desktop::AppGroup;
    use stilra_ui::{Painter, Rgba, Shapes, widgets::DockMark};
    use wayland_client::{Connection, Proxy, backend::ObjectId};

    fn marks(rail: &Rail) -> Vec<u32> {
        let mut pixels = vec![0; 72 * 1080];
        let mut shapes = Shapes::default();
        let mut painter = Painter::new(&mut pixels, (72, 1080), 1, &mut shapes);
        for widget in &rail.widgets {
            if let Kind::Dock(w) = widget.kind {
                DockMark::new(widget.rect, w.count)
                    .focused(w.focused)
                    .minimized(w.minimized)
                    .paint(
                        &mut painter,
                        Rgba::opaque(255, 255, 255),
                        Rgba::opaque(0, 0, 255),
                    );
            }
        }
        pixels
    }

    fn app(key: &str, ids: &[&str]) -> AppGroup {
        AppGroup {
            key: key.into(),
            name: key.into(),
            ids: ids.iter().map(|id| (*id).into()).collect(),
            installed: true,
            bookmarked: true,
        }
    }

    #[test]
    fn focus_only_matches_full_rail_marks_and_invalidation() {
        let (client, _server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let keys = [ObjectId::null(), connection.display().id()];
        let mut desktop = Desktop::default();
        desktop.urgent[1].push("terminal".into());
        for (index, key) in keys.iter().enumerate() {
            let pending = desktop.pending_windows.entry(key.clone()).or_default();
            pending.app = Some(["browser-esr", "terminal"][index].into());
            pending.seq = index as u64;
            desktop.commit_window(key.clone());
        }
        desktop.changed = false;

        for grouped in [false, true] {
            let plan = Plan {
                numbers: desktop.visible_workspaces(),
                apps: if grouped {
                    vec![app("both", &["browser-esr", "terminal"])]
                } else {
                    vec![
                        app("browser", &["browser", "browser-esr"]),
                        app("terminal", &["terminal"]),
                    ]
                },
                ..Plan::default()
            };
            let mut reference = Rail::new(1080, plan.clone(), &desktop, &Demo);
            let mut rail = Rail::new(1080, plan.clone(), &desktop, &Demo);
            rail.pressed_window = Some(1);
            for mask in [1, 3, 2, 1, 0] {
                for (i, key) in keys.iter().enumerate() {
                    let pending = desktop.pending_windows.get_mut(key).unwrap();
                    pending.active = mask & (1 << i) != 0;
                    desktop.commit_window(key.clone());
                }
                assert!(std::mem::take(&mut desktop.updates.focus));
                assert!(!desktop.changed);
                let mut expected = vec![false; rail.widgets.len() + 1];
                expected[1] = true;
                let mut actual = expected.clone();
                reference.update_desktop(&plan.numbers, &desktop, &mut expected);
                rail.update_focus(&desktop, &mut actual);
                assert_eq!(rail.pressed_window, Some(1));
                assert_eq!(actual, expected);
                for (a, b) in rail.widgets.iter().zip(&reference.widgets) {
                    assert!(a.kind == b.kind && a.rect == b.rect);
                }
                assert_eq!(marks(&rail), marks(&reference));
            }
        }
    }

    #[test]
    fn concurrent_changes_still_require_a_full_plan() {
        let mut desktop = Desktop::default();
        let id = ObjectId::null();
        let pending = desktop.pending_windows.entry(id.clone()).or_default();
        pending.app = Some("browser".into());
        desktop.commit_window(id.clone());
        desktop.changed = false;

        let pending = desktop.pending_windows.get_mut(&id).unwrap();
        pending.active = true;
        pending.title = Some("Second".into());
        assert!(desktop.commit_window(id.clone()));
        assert!(desktop.updates.focus);
        assert!(!desktop.changed);

        desktop.local_launch_started("terminal".into(), 1, None);
        desktop.update_launches(
            &mut stilra_desktop::AppGroups::with_applications(stilra_desktop::Applications::scan(
                &[],
            )),
            true,
        );
        assert!(std::mem::take(&mut desktop.changed));

        let pending = desktop.pending_windows.get_mut(&id).unwrap();
        pending.active = false;
        pending.minimized = true;
        desktop.commit_window(id.clone());
        assert!(std::mem::take(&mut desktop.changed));
        desktop.remove_window(&id);
        assert!(desktop.changed);
    }
}
