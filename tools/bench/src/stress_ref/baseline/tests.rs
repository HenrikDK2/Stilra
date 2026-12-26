use super::*;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn rows(cpu: f64) -> Rows {
    let mut rows = Rows::new();
    let metrics = rows.entry(("wm".into(), "all".into())).or_default();
    metrics.insert("cpu_s", cpu);
    metrics.insert("lag_p95_ms", 1.5);
    rows
}

fn stored() -> Stored {
    Stored {
        args: vec!["--rounds".into(), "1".into()],
        profile: "release".into(),
        runs: vec![rows(2.0), rows(2.5)],
        host: "test-machine".into(),
        shape: Json::parse(r#"{"mix":[16,0,1,2,2,1]}"#).unwrap(),
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("baseline-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn only_a_full_commit_id_keys_a_directory() {
    let root = Path::new("/repo");
    assert_eq!(
        directory(root, SHA),
        Some(PathBuf::from(format!(
            "/repo/.target/stress-baseline/{SHA}"
        )))
    );
    for bad in [
        "",
        "main",
        "0123456",
        "../../etc",
        &SHA.to_uppercase(),
        &format!("{SHA}/x"),
    ] {
        assert_eq!(directory(root, bad), None, "{bad}");
    }
    let other = SHA.replace('0', "1");
    assert_ne!(directory(root, SHA), directory(root, &other));
}

#[test]
fn stored_metrics_round_trip_and_drop_unknown_names() {
    let text = encode(SHA, &stored());
    let back = decode(SHA, &text).unwrap();
    assert_eq!(back.args, stored().args);
    assert_eq!(back.runs, stored().runs);
    let newer = text.replace("lag_p95_ms", "future_metric");
    let dropped = decode(SHA, &newer).unwrap();
    assert!(!dropped.runs[0][&("wm".into(), "all".into())].contains_key("future_metric"));
}

#[test]
fn a_baseline_is_reused_only_when_complete_and_for_its_own_commit() {
    let root = scratch("reuse");
    assert!(load(&root, SHA).is_none(), "nothing stored yet");
    let path = store(&root, SHA, &stored()).unwrap();
    assert!(path.ends_with(format!("{SHA}/metrics.json")));
    assert!(load(&root, SHA).is_some());
    let other = SHA.replace('0', "1");
    assert!(
        load(&root, &other).is_none(),
        "another SHA is another entry"
    );
    // A copy under the wrong commit, a torn write and a single run are all refused.
    let wrong = directory(&root, &other).unwrap();
    fs::create_dir_all(&wrong).unwrap();
    fs::copy(&path, wrong.join("metrics.json")).unwrap();
    assert!(load(&root, &other).is_none());
    fs::write(&path, "{\"schema\":1,").unwrap();
    assert!(load(&root, SHA).is_none());
    let one = Stored {
        runs: vec![rows(1.0)],
        ..stored()
    };
    assert!(store(&root, SHA, &one).is_err());
    assert!(load(&root, SHA).is_none());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn the_head_must_repeat_the_baseline_workload() {
    let base = stored();
    assert!(check_same(&base, &base.args, "release", &base.host).is_ok());
    assert!(check_same(&base, &[], "release", &base.host).is_err());
    assert!(check_same(&base, &base.args, "bench-fast", &base.host).is_err());
}

#[test]
fn empty_samples_foreign_hosts_and_changed_fitted_shapes_are_rejected() {
    let base = stored();
    let empty = Stored {
        runs: vec![Rows::new(), Rows::new()],
        ..stored()
    };
    assert!(decode(SHA, &encode(SHA, &empty)).is_none());
    assert!(check_same(&base, &base.args, &base.profile, "different-host").is_err());
    let fitted = Json::parse(r#"{"mix":[40,0,2,3,3,1]}"#).unwrap();
    assert!(check_shape(&base.shape, &fitted).is_err());
    assert!(check_shape(&base.shape, &base.shape).is_ok());
}
