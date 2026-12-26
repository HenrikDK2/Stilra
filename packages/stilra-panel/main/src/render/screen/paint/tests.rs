use super::*;
fn dock() -> Screen {
    let mut screen = Screen::default();
    let plan = crate::rail::widgets::Plan {
        apps: vec![stilra_desktop::AppGroup {
            key: "app".into(),
            name: "App".into(),
            ids: vec![],
            installed: true,
            bookmarked: true,
        }],
        ..Default::default()
    };
    screen.scale = Scale::from_units(168);
    screen.rail = Some(Rail::new(
        900,
        plan,
        &Desktop::default(),
        &crate::status::providers::Demo,
    ));
    screen.dirty = vec![false; 100];
    screen.reflow = super::super::reflow::repaint(72, 900, screen.scale);
    screen.reflow.clear();
    screen
}
#[test]
fn fractional_launch_includes_symmetric_tile() {
    let screen = dock();
    let mut launches = Launches::default();
    launches.started(Some(1), "app".into(), None);
    let rect = screen.rail.as_ref().unwrap().widgets[0].rect;
    let painted = crate::rail::paint::symmetric_tile(rect, screen.scale).scaled(screen.scale);
    let damage = screen.launch_glow(Some(&launches));
    assert!(
        damage
            .rects()
            .iter()
            .any(|r| r.scaled(screen.scale).intersection(painted) == painted)
    );
}
#[test]
fn delayed_icon_exposes_shifted_tile() {
    let mut screen = dock();
    screen
        .dock_preview
        .gap
        .target(1, 48, Some((0, None)), 0, false);
    screen.sample_dock_gap(1);
    screen.reflow.clear();
    let tile = screen.rail.as_ref().unwrap().widgets[0].rect.offset(0, 48);
    screen.invalidate_app_icon("app");
    assert!(
        screen
            .reflow
            .clips()
            .any(|clip| clip.contains(tile.x, tile.y + 40))
    );
}

#[test]
fn drop_recomputes_slot_without_an_intervening_frame() {
    let screen = dock();
    let top = screen.rail.as_ref().unwrap().dock_top;
    assert_eq!(screen.dock_slot((36, top), "new"), Some((0, None)));
    assert_eq!(screen.dock_slot((36, top + 48), "new"), Some((1, None)));
}

#[test]
fn window_menu_has_all_titles_and_tracks_writability() {
    use crate::rail::app_menu::{AppMenu, MenuAction};
    use crate::session::desktop::{WindowHandle, WindowInfo};
    use std::os::unix::net::UnixStream;
    use wayland_client::{Connection, Proxy};
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let handle = WindowHandle::inert(connection.backend().downgrade());
    let windows: Vec<_> = (0..10)
        .map(|id| WindowInfo {
            handle: Some(handle.clone()),
            title: format!("Window {id}"),
            active: id == 0,
            minimized: false,
        })
        .collect();
    let mut screen = dock();
    for writable in [false, true] {
        let app = screen.rail.as_ref().unwrap().app_at(0).unwrap();
        let menu = AppMenu::new(0, app, &windows, None, writable);
        assert!(
            menu.rows
                .iter()
                .any(|row| matches!(row.action, MenuAction::Unpin(_)) && row.enabled == writable)
        );
        assert!(menu.rows.iter().any(|row| row.label == "Window 9"));
        screen.app_menu = Some(menu);
        screen.refresh_app_menu(&Desktop::default());
        let menu = screen.app_menu.as_ref().unwrap();
        assert!(
            !menu
                .rows
                .iter()
                .any(|row| matches!(row.action, MenuAction::Window(_)))
        );
        assert!(
            menu.rows
                .iter()
                .any(|row| matches!(row.action, MenuAction::QuitAll(_)) && !row.enabled)
        );
    }
}

#[test]
fn theme_reload_preserves_running_icon_sources() {
    use stilra_icons::{Icons, ProcessIcons, WindowIcon};
    let worker = ProcessIcons::new(stilra_desktop::icon_lookup()).unwrap();
    let mut icons = Icons::default();
    let sources = || {
        [(
            "app".to_owned(),
            WindowIcon {
                name: "icon".into(),
                ..Default::default()
            },
        )]
        .into()
    };
    let mut changes = Vec::new();
    icons.update_windows(sources(), &worker, |id| changes.push(id.to_owned()));
    assert_eq!(changes, ["app"]);
    changes.clear();
    icons.set_theme("other");
    worker.complete(&mut icons, |id| changes.push(id.to_owned()));
    icons.update_windows(sources(), &worker, |id| changes.push(id.to_owned()));
    assert!(changes.is_empty());
}

#[test]
fn inserting_and_removing_apps_keeps_focus_with_its_owner() {
    let mut screen = dock();
    screen.logical = (72, 900);
    screen.dirty[0] = true;
    let rail = screen.rail.as_mut().unwrap();
    rail.focus.set(Some(0));
    let mut plan = rail.plan.clone();
    let mut new = plan.apps[0].clone();
    new.key = "second".into();
    plan.apps.insert(0, new);
    let update = |screen: &mut Screen, plan: &crate::rail::widgets::Plan| {
        screen.update_desktop(
            plan,
            &Desktop::default(),
            &crate::status::providers::Demo,
            false,
        );
        screen.rail.as_ref().unwrap().focus.current()
    };
    assert_eq!(update(&mut screen, &plan), Some(1));
    plan.apps.reverse();
    assert_eq!(update(&mut screen, &plan), Some(0));
    plan.apps.remove(0);
    assert_eq!(update(&mut screen, &plan), None);
    let rail = screen.rail.as_mut().unwrap();
    let index = rail.tray_start();
    rail.widgets[index].kind = crate::rail::widgets::Kind::Tray(42);
    rail.layout_indicators();
    rail.focus.set(Some(index));
    plan.numbers.push(1);
    assert_eq!(update(&mut screen, &plan), Some(index + 1));
}
