pub use panel_input::keyboard::*;

#[cfg(test)]
pub(crate) fn test_screen() -> crate::Screen {
    let mut screen = crate::Screen::default();
    let plan = crate::rail::widgets::Plan {
        numbers: vec![1, 2, 3],
        ..Default::default()
    };
    let rail = crate::rail::widgets::Rail::new(
        1080,
        plan,
        &crate::session::desktop::Desktop::default(),
        &crate::status::providers::Demo,
    );
    screen.dirty = vec![false; rail.widgets.len() + 4 + crate::dashboard::drawer::CONTROLS.len()];
    screen.rail = Some(rail);
    screen
}

#[cfg(test)]
mod slider_grab_tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
    use super::test_screen;

    #[test]
    fn releasing_slider_over_workspace_ends_the_grab() {
        release_over_rail(false);
    }

    #[test]
    fn tray_cannot_consume_a_grabbed_slider_release() {
        release_over_rail(true);
    }

    fn release_over_rail(tray: bool) {
        let mut screen = test_screen();
        screen.drawer = Some(crate::dashboard::drawer::View::Dashboard);
        screen.drawer_input.slider_drag = Some((0, 35));
        let rail = screen.rail.as_mut().unwrap();
        let index = if tray {
            let index = rail.tray_start();
            rail.widgets[index].kind = crate::rail::widgets::Kind::Tray(42);
            rail.layout_indicators();
            index
        } else {
            0
        };

        let (x, y) = rail.widgets[index].rect.center();
        screen.hover_rail(Some(index));
        assert_eq!(screen.rail.as_ref().unwrap().pointer.hovered(), Some(index));
        let mut panel = crate::tests::wayland::Panel::new();
        let output = crate::tests::wayland::OUTPUT;
        *panel.state.screens.get_mut(output).unwrap() = screen;
        stilra_wlclient::SeatHandler::pointer_event(
            &mut panel.state,
            crate::input::SurfaceKey {
                output,
                popup: false,
            },
            stilra_wlclient::PointerEvent::Button {
                button: stilra_wlclient::BUTTON_LEFT,
                pressed: false,
                x: x.into(),
                y: y.into(),
            },
        );

        let screen = panel.state.screens.get_mut(output).unwrap();
        assert!(screen.rail_actions.is_empty());
        assert!(screen.tray.commands.is_empty());
        assert!(screen.drawer_input.slider_drag.is_none());
        assert!(!screen.end_slider_drag());
        assert!(screen.commands.is_empty());
    }
}
