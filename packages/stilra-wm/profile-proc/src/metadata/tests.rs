#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;

#[test]
fn fields_follow_the_python_regex() {
    let fields = parse_fields(concat!(
        r#"t=1 pid=7 level=info component=wm category=startup "#,
        r#"version=Some("0.1 \"x\"") commit="abc" a=Some(b) n= x"#,
    ));
    assert_eq!(fields.get("version"), Some(&Value::from("0.1 \"x\"")));
    assert_eq!(fields.get("commit"), Some(&Value::from("abc")));
    assert_eq!(fields.get("a"), Some(&Value::from("Some(b)")));
    assert_eq!(fields.get("pid"), Some(&Value::from("7")));
    assert!(!fields.contains_key("n"));
    assert!(
        log_name("wm.log") && log_name("wm.log.2") && !log_name("wm.log.3") && !log_name(".log")
    );
}

#[test]
fn builds_from_logs() {
    let directory =
        std::env::temp_dir().join(format!("stilra-profile-metadata-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("wm.log"),
        "2026 x pid=10 info component=wm category=startup version=\"1.2\" \
             commit=\"deadbeef\" msg=starting\n\
             2026 x pid=10 info component=wm category=renderer renderer=vulkan \
             device=\"AMD\" msg=ready\n\
             2026 x pid=11 info component=panel category=startup version=\"1.2\" msg=starting\n",
    )
    .unwrap();
    let pids = Identities::fixture();
    let found = build_metadata_in(&directory, &pids);
    assert_eq!(
        json::dumps(&found, json::Style::Spaced),
        concat!(
            r#"{"builds": [{"pid": 10, "component": "wm", "version": "1.2", "#,
            r#""git_rev": "deadbeef"}], "version": "1.2", "git_rev": "deadbeef", "#,
            r#""renderer": "vulkan", "gpu": "AMD"}"#
        )
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn rotated_wm_diagnostics_do_not_leak_into_a_new_instance() {
    let root = std::env::temp_dir().join(format!("stilra-profile-reuse-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("wm.log.1"),concat!(
   "wall=100 mono_ns=1 pid=10 level=Info component=wm category=startup version=old msg=starting\n",
   "wall=101 mono_ns=2 pid=10 level=Info component=wm category=renderer renderer=vulkan device=old msg=ready\n",
   "wall=102 mono_ns=3 pid=10 level=Info component=wm category=config path=/missing/stale msg=compositor configuration source\n"
 )).unwrap();
    std::fs::write(root.join("wm.log"),"wall=300 mono_ns=4 pid=10 level=Info component=wm category=startup version=current msg=starting\n").unwrap();
    let pids = Identities::fixture();
    let found = build_metadata_in(&root, &pids);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(found["version"].as_str(), Some("current"));
    assert_eq!(found["renderer"], Value::Null);
    assert_eq!(found["config"], Value::Null);
}

#[test]
fn current_hash_has_explicit_origin_and_clears_on_missing_file() {
    let root = stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".metadata-")
        .unwrap();
    let config = root.path().join("config");
    std::fs::write(&config, "new").unwrap();
    let row = |path: &Path| {
        format!(
            "2026 x pid=10 info component=wm category=config path=\"{}\" msg=compositor configuration source\n",
            path.display()
        )
    };
    let log = root.path().join("wm.log");
    std::fs::write(&log, row(&config)).unwrap();
    let found = build_metadata_in(root.path(), &Identities::fixture());
    assert_eq!(found["config_sha256_source"].s(), "file_at_collection");
    std::fs::write(log, row(&config) + &row(&root.path().join("missing"))).unwrap();
    assert!(build_metadata_in(root.path(), &Identities::fixture())["config_sha256"].is_null());
}
