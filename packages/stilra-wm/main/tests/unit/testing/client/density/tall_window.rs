//! A window larger than the screen floats with its title bar in view.

use super::super::Client;
use stilra_journey::testing::PassHarness;
use wm::internals::drag::float::DragFloatState as _;
use wm_core::layout::Rect;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_lifecycle::pass::PassState as _;
use wm_state::State;

const RULE: &str = "app tall {\n floating = yes\n}\n";

#[stilra_unit::test]
fn a_window_larger_than_the_screen_keeps_its_top_left_in_view() {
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
    let area = state.model.usable_area();
    let placed = |state: &State| state.model.rect(state.surfaces[0].id).unwrap();
    let corner = |rect: Rect| (rect.x, rect.y);

    // Limits set before the first buffer decide the size the window opens at.
    let window = client.create_window("tall", 0x20_60_c0);
    let toplevel = client.handlers.windows[window.0].toplevel.clone();
    toplevel.set_min_size(area.w + 400, area.h + 600);
    pump(&mut client, &mut state);
    assert!(state.surfaces[0].mapped);
    assert!(placed(&state).h > area.h, "{:?}", placed(&state));
    assert_eq!(corner(placed(&state)), (area.x, area.y), "opened");

    // The whole window is kept, so dragging it up shows what lies below the screen.
    let shown = |state: &State| {
        let surface = &state.surfaces[0];
        let border = 2 * surface.border_width();
        let rect = surface.rect.unwrap();
        (
            (rect.w - border, rect.h - border),
            (surface.image.w, surface.image.h),
        )
    };
    assert_eq!(
        shown(&state),
        ((area.w + 400, area.h + 600), (area.w + 400, area.h + 600))
    );

    // The shortcut that floats a tiled window.
    let id = state.surfaces[0].id;
    state.set_floating(id, false, None);
    state.set_floating(id, true, None);
    assert_eq!(corner(placed(&state)), (area.x, area.y), "floated");

    // A window that fits stays centered, until the client asks for more room.
    toplevel.set_min_size(200, 100);
    toplevel.set_max_size(200, 100);
    client.window(window).surface.commit();
    pump(&mut client, &mut state);
    let fits = placed(&state);
    assert!(
        fits.x > area.x && fits.y > area.y && fits.h < area.h,
        "{fits:?}"
    );
    toplevel.set_max_size(0, 0);
    toplevel.set_min_size(200, area.h * 3);
    client.window(window).surface.commit();
    pump(&mut client, &mut state);
    assert_eq!(placed(&state).y, area.y, "grown");
    assert_eq!(
        placed(&state).x,
        fits.x,
        "the axis that fits stays centered"
    );
}
