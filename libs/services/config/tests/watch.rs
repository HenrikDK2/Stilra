//! Atomic editor saves and preference writes can replace either side of a link.

#![cfg(feature = "watch")]

use std::{fs, os::unix::fs::symlink};

use stilra_config::{WatchedConfig, edit_file, read_to_string};
use stilra_test::Sandbox;

fn snapshot(watch: &mut WatchedConfig) -> Option<String> {
    watch.on_ready(read_to_string).unwrap().transpose().unwrap()
}

#[test]
fn linked_config_reloads_target_writes_and_follows_link_replacement() {
    let dir = Sandbox::new("config-link");
    let dots = dir.create_dir("dotfiles");
    let target = dots.join("settings");
    let config = dir.join("config");
    fs::write(&target, "files { }\n").unwrap();
    symlink("dotfiles/settings", &config).unwrap();
    let mut watch = WatchedConfig::open_writeback(&config).unwrap();

    for value in ["grid", "list"] {
        edit_file(&config, "files", &[("view", value)]).unwrap();
        assert_eq!(
            snapshot(&mut watch),
            Some(fs::read_to_string(&target).unwrap())
        );
        assert!(config.is_symlink());
    }

    // Retarget to a sibling, so both names now share a watch descriptor.
    let other = dir.join("other");
    fs::write(&other, "panel { }\n").unwrap();
    symlink("other", dir.join("next")).unwrap();
    fs::rename(dir.join("next"), &config).unwrap();
    assert_eq!(snapshot(&mut watch).as_deref(), Some("panel { }\n"));
    fs::write(&target, "old").unwrap();
    fs::write(dir.join("unrelated"), "noise").unwrap();
    assert_eq!(snapshot(&mut watch), None);
    fs::write(&other, "files { }\n").unwrap();
    assert_eq!(snapshot(&mut watch).as_deref(), Some("files { }\n"));

    fs::write(dir.join("regular"), "output { }\n").unwrap();
    fs::rename(dir.join("regular"), &config).unwrap();
    assert_eq!(snapshot(&mut watch).as_deref(), Some("output { }\n"));
    fs::write(&other, "old").unwrap();
    assert_eq!(snapshot(&mut watch), None);
    fs::write(&config, "files { }\n").unwrap();
    assert_eq!(snapshot(&mut watch).as_deref(), Some("files { }\n"));
}

#[test]
fn override_created_after_startup_takes_precedence_until_removed() {
    use stilra_config::read_bytes;
    if let Some(home) = std::env::var_os("STILRA_WATCH_TEST_HOME") {
        let home = std::path::Path::new(&home);
        let system = home.join("system");
        let user = home.join("stilra/config");
        fs::write(&system, "default").unwrap();
        let mut watch = WatchedConfig::open(&system).unwrap();
        let poll = stilra_sys::event::Poll::new().unwrap();
        watch.register(&poll, 42).unwrap();
        fs::write(&system, "updated").unwrap();
        assert_eq!(snapshot(&mut watch).as_deref(), Some("updated"));
        fs::create_dir(home.join("stilra")).unwrap();
        fs::write(&user, "user").unwrap();
        assert_eq!(poll.try_wait().unwrap(), Some(42));
        assert_eq!(snapshot(&mut watch).as_deref(), Some("user"));
        assert_eq!(read_bytes(&system).unwrap(), b"user");
        fs::write(&user, "changed").unwrap();
        assert_eq!(snapshot(&mut watch).as_deref(), Some("changed"));
        fs::remove_file(user).unwrap();
        assert_eq!(snapshot(&mut watch).as_deref(), Some("updated"));
        assert_eq!(poll.try_wait().unwrap(), None);
        return;
    }
    let dir = Sandbox::new("config-override");
    let home = dir.create_dir("xdg");
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "override_created_after_startup_takes_precedence_until_removed",
        ])
        .env("STILRA_WATCH_TEST_HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .env("STILRA_DEFAULT_CONFIG", home.join("system"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn ordinary_configuration_requires_a_regular_target() {
    let dir = Sandbox::new("config-nonregular");
    let path = dir.join("config");
    symlink("/dev/null", &path).unwrap();
    assert!(read_to_string(&path).is_err());
    assert!(stilra_config::read_bytes(&path).is_err());
}
