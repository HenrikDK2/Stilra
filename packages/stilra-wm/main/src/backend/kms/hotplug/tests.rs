//! `/dev/input` watch: which directory events reach the session and what they ask for.
use super::{Changes, watch_nodes};
use std::{
    fs::{self, OpenOptions, Permissions},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use stilra_sys::{event::Poll, inotify::DirectoryWatch};
use stilra_test::Sandbox;

struct Fixture {
    directory: Sandbox,
    watch: DirectoryWatch,
    _poll: Poll,
}

impl Fixture {
    fn new(name: &str, nodes: &[&str]) -> Self {
        let directory = Sandbox::new(&format!("stilra-hotplug-{name}"));

        for node in nodes {
            fs::write(directory.join(node), b"").unwrap();
        }

        let poll = Poll::new().unwrap();
        let watch = watch_nodes(&poll, directory.path(), 1).unwrap();

        Self {
            directory,
            watch,
            _poll: poll,
        }
    }

    fn node(&self, name: &str) -> PathBuf {
        self.directory.join(name)
    }

    fn changes(&self) -> Changes {
        Changes::drain(&self.watch, self.directory.path()).unwrap()
    }
}

fn none_open(_: &Path) -> bool {
    false
}

#[stilra_unit::test]
fn opening_existing_nodes_is_silent() {
    let fixture = Fixture::new("open", &["event3"]);

    for _ in 0..100 {
        drop(
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(fixture.node("event3"))
                .unwrap(),
        );
    }

    assert_eq!(
        fixture.changes(),
        Changes::default(),
        "open/close woke the watch"
    );
}

#[stilra_unit::test]
fn created_node_is_openable() {
    let fixture = Fixture::new("create", &[]);
    fs::write(fixture.node("event7"), b"").unwrap();
    let changes = fixture.changes();

    assert!(changes.wants(&fixture.node("event7"), none_open));
    assert!(!changes.wants(&fixture.node("event2"), none_open));
    assert!(!changes.everything);
}

#[stilra_unit::test]
fn deleted_node_is_gone_without_scan() {
    let fixture = Fixture::new("delete", &["event3"]);
    fs::remove_file(fixture.node("event3")).unwrap();
    let changes = fixture.changes();

    assert_eq!(changes.gone, [fixture.node("event3")]);
    assert!(changes.openable.is_empty(), "removal must not scan sysfs");
}

#[stilra_unit::test]
fn renamed_node_is_gone_and_openable() {
    let fixture = Fixture::new("rename", &["event3"]);
    fs::rename(fixture.node("event3"), fixture.node("event4")).unwrap();
    let changes = fixture.changes();

    assert_eq!(
        changes.gone,
        [fixture.node("event3"), fixture.node("event4")]
    );
    assert_eq!(changes.openable, [fixture.node("event4")]);
}

#[stilra_unit::test]
fn replaced_node_is_reopened() {
    let fixture = Fixture::new("replace", &["event3"]);
    let staged = fixture.node(".staged");
    fs::write(&staged, b"").unwrap();
    fs::rename(&staged, fixture.node("event3")).unwrap();
    let changes = fixture.changes();

    // The open device at event3 is checked for a new inode, then event3 opened again.
    assert_eq!(changes.gone, [fixture.node("event3")]);
    assert!(changes.wants(&fixture.node("event3"), none_open));
}

#[stilra_unit::test]
fn access_change_opens_closed_nodes_only() {
    let fixture = Fixture::new("access", &["event3"]);
    let node = fixture.node("event3");
    fs::set_permissions(&node, Permissions::from_mode(0o660)).unwrap();
    let changes = fixture.changes();

    assert!(changes.gone.is_empty());
    assert!(changes.wants(&node, none_open));
    assert!(
        !changes.wants(&node, |path| path == node),
        "open node rescanned"
    );
}

#[stilra_unit::test]
fn other_names_are_ignored() {
    let fixture = Fixture::new("names", &["js0"]);
    fs::write(fixture.node("mouse0"), b"").unwrap();
    fs::remove_file(fixture.node("js0")).unwrap();
    fs::create_dir(fixture.node("by-id")).unwrap();

    assert_eq!(fixture.changes(), Changes::default());
}

#[stilra_unit::test]
fn overflow_checks_everything() {
    let fixture = Fixture::new("overflow", &[]);
    let limit: usize = fs::read_to_string("/proc/sys/fs/inotify/max_queued_events")
        .map_or(16_384, |limit| limit.trim().parse().unwrap());
    let churn = fixture.node("mouse0");

    for _ in 0..=limit / 2 {
        fs::write(&churn, b"").unwrap();
        fs::remove_file(&churn).unwrap();
    }

    let changes = fixture.changes();

    assert!(changes.everything);
    assert!(changes.wants(&fixture.node("event9"), none_open));
    assert!(!changes.wants(&fixture.node("event9"), |_| true));
}

#[stilra_unit::test]
fn a_mouse_with_keys_is_not_reported_as_only_a_keyboard() {
    use super::{evdev, evdev_wakeup_name};

    let name = evdev_wakeup_name;
    assert_eq!(name(evdev::Kind::Keyboard, true), "evdev: keyboard+mouse");
    assert_eq!(name(evdev::Kind::Keyboard, false), "evdev: keyboard");
    assert_eq!(name(evdev::Kind::Mouse, true), "evdev: mouse");
}
