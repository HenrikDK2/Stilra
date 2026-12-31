//! Rail pointer input that runs before the generic handling: the app menu, tooltips,
//! right click on app tiles and the scroll wheel over pills and tiles.

use panel_rail_tray::{rail_actions::RailAction, widgets::Kind};
use panel_render::{Screen, popup::Detail};
use panel_session::Desktop;
use stilra_wlclient::{BUTTON_LEFT, BUTTON_RIGHT, PointerEvent};

/// Scroll distance in logical pixels that makes one step; one wheel notch exceeds it.
const SCROLL_STEP: f64 = 10.;

pub fn dock_origin(
    screen: &mut Screen,
    popup: bool,
    event: PointerEvent,
    desktop: &Desktop,
) -> Option<u64> {
    if popup
        || !matches!(
            event,
            PointerEvent::Leave
                | PointerEvent::Button {
                    button: BUTTON_LEFT,
                    ..
                }
        )
    {
        return None;
    }
    screen.rail.as_mut()?.track_dock_press(event, desktop)
}

/// Handles `event` when it belongs to the rail's app tiles or switcher, or to the
/// open app menu. `true` when consumed.
pub fn rail_pointer(
    screen: &mut Screen,
    popup: bool,
    position: (f64, f64),
    serial: u32,
    press_serial: u32,
    event: PointerEvent,
) -> bool {
    let (x, y) = position;

    if let PointerEvent::Button { pressed: true, .. } = event {
        screen.close_tip();

        if !popup && screen.app_menu.is_none() {
            dismiss_outside(screen, x.floor() as i32, y.floor() as i32);
        }
    }

    if screen.app_menu.is_some() {
        return menu_event(screen, popup, event, (x, y));
    }

    if popup {
        return false;
    }

    if screen.reorder_tray_pointer(event, press_serial) {
        return true;
    }

    let Some(rail) = &screen.rail else {
        return false;
    };

    // A workspace switch clears hover until the pointer moves; the wheel still works.
    let Some(index) = rail
        .pointer
        .hovered()
        .or_else(|| rail.hit(x.floor() as i32, y.floor() as i32))
    else {
        return false;
    };
    let kind = rail.widgets[index].kind;

    if screen.scroll_target != Some(index) {
        screen.scroll_target = None;
    }
    if let Kind::Tray(id) = kind {
        return screen.tray_pointer(id, index, serial, event);
    }

    match event {
        PointerEvent::Button {
            button: BUTTON_RIGHT,
            pressed,
            ..
        } if matches!(kind, Kind::Dock(_)) => {
            if pressed {
                // A release can update the seat serial before the action runs.
                screen
                    .rail_actions
                    .push(RailAction::OpenMenu { index, serial });
            }

            true
        }
        PointerEvent::Button {
            button: BUTTON_RIGHT,
            pressed,
            ..
        } if kind == Kind::Clock => {
            if pressed {
                screen.rail_actions.push(RailAction::TraySettings {
                    index,
                    serial,
                    keyboard: false,
                });
            }

            true
        }
        PointerEvent::Scroll { vertical, .. }
            if vertical != 0.0 && matches!(kind, Kind::Cell(_) | Kind::Dock(_)) =>
        {
            scroll(screen, index, vertical);

            true
        }

        _ => false,
    }
}

/// Dismisses over the layer surface, where a click keeps keyboard focus.
fn dismiss_outside(screen: &mut panel_render::Screen, x: i32, y: i32) {
    let kind = screen
        .rail
        .as_ref()
        .and_then(|rail| rail.hit(x, y).map(|index| rail.widgets[index].kind));

    match screen.detail {
        Some(Detail::Calendar) if !matches!(kind, Some(Kind::Clock)) => screen.detail = None,
        Some(Detail::ZeroTier) if !matches!(kind, Some(Kind::ZeroTier { .. })) => {
            screen.detail = None
        }
        Some(Detail::Live) if !matches!(kind, Some(Kind::Live(_))) => screen.detail = None,
        _ => {}
    }

    if screen.drawer.is_some()
        && !screen.drawer_layout().glass.contains(x, y)
        && !matches!(
            kind,
            Some(Kind::Status(_) | Kind::Clock | Kind::ZeroTier { .. })
        )
    {
        screen.close_drawer();
    }
}

/// Pointer events while the app menu is open: rows react in the popup, a click anywhere
/// else closes the menu and is not passed on.
fn menu_event(
    screen: &mut panel_render::Screen,
    popup: bool,
    event: PointerEvent,
    position: (f64, f64),
) -> bool {
    match event {
        PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } if popup => {
            screen.hover_app_menu(Some((x, y)));
            true
        }
        PointerEvent::Leave if popup => {
            screen.hover_app_menu(None);
            true
        }
        PointerEvent::Button {
            button,
            pressed,
            x,
            y,
        } => {
            if popup && button == BUTTON_LEFT {
                screen.app_menu_button((x, y), pressed);
            } else if !popup && pressed {
                screen.close_app_menu();
            }

            true
        }
        PointerEvent::Scroll { .. } if popup => {
            screen.scroll_app_menu(position, event);
            true
        }
        _ => false,
    }
}

