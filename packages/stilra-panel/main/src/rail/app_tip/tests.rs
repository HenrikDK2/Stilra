#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
use crate::rail::widgets::Kind;
use crate::tests::wayland::{OUTPUT, Panel};
use panel_render::popup::PopupShell;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
    Layer, ZwlrLayerShellV1,
};

#[test]
fn minute_refresh_includes_open_tooltips() {
    let mut p = Panel::new();
    p.output(0);
    let state = &mut p.state;
    let mut content = Content::isolated();
    content.clock.full_date = "December 31".into();
    let mut screen = crate::input::keyboard::test_screen();
    screen.logical = (crate::rail::paint::RAIL_WIDTH as u32, 800);
    let index = screen
        .rail
        .as_ref()
        .unwrap()
        .widgets
        .iter()
        .position(|widget| matches!(widget.kind, Kind::Clock))
        .unwrap();
    screen.tip_hovered(Some(index));
    screen.show_tip(&content, &state.desktop, false);
    assert!(screen.detail == Some(Detail::AppTip(index)));
    assert_eq!(
        screen.tip.shown.as_ref().unwrap().description,
        "December 31"
    );

    let queue = &state.text_queue;
    let shell: ZwlrLayerShellV1 = p.globals.bind(queue, 4).unwrap();
    let output = state.screens.outputs().get(OUTPUT).unwrap();
    let layer = stilra_wlclient::LayerSurface::builder(Layer::Top)
        .output(output.wl_output())
        .build(&state.compositor, &shell, queue, OUTPUT);
    screen.role = Some(layer.role().clone());
    screen.surface = Some(layer.surface().clone());
    let globals = PopupShell {
        wm_base: &state.xdg,
        compositor: &state.compositor,
        scaling: &state.scaling,
        motion: content.config.dock_motion,
    };
    screen.update_popup(output, globals, queue, &mut state.live, &mut content.text);
    screen.popup.as_mut().unwrap().dirty = false;

    *state.screens.get_mut(OUTPUT).unwrap() = screen;
    content.clock.full_date = "January 1".into();
    state.minute_tick(&mut content);
    let screen = state.screens.get_mut(OUTPUT).unwrap();
    assert_eq!(screen.tip.shown.as_ref().unwrap().description, "January 1");
    assert!(screen.popup.as_ref().unwrap().dirty);
}
