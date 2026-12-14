use super::*;
use std::process::Command;
use std::time::{Duration, SystemTime};

const OFFLINE: &str = "fetch --locked --offline --quiet";
const ONLINE: &str = "fetch --locked --quiet";

fn command(sandbox: &Sandbox, home: &Path) -> Command {
    let mut command = sandbox.command("prefetch::prefetch_child");
    command.env("SANDBOX_EXPECTED_CARGO_HOME", home);
    command
}

fn calls(sandbox: &Sandbox) -> Vec<String> {
    fs::read_to_string(sandbox.root.join("cargo-commands.log"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn stamp(sandbox: &Sandbox) -> PathBuf {
    sandbox.repo.join(".target/dev-env/cargo-fetch.stamp")
}

fn old_stamp(sandbox: &Sandbox) {
    let stamp = stamp(sandbox);
    fs::create_dir_all(stamp.parent().unwrap()).unwrap();
    fs::write(&stamp, "old marker").unwrap();

    for (path, seconds) in [(sandbox.repo.join("Cargo.lock"), 1), (stamp, 2)] {
        fs::File::open(path)
            .unwrap()
            .set_times(
                fs::FileTimes::new()
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
            )
            .unwrap();
    }
}

#[test]
fn success_fetches_once_without_a_probe_or_readiness_marker() {
    let sandbox = Sandbox::new();
    let home = sandbox.root.join("cargo");
    sandbox.run(command(&sandbox, &home));
    assert_eq!(calls(&sandbox), [OFFLINE]);
    assert!(!stamp(&sandbox).exists());
}

#[test]
fn an_old_fresh_stamp_cannot_skip_preparation() {
    let sandbox = Sandbox::new();
    old_stamp(&sandbox);
    let before = fs::metadata(stamp(&sandbox)).unwrap().modified().unwrap();
    sandbox.run(command(&sandbox, &sandbox.root.join("cargo")));
    assert_eq!(calls(&sandbox), [OFFLINE]);
    assert_eq!(fs::read_to_string(stamp(&sandbox)).unwrap(), "old marker");
    assert_eq!(
        fs::metadata(stamp(&sandbox)).unwrap().modified().unwrap(),
        before
    );
}

#[test]
fn changing_cargo_home_fetches_the_new_cache() {
    let sandbox = Sandbox::new();
    old_stamp(&sandbox);
    let first = sandbox.root.join("first-cargo");
    let second = sandbox.root.join("second-cargo");
    sandbox.run(command(&sandbox, &first));
    sandbox.run(command(&sandbox, &second));
    assert_eq!(calls(&sandbox), [OFFLINE, OFFLINE]);
    assert_eq!(
        fs::read_to_string(sandbox.root.join("cargo.log")).unwrap(),
        format!("{}\n{}\n", first.display(), second.display())
    );
    assert!(second.join("registry/src").is_dir());
}

#[test]
fn changed_lock_content_with_preserved_mtime_still_fetches() {
    let sandbox = Sandbox::new();
    old_stamp(&sandbox);
    let home = sandbox.root.join("cargo");
    sandbox.run(command(&sandbox, &home));
    let lock = sandbox.repo.join("Cargo.lock");
    let before = fs::metadata(&lock).unwrap().modified().unwrap();
    fs::write(&lock, "different locked dependencies\n").unwrap();
    fs::File::open(lock)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(before))
        .unwrap();
    sandbox.run(command(&sandbox, &home));
    assert_eq!(calls(&sandbox), [OFFLINE, OFFLINE]);
}

#[test]
fn offline_failure_retries_online_once_with_visible_diagnostics() {
    let sandbox = Sandbox::new();
    let mut command = command(&sandbox, &sandbox.root.join("cargo"));
    command
        .env("SANDBOX_OFFLINE_STATUS", "1")
        .env("SANDBOX_ONLINE_DIAGNOSTIC", "1");
    let output = sandbox.run(command);
    assert_eq!(calls(&sandbox), [OFFLINE, ONLINE]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("online fixture reached"));
    assert!(!stderr.contains("offline fixture failed"));
    assert!(!stamp(&sandbox).exists());
}

#[test]
fn failed_preparation_keeps_the_existing_failure_message() {
    let sandbox = Sandbox::new();
    let mut command = command(&sandbox, &sandbox.root.join("cargo"));
    command
        .env("SANDBOX_OFFLINE_STATUS", "1")
        .env("SANDBOX_ONLINE_STATUS", "9")
        .env("SANDBOX_EXPECTED_ERROR", "exit");
    sandbox.run(command);
    assert_eq!(calls(&sandbox), [OFFLINE, ONLINE]);
    assert!(!stamp(&sandbox).exists());
}

#[test]
fn interrupted_offline_fetch_never_retries_online() {
    let sandbox = Sandbox::new();
    let mut command = command(&sandbox, &sandbox.root.join("cargo"));
    command
        .env("SANDBOX_OFFLINE_SIGNAL", "TERM")
        .env("SANDBOX_EXPECTED_ERROR", "signal");
    let output = sandbox.run(command);
    assert_eq!(calls(&sandbox), [OFFLINE]);
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("cargo fetch --locked interrupted by signal 15")
    );
    assert!(!stamp(&sandbox).exists());
}

#[test]
fn missing_cargo_keeps_already_built_launches_available() {
    let sandbox = Sandbox::new();
    fs::remove_file(sandbox.root.join("bin/cargo")).unwrap();
    sandbox.run(command(&sandbox, &sandbox.root.join("cargo")));
    assert!(calls(&sandbox).is_empty());
    assert!(!stamp(&sandbox).exists());
}

#[test]
fn non_executable_cargo_reports_its_spawn_error() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let path = sandbox.root.join("bin/cargo");
    fs::remove_file(&path).unwrap();
    fs::write(&path, "not executable\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    let mut command = command(&sandbox, &sandbox.root.join("cargo"));
    command.env("SANDBOX_EXPECTED_ERROR", "spawn");
    sandbox.run(command);
    assert!(calls(&sandbox).is_empty());
    assert!(!stamp(&sandbox).exists());
}

#[test]
#[ignore = "subprocess fixture"]
fn prefetch_child() {
    let root = PathBuf::from(std::env::var_os("SANDBOX_TEST_ROOT").unwrap());
    let cargo = PathBuf::from(std::env::var_os("SANDBOX_EXPECTED_CARGO_HOME").unwrap());
    let result = host::prefetch_registry(&root.join("repo"), &cargo);

    match std::env::var("SANDBOX_EXPECTED_ERROR").as_deref() {
        Ok("exit") => assert_eq!(result.unwrap_err(), "cargo fetch --locked failed"),
        Ok("signal") => {
            let error = result.unwrap_err();
            assert_eq!(error, "cargo fetch --locked interrupted by signal 15");
            eprintln!("{error}");
        }
        Ok("spawn") => {
            let error = result.unwrap_err();
            assert!(error.starts_with("cargo fetch --locked: "));
            assert!(error.contains("Permission denied"));
        }
        _ => result.unwrap(),
    }
}
