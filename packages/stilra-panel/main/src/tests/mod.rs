//! Cross-module behavior using a private client and compositor socket.
#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
pub(crate) mod wayland;

#[test]
fn clock_selects_hour_without_changing_the_minutes() {
    let clock = stilra_app::ClockReading {
        full_date: String::new(),
        local_date: panel_system::Date {
            year: 2026,
            month: 12,
            day: 26,
        },
        hour24: "00".into(),
        hour12: "12".into(),
        minute: "15".into(),
    };
    assert_eq!(crate::status::clock::hour(&clock, true), "12");
    assert_eq!(crate::status::clock::hour(&clock, false), "00");
    assert_eq!(clock.minute, "15");
}

#[test]
fn header_keeps_external_power_when_charging_stops() {
    use panel_dashboard::battery_glyph;
    use stilra_raster::IconKind;
    let mut screen = crate::input::keyboard::test_screen();
    screen.drawer = Some(crate::dashboard::drawer::View::Dashboard);
    for (external, charging) in [(true, true), (true, false), (false, false)] {
        let battery = panel_system::battery::Battery {
            percent: 75.,
            charging,
            external_power: Some(external),
            full: false,
            low: false,
            time_to_full: None,
            time_to_empty: None,
        };
        screen.battery = Some(battery);
        let glyph = battery_glyph(screen.drawer_battery().unwrap());
        assert_eq!(matches!(glyph, IconKind::BatteryExternal { .. }), external);
    }
}

pub(crate) use crate::render::screen::dock;
use stilra_ui::Scale;
#[test]
fn preview_uses_transformed_output() {
    use crate::{dashboard::popup::Detail, rail::previews::Previews, session::desktop::WindowInfo};
    use stilra_ui::widgets::WindowPreviews;
    use wayland::{OUTPUT, Panel};
    let mut panel = Panel::new();
    let mut screen = dock();
    // At 3x, only the landscape output has room for two columns.
    screen.scale = Scale::from_units(360);
    screen.detail = Some(Detail::Previews(0));
    screen.previews = Some(Previews::new(
        "app".into(),
        vec![
            WindowInfo {
                handle: None,
                title: "A".into(),
                active: false,
                minimized: false
            };
            40
        ],
    ));
    let mut layout = WindowPreviews::new(40);
    let mut sizes = Vec::new();
    for (rotation, w, h) in [(0, 640, 360), (1, 360, 640), (3, 360, 640)] {
        panel.output(rotation);
        let state = &mut panel.state;
        let output = state.screens.outputs().get(OUTPUT).unwrap();
        screen.sync_previews(state.panel.as_ref(), output, &state.text_queue);
        layout.resize((w - crate::rail::paint::RAIL_WIDTH, h));
        let size = screen.previews.as_ref().unwrap().size();
        assert_eq!(size, layout.size());
        sizes.push(size);
    }

    assert_ne!(sizes[0], sizes[1]);
    assert_eq!(sizes[1], sizes[2]);
}

#[test]
fn rail_reserves_its_layer_width_and_dashboard_starts_after_it() {
    use crate::rail::paint::RAIL_WIDTH;
    use wayland::{OUTPUT, Panel};
    use wayland_client::Proxy;
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1 as layer;
    let mut p = Panel::new();
    p.output(0);
    let queue = p.state.text_queue.clone();

    let mut content = crate::Content::isolated();
    p.state.sync_screens(&mut content, &queue).unwrap();
    let layer = p
        .state
        .screens
        .layer(OUTPUT)
        .unwrap()
        .role()
        .id()
        .protocol_id();
    let requests = p.requests(layer);
    assert!(requests.contains(&(layer::REQ_SET_SIZE_OPCODE, vec![RAIL_WIDTH as u32, 0])));
    assert!(requests.contains(&(
        layer::REQ_SET_EXCLUSIVE_ZONE_OPCODE,
        vec![RAIL_WIDTH as u32]
    )));

    let mut screen = crate::input::keyboard::test_screen();
    screen.logical = (crate::dashboard::drawer::DASHBOARD_SURFACE as u32, 800);
    screen.drawer = Some(crate::dashboard::drawer::View::Dashboard);
    let glass = screen.full_drawer_layout().glass;
    assert!(glass.x >= RAIL_WIDTH);
    assert_eq!(glass.right(), screen.logical.0 as i32);
}

#[test]
fn desktop_change_is_consumed_before_second_sync() {
    use crate::tests::wayland::{OUTPUT, Panel};
    let mut panel = Panel::new();
    let mut content = crate::Content::isolated();
    let state = &mut panel.state;
    let screen = state.screens.get_mut(OUTPUT).expect("output");
    screen.options.control = Some(crate::dashboard::popup::Control::Volume);
    screen.audio_tab(true);
    state.sync_sound_apps(&mut content);
    assert!(content.services.media.apps().open());

    let extra = vec![panel_media::Running {
        key: "player".into(),
        label: "Player".into(),
        plays: true,
        ..Default::default()
    }];
    content.services.media.set_running(extra.clone());
    assert_eq!(content.services.media.apps().rows().len(), 1);
    state.desktop.changed = true;
    state.sync_desktop_sound_apps(&mut content);
    assert!(content.services.media.apps().rows().is_empty());
    content.services.media.set_running(extra);
    state.sync_sound_apps(&mut content);
    assert_eq!(content.services.media.apps().rows().len(), 1);
}
