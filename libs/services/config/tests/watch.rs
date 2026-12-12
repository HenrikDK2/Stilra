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
