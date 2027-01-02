//! A locked session on several monitors.
use super::*;
use wm::testing::internals::handlers::session::session_lock::presented::display_unlit;
use wm::testing::internals::output::hotplug::monitors_connected;
use wm::testing::internals::output::output_size::display_replaced;
use wm_gpu_frame::direct::DirectState;
use wm_links::contracts::SessionLockPresentedState as _;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_scene::fill::FillState as _;
use wm_window_ops::arrange::ArrangeState as _;

/// Whether every pixel is the plain background.
fn blank(state: &State, image: &[u8]) -> bool {
    let background = state.desktop_pixel();

    image
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == background)
}

pub(super) fn connected(
    id: u32,
    size: (i32, i32),
) -> wm_dispatch_base::output_cycle::hotplug::Connected {
    wm_dispatch_base::output_cycle::hotplug::Connected {
        id,
        name: format!("DP-{id}"),
        description: String::new(),
        size,
        refresh_mhz: 60_000,
    }
}

/// Plugs in a second monitor and returns the images of both after their first frame.
fn plug(state: &mut State) -> Vec<Vec<u8>> {
    monitors_connected(state, &[connected(1, LEFT), connected(2, RIGHT)]);
    state.split_views(&[1, 2]);
    draw(state)
}

/// Not even the first frame of a monitor plugged into a locked session shows the desktop.
#[stilra_unit::test]
fn a_monitor_plugged_in_while_locked_shows_nothing_of_the_desktop() {
    for locked in [false, true] {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        display_replaced(state, 1, LEFT, 60_000);
        let size = (state.w, state.h);
        let Ok(renderer) = wm_gpu::options::Selection::Vulkan.open("headless", size) else {
            return eprintln!("skipped: no Vulkan device");
        };

        state.render.gpu = Some(wm_state::GpuRenderer::new(renderer));

        // A window on each of the workspaces the two monitors show.
        for (id, workspace) in [(4, 0), (5, 1)] {
            let index = scene.surface(0, id);
            let surface = &mut scene.state.surfaces[index];
            surface.mapped = true;
            surface.image.w = 48;
            surface.image.h = 48;
            paint(surface, id);
            let window = surface.id;
            scene.state.model.switch(workspace);
            scene.state.model.insert_with_geometry(window, None, None);
        }

        let state = &mut scene.state;
        state.model.switch(0);
        state.arrange();
        state.session.lock.set_locked(locked);
        state.arrange();
        let shown = plug(state);

        for (monitor, image) in shown.iter().enumerate() {
            assert_eq!(blank(state, image), locked, "monitor {monitor}");
        }
    }
}

/// `locked` promises that no monitor shows the desktop any more.
#[stilra_unit::test]
fn a_lock_waits_for_the_locked_frame_of_every_monitor() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    monitors_connected(state, &[connected(1, LEFT), connected(2, RIGHT)]);
    state.split_views(&[1, 2]);
    let queued = state.clock.seq;
    state.session.lock.set_locked(true);
    let compose = |state: &mut State, output| {
        state.in_view(output, |state| {
            state.prepare_present();
            state.clock.seq += 1;
            state.clock.seq
        })
    };
    let first = compose(state, 1);
    let second = compose(state, 2);

    // The slower monitor still shows its frame from before.
    state.in_view(2, |state| state.lock_frame_shown(queued));
    state.in_view(1, |state| state.lock_frame_shown(first));
    assert!(!state.lock_presented());

    // A later flip of the fast one says nothing about the slow one.
    let later = compose(state, 1);
    assert!(later > second);
    state.in_view(1, |state| state.lock_frame_shown(later));
    assert!(!state.lock_presented());

    state.in_view(2, |state| state.lock_frame_shown(second));
    assert!(state.lock_presented());
}

/// The only monitor is turned off by its button, and the session locks before or after. Then
/// nothing is displayed, so `locked` is true at once; a suspend would wait for it otherwise.
/// While another console shows, the driver still has the last picture, and it has to wait.
#[stilra_unit::test]
fn a_monitor_that_returns_to_a_locked_session_shows_nothing_of_the_desktop() {
    for (locked_first, off) in [(false, true), (true, true), (false, false)] {
        let mut scene = Scene::new(1);
        monitors_connected(&mut scene.state, &[connected(1, LEFT)]);
        let Ok(renderer) = wm_gpu::options::Selection::Vulkan.open("headless", LEFT) else {
            return eprintln!("skipped: no Vulkan device");
        };

        scene.state.render.gpu = Some(wm_state::GpuRenderer::new(renderer));
        let index = scene.surface(0, 4);
        let state = &mut scene.state;
        let surface = &mut state.surfaces[index];
        surface.mapped = true;
        (surface.image.w, surface.image.h) = (48, 48);
        paint(surface, 4);
        let window = surface.id;
        state.model.insert_with_geometry(window, None, None);
        state.arrange();
        let frame = |state: &mut State| {
            state.prepare_present();
            let image = draw(state).remove(0);
            state.clock.seq += 1;
            state.lock_frame_shown(state.clock.seq);
            image
        };
        let image = frame(state);
        assert!(!blank(state, &image));

        let lock = |state: &mut State| {
            state.session.lock.set_locked(true);
            state.arrange();
        };

        if locked_first {
            lock(state);
            frame(state);
            assert!(state.lock_presented());
        }

        monitors_connected(state, &[]);
        state.display_left();

        if !locked_first {
            lock(state);
            assert!(
                !state.lock_presented(),
                "the driver may still show the desktop"
            );
        }

        if off {
            display_unlit(state);
        }

        assert_eq!(state.lock_presented(), off);

        display_replaced(state, 1, LEFT, 60_000);
        monitors_connected(state, &[connected(1, LEFT)]);
        state.display_returned();
        state.dirty.add(state.bounds());
        let image = frame(state);
        assert!(blank(state, &image), "locked first: {locked_first}");
        assert!(state.lock_presented());
    }
}
