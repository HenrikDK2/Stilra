//! A client drawing at twice the logical size on an output of scale 1.15.

use wm::internals::drag::float::DragFloatState as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_lifecycle::pass::PassState as _;
mod size_limits;
mod tall_window;

use super::Client;
use stilra_journey::testing::PassHarness;
use wm_output::scale::Scale;

/// Physical size of the client's default 400x300 window at a scale of 1.15.
const PHYSICAL: (i32, i32) = (460, 345);

const RULE: &str = "app dense {\n floating = yes\n}\n";

/// The window's content once `float` and the client's answers settled. `shadow` logical
/// pixels around the window belong to the client's own decoration.
fn floated(
    float: impl FnOnce(&mut wm_state::State, u32),
    rule: Option<&str>,
    shadow: i32,
) -> (i32, i32) {
    let (harness, socket) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    state.outputs[0].scale = Scale::from_120(138);
    state.scale = Scale::from_120(138);

    if let Some(rule) = rule {
        state.style.apps = wm_core::config::Config::parse(rule, wm_core::keymap::Mods::SUPER)
            .unwrap()
            .apps;
    }

    let mut client = Client::connect(socket).unwrap();
    let mut pump = |client: &mut Client, state: &mut wm_state::State| {
        for _ in 0..6 {
            client.dispatch().unwrap();
            state
                .batch_motion(|state| display.dispatch_clients(state))
                .unwrap();
            let handle = display.handle();
            state.before_draw(&handle);
            state.flush_client_events(&mut display).unwrap();
            client.dispatch().unwrap();
        }
    };
    pump(&mut client, &mut state);
    let window = client.create_window("dense", 0x20_60_c0);
    client.handlers.windows[window.0].buffer_scale = 2;

    if shadow > 0 {
        let (w, h) = (400 - 2 * shadow, 300 - 2 * shadow);
        let xdg = &client.handlers.windows[window.0].xdg;
        xdg.set_window_geometry(shadow, shadow, w, h);
    }

    pump(&mut client, &mut state);
    let id = state.surfaces[0].id;
    assert!(state.surfaces[0].mapped);
    float(&mut state, id);
    pump(&mut client, &mut state);
    assert!(state.model.floating(id));

    let rect = state.model.rect(id).unwrap();
    let border = 2 * state.surfaces[0].border_width();
    (rect.w - border, rect.h - border)
}

#[stilra_unit::test]
fn floating_a_window_keeps_its_size_not_its_buffers() {
    assert_eq!(
        floated(|state, id| state.set_floating(id, true, None), None, 0),
        PHYSICAL
    );
}

#[stilra_unit::test]
fn a_window_that_opens_floating_has_its_size_not_its_buffers() {
    assert_eq!(floated(|_, _| {}, Some(RULE), 0), PHYSICAL);
}

#[stilra_unit::test]
fn a_floating_window_leaves_out_the_clients_shadow() {
    // 360x260 logical pixels inside a shadow of 20.
    assert_eq!(floated(|_, _| {}, Some(RULE), 20), (414, 299));
}
