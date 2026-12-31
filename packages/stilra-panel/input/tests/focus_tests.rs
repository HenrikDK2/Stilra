//! A focus switch alone leaves grouping, opening order and workspace labels intact.

use panel_rail_tray::widgets::{Kind, Plan, Rail};
use panel_session::{Desktop, providers::Demo};
use std::os::unix::net::UnixStream;
use stilra_desktop_entries::AppGroup;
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
        missing: None,
        bookmarked: true,
    }
}

#[test]
fn focus_only_matches_full_rail_marks_and_invalidation() {
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let keys = [ObjectId::null(), connection.display().id()];
    let mut desktop = Desktop::default();
    desktop.test_push_urgent(1, "terminal");
    for (index, key) in keys.iter().enumerate() {
        desktop.test_commit_pending(
            key.clone(),
            panel_session::desktop::TestPendingUpdate {
                app: Some(["browser-esr", "terminal"][index]),
                seq: Some(index as u64),
                ..Default::default()
            },
        );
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
                desktop.test_commit_pending(
                    key.clone(),
                    panel_session::desktop::TestPendingUpdate {
                        active: Some(mask & (1 << i) != 0),
                        ..Default::default()
                    },
                );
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
    desktop.test_commit_pending(
        id.clone(),
        panel_session::desktop::TestPendingUpdate {
            app: Some("browser"),
            ..Default::default()
        },
    );
    desktop.changed = false;

    assert!(desktop.test_commit_pending(
        id.clone(),
        panel_session::desktop::TestPendingUpdate {
            title: Some("Second"),
            active: Some(true),
            ..Default::default()
        },
    ));
    assert!(desktop.updates.focus);
    assert!(!desktop.changed);

    desktop.local_launch_started("terminal".into(), 1, None);
    desktop.update_launches(
        &mut stilra_desktop_entries::AppGroups::with_applications(
            stilra_desktop_entries::Applications::scan(&[]),
        ),
        true,
    );
    assert!(std::mem::take(&mut desktop.changed));

    desktop.test_commit_pending(
        id.clone(),
        panel_session::desktop::TestPendingUpdate {
            active: Some(false),
            minimized: Some(true),
            ..Default::default()
        },
    );
    assert!(std::mem::take(&mut desktop.changed));
    desktop.test_remove_window(&id);
    assert!(desktop.changed);
}
