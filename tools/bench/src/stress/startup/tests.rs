use super::*;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn all_failed_launches_produce_an_error_instead_of_a_successful_empty_report() {
    let bin = Scratch::new("startup-missing-wm").unwrap();
    let error = body(&args(&[
        bin.path().to_str().unwrap(),
        "--startup",
        "--apps",
        "files",
        "--runs",
        "1",
        "--json",
    ]))
    .unwrap_err();
    assert!(error.starts_with("files:"), "{error}");
    assert!(error.contains("stilra-wm"), "{error}");
}

#[test]
fn options_default_to_every_app_and_reject_bad_input() {
    let options = parse(&args(&["bin", "--startup"])).unwrap();

    assert_eq!(
        (options.runs, options.cold_runs, options.apps.len()),
        (5, 0, APPS.len())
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
                cpu_ms: Some(1.0),
                mega: None,
            },
            phase::Phase {
                name: phase::GAP.into(),
                wall_ms: 30.0 - config,
                cpu_ms: Some(2.0),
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

#[test]
fn startup_json_keeps_client_and_compositor_cpu_at_their_sample_indices() {
    let warm = vec![
        sample::Run {
            wm_cpu_ms: Some(3.0),
            ..sample::Run::default()
        },
        sample::Run {
            cpu_ms: Some(0.0),
            ..sample::Run::default()
        },
    ];
    let text = report::json(
        &["head"],
        &[("panel", vec![Samples { cold: vec![], warm }])],
    );
    let parsed = crate::common::json::Json::parse(&text).unwrap();
    let row = &parsed.items()[0];
    assert_eq!(
        row.get("warm_cpu_ms").items()[0],
        crate::common::json::Json::Null
    );
    assert_eq!(row.get("warm_cpu_ms").items()[1].as_f64(), Some(0.0));
    assert_eq!(row.get("warm_wm_cpu_ms").items()[0].as_f64(), Some(3.0));
}

#[test]
fn startup_coverage_distinguishes_partial_marks_from_measured_zero() {
    let scratch = Scratch::new("bench-startup-coverage").unwrap();
    let path = scratch.path().join("marks");
    assert!(phase::marks(&path).is_err());
    for text in [
        "",
        "main 1 0 0",
        "main 1 0 bogus\n",
        "main 1 0 - trailing\n",
    ] {
        std::fs::write(&path, text).unwrap();
        assert!(phase::marks(&path).is_err(), "{text:?}");
    }

    let run = |text| {
        std::fs::write(&path, text).unwrap();
        let marks = phase::marks(&path).unwrap();
        Run {
            phases: phase::split(0, 5, Some(0), &marks),
            ..Run::default()
        }
    };
    let complete = run("main 1 0 0\nconfig 2 0 -\nmain 3 0 0\nfirst-commit 4 0 0\n");
    assert_eq!(complete.phases.len(), 4);
    assert_eq!(complete.phases[1].cpu_ms, Some(0.0));
    assert_eq!(complete.phases[2].mega, None);
    let partial = run("config 2 0 -\nfirst-commit 4 0 0\n");
    let truncated = run("main 1 0 0\nconfig 2 0 -\n");
    let omitted = run("main 1 0 0\nfirst-commit 4 0 0\n");
    assert!(breakdown::covered(&complete));
    assert!(!breakdown::covered(&partial));
    assert!(!breakdown::covered(&truncated));

    let samples = |runs| Samples {
        cold: Vec::new(),
        warm: runs,
    };
    let output = report::json(
        &["head"],
        &[(
            "files",
            vec![samples(vec![
                complete.clone(),
                partial.clone(),
                Run::default(),
            ])],
        )],
    );
    assert!(
        output.contains(r#""warm_phase_coverage":[true,false,null]"#),
        "{output}"
    );
    let comparable = [
        samples(vec![complete.clone()]),
        samples(vec![complete.clone()]),
    ];
    let compared = breakdown::lines(&["head", "base"], "files", &comparable);
    assert!(compared.iter().any(|line| line.contains(" -> ")));

    for bad in [partial, truncated, omitted] {
        let lanes = [
            samples(vec![complete.clone(), bad]),
            samples(vec![complete.clone()]),
        ];
        let rendered = breakdown::lines(&["head", "base"], "files", &lanes).join("\n");
        assert!(
            rendered.contains("phase comparison unavailable"),
            "{rendered}"
        );
        assert!(!rendered.contains(" -> "), "{rendered}");
    }
}
