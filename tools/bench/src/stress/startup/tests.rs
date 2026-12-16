use super::*;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn options_default_to_every_app_and_reject_bad_input() {
    let options = parse(&args(&["bin", "--startup"])).unwrap();

    assert_eq!(
        (options.runs, options.cold_runs, options.apps.len()),
        (5, 3, APPS.len())
    );

    let picked = parse(&args(&[
        "bin",
        "--apps",
        "files,panel",
        "--base",
        "old",
        "--runs",
        "7",
    ]))
    .unwrap();

    assert_eq!(
        picked.apps.iter().map(|app| app.name).collect::<Vec<_>>(),
        ["files", "panel"]
    );
    assert_eq!((picked.runs, picked.base), (7, Some("old".into())));
    assert!(parse(&args(&["bin", "--apps", "nope"])).is_err());
    assert!(parse(&args(&["bin", "--runs", "0"])).is_err());
    assert!(parse(&args(&[])).is_err());
}

#[test]
fn lanes_alternate_order_each_round() {
    assert_eq!(order(2, 0), [0, 1]);
    assert_eq!(order(2, 1), [1, 0]);
    assert_eq!(order(1, 1), [0]);
}

#[test]
fn every_app_role_is_a_scene_role() {
    for app in APPS {
        assert!(
            crate::stress::scene::ROLES.contains(&app.role),
            "{}",
            app.name
        );
    }
}

#[test]
fn comparison_names_a_real_change_only() {
    let fast = [100.0, 101.0, 99.0, 100.5, 100.2];
    let slow = [120.0, 121.0, 119.0, 120.5, 120.2];
    let json = report::json(
        &["head"],
        &[(
            "files",
            vec![Samples {
                cold: vec![],
                warm: vec![],
            }],
        )],
    );

    assert!(json.contains("\"app\":\"files\""));
    assert!(report::compare_for_test(&fast, &slow).contains("faster"));
    assert!(report::compare_for_test(&fast, &fast).contains("no change"));
}

#[test]
fn breakdown_lists_phases_with_shares() {
    let run = |config: f64| sample::Run {
        phases: vec![
            phase::Phase {
                name: "config".into(),
                wall_ms: config,
                cpu_ms: 1.0,
                mega: None,
            },
            phase::Phase {
                name: phase::GAP.into(),
                wall_ms: 30.0 - config,
                cpu_ms: 2.0,
                mega: None,
            },
        ],
        ..sample::Run::default()
    };
    let lines = breakdown::lines_for_test(vec![run(10.0), run(10.0), run(10.0)]).join("\n");

    assert!(
        lines.contains("config") && lines.contains("33.3%"),
        "{lines}"
    );
    assert!(lines.find("config") < lines.find(phase::GAP), "{lines}");
}
