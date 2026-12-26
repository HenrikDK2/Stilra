use super::*;

fn times(entries: &[(&str, f64)]) -> BTreeMap<String, f64> {
    entries
        .iter()
        .map(|(n, s)| ((*n).to_string(), *s))
        .collect()
}

/// Twelve journeys of one second, each `pace` times slower in this run.
fn run(pace: f64) -> (BTreeMap<String, f64>, BTreeMap<String, f64>) {
    let recorded: BTreeMap<_, _> = (0..12)
        .map(|n| (format!("p::journeys j{n}"), 1.0))
        .collect();
    let ran = recorded.keys().map(|n| (n.clone(), pace)).collect();
    (ran, recorded)
}

#[test]
fn a_slower_journey_fails_and_the_rest_pass() {
    let (mut ran, recorded) = run(1.0);
    assert!(compare(&ran, &recorded).passed());
    ran.insert("p::journeys j3".into(), RATIO + MARGIN + 0.01);
    let verdict = compare(&ran, &recorded);
    assert_eq!(verdict.slower.len(), 1);
    assert!(!verdict.passed());
    assert!(show(&verdict, 12).contains("p::journeys j3 (at most 1.400 s)"));
}

#[test]
fn a_slower_machine_passes_with_a_warning() {
    let (mut ran, recorded) = run(2.0);
    let verdict = compare(&ran, &recorded);
    assert!(verdict.passed());
    assert!(show(&verdict, 12).contains("WARNING: the journeys as a whole take 2.00x"));
    ran.insert("p::journeys j3".into(), 2.0 * RATIO + MARGIN + 0.01);
    assert!(!compare(&ran, &recorded).passed());
    let (ran, recorded) = run(1.0);
    assert!(!show(&compare(&ran, &recorded), 12).contains("WARNING"));
}

#[test]
fn only_a_journey_that_is_slower_twice_fails() {
    let (mut ran, recorded) = run(1.0);
    ran.insert("p::journeys j3".into(), 5.0);
    ran.insert("p::journeys j4".into(), 2.0);
    ran.insert("p::journeys j5".into(), 2.0);
    let (mut again, _) = run(1.2);
    again.insert("p::journeys j4".into(), 1.2 * RATIO + MARGIN + 0.01);
    again.insert("p::journeys j6".into(), 5.0);
    again.remove("p::journeys j5");
    let mut verdict = compare(&ran, &recorded);
    verdict.confirm(&again, &recorded);
    let names: Vec<_> = verdict.slower.iter().map(|(n, ..)| n.as_str()).collect();
    assert_eq!(names, ["p::journeys j4", "p::journeys j5"]);
    assert!(!verdict.passed());
    let text = show(&verdict, 12);
    assert!(text.contains("2 clearly slower, 1 slower once, 0 without"));
    assert!(text.contains("slower once: 5.000 s, then 1.200 s  p::journeys j3"));
    assert!(!text.contains("j6"));
}

#[test]
fn a_few_journeys_say_nothing_about_the_machine() {
    let recorded = times(&[("p::journeys a", 1.0), ("p::journeys b", 1.0)]);
    let ran = times(&[("p::journeys a", 2.0), ("p::journeys b", 2.0)]);
    let verdict = compare(&ran, &recorded);
    assert!((verdict.pace - 1.0).abs() < f64::EPSILON);
    assert_eq!(verdict.slower.len(), 2);
}

#[test]
fn a_journey_without_a_time_fails_and_says_how_to_record_it() {
    let verdict = compare(&times(&[("p::journeys m::new", 0.1)]), &BTreeMap::new());
    assert!(!verdict.passed());
    assert!(show(&verdict, 1).contains("just slowest --record m::new"));
}

#[test]
fn the_file_reads_back_and_bad_lines_are_errors() {
    let written = times(&[("p::journeys m::a", 0.005), ("q::journey_x b", 12.25)]);
    assert_eq!(parse(&format(&written)), Ok(written));
    for bad in [
        "fast p::journeys a",
        "0.0 p::journeys a",
        "1.0",
        "1 a b\n2 a b",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn recording_one_changes_only_that_one_at_the_pace_of_the_rest() {
    let (mut ran, mut recorded) = run(2.0);
    recorded.insert("p::journeys gone".into(), 3.0);
    ran.insert("p::journeys j3".into(), 6.0);
    let after = update(&recorded, &ran, "j3").unwrap();
    assert_eq!(after["p::journeys j3"], 3.0);
    assert_eq!(
        (after["p::journeys j4"], after["p::journeys gone"]),
        (1.0, 3.0)
    );
    assert!(changes(&recorded, &after).contains("1.000 -> 3.000 s (+200%)  p::journeys j3"));
    assert!(update(&recorded, &ran, "absent").is_err());
    let all = update(&recorded, &ran, "all").unwrap();
    assert!(changes(&recorded, &all).contains("gone: p::journeys gone"));
}

#[test]
fn a_journey_is_known_by_its_target_not_its_name() {
    let dir = std::env::temp_dir().join(format!("kit-journeys-{}", std::process::id()));
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .output();
        assert!(out.unwrap().status.success(), "{args:?}");
    };
    for (package, harness) in [
        ("with", "stilra-journey.workspace = true\n"),
        ("without", ""),
    ] {
        let root = dir.join("packages").join(package);
        std::fs::create_dir_all(root.join("tests/journeys_b")).unwrap();
        let manifest = format!("[package]\nname = \"{package}\"\n[dev-dependencies]\n{harness}");
        std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
        for file in [
            "journeys.rs",
            "journey_a.rs",
            "journeys_b/main.rs",
            "journeyish.rs",
            "unit.rs",
        ] {
            std::fs::write(root.join("tests").join(file), "").unwrap();
        }
    }
    git(&["init", "--quiet"]);
    git(&["add", "."]);
    let found = targets(&dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let expected = ["with::journey_a", "with::journeys", "with::journeys_b"];
    assert_eq!(found, expected.map(str::to_string).into());
}

#[test]
fn every_test_is_in_exactly_one_of_the_two_pairs() {
    let targets = ["p::journeys".to_string(), "q::journey_x".to_string()].into();
    let (only, rest) = filters(&targets);
    assert_eq!(
        only.as_deref(),
        Some("binary_id(=p::journeys) | binary_id(=q::journey_x)")
    );
    assert_eq!(rest, only.map(|only| format!("not ({only})")));
    assert_eq!(filters(&BTreeSet::new()), (None, None));
}
