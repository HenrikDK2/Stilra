//! Cross-module wiring for protocol callbacks which need a compositor or service.
#[test]
fn dashboard_uses_the_rail_battery_glyph() {
    assert!(include_str!("../dashboard/paint/drawer/header.rs").contains("battery_glyph"));
    assert!(
        !include_str!("../dashboard/paint/drawer/header.rs")
            .contains("IconKind::Battery { level, charging }")
    );
}
#[test]
fn preview_uses_transformed_output() {
    assert!(include_str!("../rail/previews.rs").contains("output.oriented_mode_size()"));
}
#[test]
fn minute_refresh_includes_open_tooltips() {
    assert!(include_str!("../status/clock.rs").contains("screen.refresh_tip(content)"));
}
#[test]
fn pin_menu_receives_writeback_availability() {
    assert!(
        include_str!("../rail/rail_actions.rs")
            .contains("open_app_menu(output, index, serial, config.is_some())")
    );
}
#[test]
fn slider_grab_precedes_rail_interception() {
    assert!(include_str!("../input.rs").contains("!slider_grab && self.rail_pointer"));
}
#[test]
fn workspace_hints_use_configurable_modifier() {
    let source = include_str!("../dashboard/paint/detail.rs");
    assert!(!source.contains("Super+"));
    for digit in 0..10 {
        assert!(source.contains(&format!("Mod+{digit}")));
    }
}
#[test]
fn show_consumes_focused_output() {
    let source = include_str!("../session/desktop/panel_events.rs");
    assert!(source.contains("Event::FocusedOutput { name }"));
    assert!(source.contains("self.focused_output"));
}
#[test]
fn seat_return_rebinds_data_devices() {
    let source = include_str!("../session/protocol.rs")
        .split("self.seat.attach(seat);")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert!(source.contains("restore_seat_devices"));
    let restore = include_str!("../input/field.rs");
    for call in [
        "drop.attach(seat,",
        "Clipboard::from_manager(",
        "watch(clipboard.readiness()",
    ] {
        assert!(restore.contains(call));
    }
}
#[test]
fn audio_refresh_consumes_desktop_change_once() {
    assert!(!include_str!("../status/apps.rs").contains("|| self.desktop.changed"));
    assert!(include_str!("../main.rs").contains("sound_apps_stale |= state.desktop.changed"));
}
#[test]
fn async_service_errors_have_a_consumer() {
    let source = include_str!("../status/services.rs");
    assert!(source.contains("self.system.take_error()"));
    assert!(source.contains(r#"self.notify("System control failed", "dialog-error")"#));
}

#[test]
fn dock_menus_subscribe_to_title_and_focus_updates() {
    assert!(
        include_str!("../session/desktop.rs")
            .split_whitespace()
            .collect::<String>()
            .contains("screen.app_menu")
    );
    assert_eq!(
        include_str!("../render/sync.rs")
            .matches("screen.refresh_app_menu(")
            .count(),
        2
    );
}

#[test]
fn authorization_ink_uses_state() {
    let source = include_str!("../zerotier/paint/detail.rs");
    assert!(!source.contains("network.status =="));
    assert!(source.contains(".positive(network.connected)"));
}
#[test]
fn test_bus_absence_cannot_bypass_ci_requirements() {
    for source in [
        include_str!("../status/services/connection_tests.rs"),
        include_str!("../../../system/src/alerts/tests.rs"),
        include_str!("../../../system/src/bluetooth.rs"),
        include_str!("../../../system/src/zerotier/units/tests.rs"),
    ] {
        assert!(!source.contains("TestBus::start() else"));
        assert_eq!(
            source.matches("TestBus::start()").count(),
            source
                .matches("service test requires a private D-Bus daemon")
                .count()
        );
    }
}

#[test]
fn fixture_power_requires_both_services() {
    let source = include_str!("../../examples/panel-fixtures/main.rs");
    assert!(source.contains("if !power_ready.claimed(name)"));
    assert!(source.contains("message.reply_serial == peer.name_request"));
}
#[test]
fn fixture_charge_updates_warning_and_supports_coarse_light() {
    let source = include_str!("../../examples/panel-fixtures/power.rs");
    assert_eq!(source.matches("WarningLevel").count(), 2);
    assert!(
        include_str!("../../examples/panel-fixtures/main.rs")
            .contains("WM_TEST_PANEL_MAX_BRIGHTNESS")
    );
}

#[test]
fn shared_rail_geometry_and_clock() {
    for source in [
        include_str!("../render/sync.rs"),
        include_str!("../render/screen.rs"),
        include_str!("../render/screen/reflow.rs"),
        include_str!("../dashboard/drawer/layout.rs"),
    ] {
        assert!(source.contains("RAIL_WIDTH"));
    }
    for source in [
        include_str!("../rail/paint.rs"),
        include_str!("../dashboard/paint/calendar.rs"),
    ] {
        assert!(!source.contains("clock.hour12"));
    }
}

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
    use crate::dashboard::popup::battery_glyph;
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
