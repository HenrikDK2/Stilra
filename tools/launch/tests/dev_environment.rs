//! Command-count and state tests of the developer wrapper, not measurements of real Nix startup.

mod launch_case;

#[path = "dev_environment/cache.rs"]
mod cache;
#[path = "dev_environment/concurrency.rs"]
mod concurrency;
#[path = "dev_environment/failure.rs"]
mod failure;
#[path = "dev_environment/inputs.rs"]
mod inputs;
#[path = "dev_environment/support.rs"]
mod support;

#[test]
fn a_descendant_with_open_output_does_not_hold_the_supervisor() {
    use std::process::Command;
    use std::time::{Duration, Instant};
    let fixture = launch_case::LaunchCase::new("held-output");
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 5 & printf ready"]);
    let started = Instant::now();
    let output = fixture.run(command, Duration::from_secs(1), "fixture timed out");
    assert_eq!(output.stdout, b"ready");
    assert!(started.elapsed() < Duration::from_secs(2));
}
