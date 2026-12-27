use super::*;
use crate::{
    Content,
    rail::{app_menu::MenuAction, rail_actions::RailAction},
    tests::wayland::{OUTPUT, Panel},
};
use wayland_client::protocol::wl_output;

#[test]
fn show_consumes_focused_output() {
    let mut p = Panel::new();
    p.output(0);
    let state = &mut p.state;
    state.screens.changed(1);
    let output = state
        .screens
        .outputs()
        .get(OUTPUT)
        .unwrap()
        .wl_output()
        .clone();
    let queue = state.text_queue.clone();
    <State as Dispatch<wl_output::WlOutput, u32>>::event(
        state,
        &output,
        wl_output::Event::Name {
            name: "DP-2".into(),
        },
        &OUTPUT,
        &p.connection,
        &queue,
    );
    let panel = state.panel.clone().unwrap();
    for event in [
        panel::Event::FocusedOutput {
            name: "DP-2".into(),
        },
        panel::Event::Show {
            origin: wayland_client::WEnum::Value(panel::Origin::Status),
        },
    ] {
        <State as Dispatch<WmPanelV1, ()>>::event(state, &panel, event, &(), &p.connection, &queue);
    }

    assert!(state.screens.get_mut(OUTPUT).unwrap().drawer.is_some());
    assert!(state.screens.get_mut(1).unwrap().drawer.is_none());
}

#[test]
fn pin_menu_receives_writeback_availability() {
    let mut p = Panel::new();
    let mut content = Content::isolated();
    let signals = stilra_sys::event::Signals::new().unwrap();
    for path in [None, Some(std::path::Path::new("panel.conf"))] {
        let screen = p.state.screens.get_mut(OUTPUT).unwrap();
        *screen = crate::tests::dock();
        screen.rail_actions.push(RailAction::OpenMenu {
            index: 0,
            serial: 3,
        });
        p.state.apply_rail_actions(&mut content, path, &signals);
        let menu = p
            .state
            .screens
            .get_mut(OUTPUT)
            .unwrap()
            .app_menu
            .as_ref()
            .unwrap();
        assert!(
            menu.rows
                .iter()
                .any(|r| matches!(r.action, MenuAction::Unpin(_)) && r.enabled == path.is_some())
        );
    }
}

#[test]
fn dock_menus_subscribe_to_title_and_focus_updates() {
    let mut p = Panel::new();
    let mut content = Content::isolated();
    content.config.dock = Some(vec![]);
    let state = &mut p.state;
    let queue = state.text_queue.clone();
    let handle = Window::inert(p.connection.backend().downgrade());
    let event = |state: &mut State, event| {
        <State as Dispatch<Window, ()>>::event(state, &handle, event, &(), &p.connection, &queue)
    };
    event(
        state,
        window::Event::AppId {
            app_id: "test.panel.app".into(),
        },
    );
    event(
        state,
        window::Event::Title {
            title: "old".into(),
        },
    );
    event(state, window::Event::Done);

    let rail = content.rail(900, &state.desktop, OUTPUT);
    let index = rail.dock_start();
    let screen = state.screens.get_mut(OUTPUT).unwrap();
    screen.logical = (72, 900);
    screen.dirty = vec![false; 100];
    screen.rail = Some(rail);
    state.open_app_menu(OUTPUT, index, 1, true);

    let worker = stilra_icons::ProcessIcons::new(stilra_desktop::icon_lookup()).unwrap();
    state.desktop.changed = false;
    event(
        state,
        window::Event::Title {
            title: "new".into(),
        },
    );
    event(state, window::Event::Done);
    assert!(state.desktop.changed);
    state.sync_desktop(&mut content, &worker);
    let menu = state
        .screens
        .get_mut(OUTPUT)
        .unwrap()
        .app_menu
        .as_ref()
        .unwrap();
    assert!(menu.rows.iter().any(|r| r.label == "new"));
    assert!(!menu.rows.iter().any(|r| r.label == "old"));

    state.desktop.changed = false;
    event(
        state,
        window::Event::State {
            state: (window::State::Activated as u32).to_ne_bytes().to_vec(),
        },
    );
    event(state, window::Event::Done);
    assert!(state.desktop.updates.focus);
    state.sync_desktop(&mut content, &worker);
    let menu = state
        .screens
        .get_mut(OUTPUT)
        .unwrap()
        .app_menu
        .as_ref()
        .unwrap();
    assert!(
        menu.rows
            .iter()
            .any(|r| matches!(r.action, MenuAction::CloseWindow(_)) && r.enabled)
    );
}