/// Wheel over a switcher pill or an app tile: next or previous workspace or window.
fn scroll(screen: &mut panel_render::Screen, index: usize, vertical: f64) {
    if screen.scroll_target.replace(index) != Some(index)
        || screen.scroll_total.signum() != vertical.signum()
    {
        screen.scroll_total = 0.;
    }

    screen.scroll_total += vertical;

    if screen.scroll_total.abs() < SCROLL_STEP {
        return;
    }

    let forward = screen.scroll_total > 0.;
    screen.scroll_total = 0.;

    let Some(rail) = &screen.rail else { return };

    let action = match rail.widgets[index].kind {
        Kind::Cell(_) => RailAction::StepWorkspace(forward),
        Kind::Dock(_) => match rail.app_at(index) {
            Some(app) => RailAction::Cycle(app.ids.clone(), forward),
            None => return,
        },
        _ => return,
    };

    screen.rail_actions.push(action);
}

pub fn activate_rail(screen: &mut panel_render::Screen, index: Option<usize>, origin: Option<u64>) {
    use panel_rail_tray::widgets::Kind;
    use panel_render::{drawer::View, popup::Control};

    let Some(rail) = &screen.rail else { return };

    let Some(index) = index else { return };

    let view = match rail.widgets[index].kind {
        Kind::Clock => {
            screen.toggle_calendar();
            return;
        }
        Kind::ZeroTier { .. } => {
            screen.toggle_zerotier();
            return;
        }
        Kind::Live(_) => {
            screen.set_drawer(None);
            let detail = panel_render::popup::Detail::Live;
            screen.detail = (screen.detail != Some(detail)).then_some(detail);
            return;
        }
        Kind::Status(indicator) if indicator.icon == stilra_raster::IconKind::MicrophoneOff => {
            if let Some(index) = screen.rail.as_ref().and_then(|rail| rail.mic_source) {
                screen
                    .commands
                    .push(panel_render::drawer::Command::CardMute(
                        panel_render::details::LevelTarget::Input(index),
                        false,
                    ));
            }

            return;
        }
        Kind::Status(indicator) if indicator.icon != stilra_raster::IconKind::ChevronRight => {
            if let Some(control) = Control::from_icon(indicator.icon) {
                screen.open_from_rail(control);
            }

            return;
        }
        Kind::Status(_) => View::Dashboard,
        Kind::Layout(_) => {
            screen
                .rail_actions
                .push(panel_rail_tray::rail_actions::RailAction::NextLayout);
            return;
        }
        Kind::Cell(_) | Kind::Dock(_) => {
            screen
                .rail_actions
                .extend(panel_rail_tray::rail_actions::primary(rail, index, origin));
            return;
        }
        _ => return,
    };

    if screen.drawer == Some(view) && !screen.section_closing {
        screen.close_drawer();
    } else {
        screen.set_drawer(Some(view));
    }
}

#[test]
fn wheel_steps_belong_to_one_target() {
    let mut screen = super::keyboard::test_screen();
    scroll(&mut screen, 0, 6.);
    scroll(&mut screen, 1, 6.);
    assert!(screen.rail_actions.is_empty());
    scroll(&mut screen, 1, 4.);
    assert_eq!(screen.rail_actions.len(), 1);
}

/// Middle click on an app tile: another window of the app.
pub fn middle_click(screen: &mut panel_render::Screen) {
    let Some(rail) = &screen.rail else { return };
    let Some(index) = rail.pointer.hovered() else {
        return;
    };

    screen
        .rail_actions
        .extend(panel_rail_tray::rail_actions::middle(rail, index));
}

pub(super) fn activate_tray(screen: &mut panel_render::Screen, key: u32, serial: u32) -> bool {
    use stilra_input::keys::{KEY_ENTER, KEY_KEYPAD_ENTER, KEY_SPACE};
    if screen.drawer.is_none()
        && matches!(key, KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE)
        && let Some(rail) = &screen.rail
        && let Some(index) = rail.focus.current()
        && let Some(widget) = rail.widgets.get(index).filter(|widget| !widget.invisible())
        && let panel_rail_tray::widgets::Kind::Tray(id) = widget.kind
    {
        let (x, y) = widget.rect.center();
        screen.tray_pointer(
            id,
            index,
            serial,
            stilra_wlclient::PointerEvent::Button {
                button: stilra_wlclient::BUTTON_LEFT,
                pressed: true,
                x: x.into(),
                y: y.into(),
            },
        );
        return true;
    }
    false
}
