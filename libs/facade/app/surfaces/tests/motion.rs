#![cfg(feature = "ui")]
use std::{env, fs, process::Command};
use stilra_app_surfaces::motion::MotionPreference;
use stilra_test::Sandbox;

const CHILD: &str = "STILRA_MOTION_TEST_CHILD";

/// The configuration is chosen through the process environment, so each case runs alone, with
/// nothing inherited that selects another motion setting.
fn child(name: &str, sandbox: &Sandbox) {
    let mut command = Command::new(env::current_exe().unwrap());
    sandbox.apply_xdg(command.env_clear());
    let status = command
        .args(["--exact", name])
        .env(CHILD, "1")
        .status()
        .unwrap();
    assert!(status.success());
}

/// `config/stilra` below the sandbox, where `apply_xdg` points the child.
fn configure(sandbox: &Sandbox, files: &[(&str, &str)]) {
    let directory = sandbox.create_dir("config/stilra");

    for (name, text) in files {
        fs::write(directory.join(name), text).unwrap();
    }
}

#[test]
fn session_motion_applies_local_overrides_of_managed_defaults() {
    if env::var_os(CHILD).is_some() {
        assert!(!MotionPreference::session().enabled());
        return;
    }

    let sandbox = Sandbox::new("motion-managed");
    configure(
        &sandbox,
        &[
            ("config.managed", "animations = on\n"),
            ("config.local", "animations = off\n"),
        ],
    );
    child(
        "session_motion_applies_local_overrides_of_managed_defaults",
        &sandbox,
    );
}

#[test]
fn pointer_fades_follow_the_users_motion_setting() {
    if env::var_os(CHILD).is_some() {
        // `u64::MAX` samples every fade as finished.
        assert_eq!(
            stilra_app_surfaces::pointer::Motion::new().sample(7),
            u64::MAX
        );
        return;
    }

    let sandbox = Sandbox::new("motion-pointer");
    configure(&sandbox, &[("config", "animations = off\n")]);
    child("pointer_fades_follow_the_users_motion_setting", &sandbox);
}

#[test]
fn curves_run_from_zero_to_one_and_stay_ordered() {
    use stilra_app_surfaces::motion::Transition;

    let t = Transition::new(0, 100);

    for curve in [
        Transition::ease_out_quart,
        Transition::ease_out_cubic,
        Transition::ease_in_cubic,
    ] {
        assert_eq!(curve(t, 0), 0.0);
        assert_eq!(curve(t, 100), 1.0);
        assert!(curve(t, 50) > 0.0 && curve(t, 50) < 1.0);
    }

    assert!(t.ease_out_quart(30) > t.ease_out_cubic(30));
    assert!(t.ease_out_cubic(30) > t.ease_out(30));
    assert!(t.ease_in_cubic(50) < 0.5);
}

#[test]
fn reduced_motion_jumps_without_frames() {
    let mut driver = stilra_app_surfaces::ScrollDriver::default();
    let mut offset = 0;
    driver.step(&mut offset, 500, false, 0, 72.0);
    assert_eq!(offset, 72);
    assert!(!driver.animating());
}

#[test]
fn outside_writes_become_jumps() {
    const MS: u64 = 1_000_000;
    let mut driver = stilra_app_surfaces::ScrollDriver::default();
    let mut offset = 0;
    driver.step(&mut offset, 500, true, 0, 300.0);
    offset = 10;
    let (_, more) = driver.tick(&mut offset, 500, true, 8 * MS);
    assert!(!more && offset == 10);
}

#[test]
fn scroll_step_is_the_smallest_whole_pixel_move() {
    use stilra_app_surfaces::{scroll_step, wl::Scale};

    for (units, step) in [(120, 1), (240, 1), (150, 4), (180, 2), (138, 20)] {
        assert_eq!(scroll_step(Scale::from_units(units)), step, "{units}");
    }
}
