//! Size limits a client sets in logical pixels, on an output whose scale changes.

use super::super::Client;
use stilra_journey::testing::PassHarness;
use wm::internals::output::output_scale::set_output_scales;
use wm_capture_ops::surface_scale::SurfaceScaleState as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_lifecycle::pass::PassState as _;
use wm_output::scale::Scale;
use wm_state::State;

const RULE: &str = "app limited {\n floating = yes\n}\n";

#[stilra_unit::test]
fn size_limits_follow_a_scale_change() {
    let (harness, socket) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    state.style.apps = wm_core::config::Config::parse(RULE, wm_core::keymap::Mods::SUPER)
        .unwrap()
        .apps;
    let mut client = Client::connect(socket).unwrap();
    let mut pump = |client: &mut Client, state: &mut State| {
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
    let window = client.create_window("limited", 0x20_60_c0);
    let toplevel = client.handlers.windows[window.0].toplevel.clone();
    toplevel.set_min_size(301, 201);
    toplevel.set_max_size(501, 0);
    pump(&mut client, &mut state);
    let limits = |state: &State| {
        let limits = state.surfaces[0].window.limits;
        (limits.min, limits.max)
    };
    assert!(state.surfaces[0].mapped);
    assert_eq!(limits(&state), ((301, 201), (501, 0)));

    for (scale_120, expected) in [
        (240, ((602, 402), (1002, 0))),
        (180, ((452, 302), (752, 0))),
        (120, ((301, 201), (501, 0))),
    ] {
        set_output_scales(&mut state, Some(scale_120), &[], Default::default(), false);
        pump(&mut client, &mut state);
        assert_eq!(state.surfaces[0].scale, Scale::from_120(scale_120));
        assert_eq!(limits(&state), expected, "at {scale_120} 120ths");
    }

    // A limit without a commit waits, and then applies at the scale of that time.
    toplevel.set_max_size(601, 0);
    pump(&mut client, &mut state);
    state.outputs[0].scale = Scale::from_120(240);
    state.assign_surface_scales();
    assert_eq!(limits(&state), ((602, 402), (1002, 0)));
    client.window(window).surface.commit();
    pump(&mut client, &mut state);
    assert_eq!(limits(&state), ((602, 402), (1202, 0)));
}
