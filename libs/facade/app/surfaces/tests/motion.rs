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
