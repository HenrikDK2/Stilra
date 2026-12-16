//! The greeter compositor is non-dumpable in the image that serves, through the Vulkan-layer
//! re-exec too (an exec resets the flag). The user-session compositor keeps the default.
use std::process::Command;
use stilra_test::Sandbox;

fn dumps_disabled(label: &str, args: &[&str], reexec: bool) -> bool {
    let sandbox = Sandbox::new(label);
    let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-wm"));
    sandbox.apply_xdg(&mut command);
    command
        .args(["--backend", "headless"])
        .args(args)
        .env("WM_TEST_REPORT_DUMPS", "1")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY");
    if reexec {
        command.env_remove("VK_LOADER_LAYERS_DISABLE");
    } else {
        command.env("VK_LOADER_LAYERS_DISABLE", "*");
    }
    let output = command.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    match stdout.trim() {
        "dumps-disabled=true" => true,
        "dumps-disabled=false" => false,
        other => panic!("unexpected probe output {other:?}"),
    }
}

#[test]
fn greeter_is_non_dumpable_after_the_reexec() {
    assert!(dumps_disabled(
        "dumps-greeter-reexec",
        &["--greeter", "/bin/true"],
        true
    ));
}

#[test]
fn greeter_is_non_dumpable_without_reexec() {
    assert!(dumps_disabled(
        "dumps-greeter",
        &["--greeter", "/bin/true"],
        false
    ));
}

#[test]
fn user_session_keeps_the_default() {
    assert!(!dumps_disabled("dumps-session", &[], true));
}
