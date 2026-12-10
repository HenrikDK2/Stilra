use super::consumer::fields;
use super::environment::{bus_path, check};
use super::measure::stats;
use crate::common::json::Json;
use std::path::Path;

#[test]
fn stats_rank_like_bench_stats() {
    let summary = stats(&[5.0, 1.0, 3.0]);

    assert_eq!(summary.get("p50").as_f64(), Some(3.0));
    assert_eq!(summary.get("p99").as_f64(), Some(5.0));
    assert_eq!(summary.get("min").as_f64(), Some(1.0));
    assert_eq!(stats(&[]).get("p50"), &Json::Null);
}

#[test]
fn consumer_fields_skip_the_event_name() {
    let frame = fields("frame seq=2 damage=1 rects=0,0,10,10 px=5,5:ffffff");

    assert_eq!(frame["seq"], "2");
    assert_eq!(frame["rects"], "0,0,10,10");
    assert!(!frame.contains_key("frame"));
}

fn private(root: &str) -> Vec<(String, String)> {
    let keys = [
        "XDG_RUNTIME_DIR",
        "PIPEWIRE_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_DIRS",
        "XDG_DATA_DIRS",
        "XDG_DESKTOP_PORTAL_DIR",
    ];
    let mut env: Vec<(String, String)> = keys
        .iter()
        .map(|key| ((*key).to_owned(), format!("{root}/{key}")))
        .collect();
    env.push((
        "DBUS_SESSION_BUS_ADDRESS".into(),
        format!("unix:path={root}/bus"),
    ));
    env.push((
        "DBUS_SYSTEM_BUS_ADDRESS".into(),
        format!("unix:path={root}/none,guid=1"),
    ));

    env
}

#[test]
fn spawn_check_keeps_every_path_inside_the_sandbox() {
    let root = Path::new("/nonexistent-share-real-root");
    let mut env = private("/nonexistent-share-real-root");
    assert_eq!(check(root, &env), Ok(()));

    env.push(("PIPEWIRE_REMOTE".into(), "pipewire-0".into()));
    assert!(check(root, &env).unwrap_err().contains("PIPEWIRE_REMOTE"));
    env.pop();

    env[0].1 = "/run/user/0".into();
    assert!(check(root, &env).unwrap_err().contains("XDG_RUNTIME_DIR"));
    assert_eq!(bus_path("unix:path=/a/bus,guid=x").as_deref(), Ok("/a/bus"));
}
