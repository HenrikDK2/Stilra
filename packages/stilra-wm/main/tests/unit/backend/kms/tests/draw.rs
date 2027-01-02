//! Frame by frame through the KMS login gate: what the greeter's compositor puts
//! on screen as its client ends, and what the desktop waits for.
//!
//! A `Head` needs a DRM card, so these call the gate `Head::frame_gate` calls.

use wm_render::animation::login::AnimationLoginState as _;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_scene::fill::FillState as _;
pub(crate) mod log;
pub(crate) mod rig;

use rig::{FRACTIONAL, PICTURE, Rig, SECOND, SIZE, filled};
use stilra_sys::event::{Poll, Timer};
use wm::testing::internals::handlers::session::session_lock::presented::display_unlit;
use wm::testing::internals::output::hotplug::monitors_connected;
use wm::testing::scene::Scene;
use wm_backend_kms::draw::held_by_login;
use wm_backend_kms::pacing::Pace;
use wm_core::pixels::Pixels;
use wm_dispatch_base::output_cycle::hotplug::Connected;

/// The greeter's last frame stays while its process ends, and no longer than the
/// bound. Returns the plain frame and the login screen's.
fn keeps_its_last_frame(rig: &mut Rig) -> (Vec<u8>, Vec<u8>) {
    let plain = rig.wake(SECOND);
    rig.lock();
    rig.show_login_screen();
    let login = rig.wake(2 * SECOND);
    assert!(login != plain, "the login screen");

    rig.disconnect();

    // The handoff copies whatever is on screen once the process has ended too.
    for now in [3 * SECOND, 3 * SECOND + SECOND / 2] {
        assert!(rig.wake(now) == login, "a frame at {now} ns");
    }
    assert_eq!(rig.pace.deadline, Some(5 * SECOND), "the loop wakes then");
    assert!(rig.wake(8 * SECOND) == plain, "the wait ended");

    (plain, login)
}

#[stilra_unit::test]
fn the_greeters_compositor_never_draws_over_its_last_frame() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    let background = rig.state.desktop_pixel();
    let (plain, login) = keeps_its_last_frame(&mut rig);
    assert!(filled(&plain, background) && filled(&login, PICTURE));
}

#[stilra_unit::test]
fn the_greeters_compositor_keeps_its_last_frame_at_a_fractional_scale() {
    let Some(mut rig) = Rig::scaled(true, FRACTIONAL) else {
        return;
    };
    let background = rig.state.desktop_pixel();
    assert_eq!(rig.state.outputs[0].scale.units_120(), FRACTIONAL);
    let (plain, login) = keeps_its_last_frame(&mut rig);
    assert!(filled(&plain, background) && filled(&login, PICTURE));
}

#[stilra_unit::test]
fn the_greeters_compositor_keeps_its_last_frame_in_hdr() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };

    let settings = wm_color_ops::output_color::Settings {
        white: None,
        frame_average: None,
        peak: None,
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    wm_color_ops::output_color::start_with_target(&mut rig.state, settings, Pixels::Pending);
    keeps_its_last_frame(&mut rig);
    assert!(rig.state.render.output_color.is_some(), "still HDR");
}

#[stilra_unit::test]
fn lock_surfaces_that_go_while_the_greeter_stays_are_drawn_at_once() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    let plain = rig.wake(SECOND);
    rig.lock();
    let (surface, role) = rig.show_login_screen();
    let login = rig.wake(2 * SECOND);
    role.destroy();
    surface.destroy();
    rig.pump();
    assert!(rig.wake(3 * SECOND) == plain);

    rig.show_login_screen();
    assert!(rig.wake(4 * SECOND) == login);
}

#[stilra_unit::test]
fn replugging_the_only_monitor_at_the_login_screen_does_not_stall() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    let background = rig.state.desktop_pixel();
    rig.lock();
    rig.show_login_screen();
    assert!(filled(&rig.wake(SECOND), PICTURE));

    // As the KMS session reports it: dark with its output kept, then another monitor.
    display_unlit(&mut rig.state);
    monitors_connected(&mut rig.state, &[]);
    let monitor = Connected {
        id: 2,
        name: "DP-2".into(),
        description: String::new(),
        size: SIZE,
        refresh_mhz: 60_000,
    };
    monitors_connected(&mut rig.state, &[monitor]);
    rig.state.display_returned();
    rig.pump();

    assert_eq!(rig.state.outputs.len(), 1);
    assert_eq!(rig.state.outputs[0].id, 2, "the new monitor");
    assert!(filled(&rig.wake(2 * SECOND), background), "drawn at once");
    assert_eq!(rig.pace.deadline, None, "nothing was held");

    rig.show_login_screen();
    assert!(filled(&rig.wake(3 * SECOND), PICTURE));
}

/// The lock of a user's session stays opaque over the desktop when its client dies.
#[stilra_unit::test]
fn a_users_session_draws_its_lock_without_waiting_for_a_lost_client() {
    let Some(mut rig) = Rig::new(false) else {
        return;
    };
    let background = rig.state.desktop_pixel();
    rig.lock();
    rig.show_login_screen();
    assert!(filled(&rig.wake(SECOND), PICTURE));

    rig.disconnect();

    assert!(filled(&rig.wake(2 * SECOND), background));
}

#[stilra_unit::test]
fn the_desktop_keeps_the_copied_picture_until_the_wallpaper_maps() {
    let mut scene = Scene::new(1);
    let poll = Poll::new().unwrap();
    let mut pace = Pace::new(Default::default(), Timer::registered(&poll, 7).unwrap());
    let id = scene.state.outputs[0].id;
    let canvas = scene.state.outputs[0].canvas;
    scene.state.begin_login(&[id]);
    let now = stilra_sys::time::monotonic_ns();
    assert!(held_by_login(&mut scene.state, &mut pace, now).unwrap());
    assert!(pace.deadline.is_some_and(|until| until > now));

    let index = scene.surface(0, 4);
    let surface = &mut scene.state.surfaces[index];
    surface.layer_shell.namespace = "wallpaper".into();
    surface.order.layer = -2;
    surface.mapped = true;
    surface.rect = Some(canvas);

    assert!(!held_by_login(&mut scene.state, &mut pace, now).unwrap());
}
