use super::*;

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

#[test]
fn defaults_and_flags() {
    assert_eq!(
        options(&words("--record missing"))
            .unwrap()
            .record
            .as_deref(),
        Some("missing")
    );
    assert_eq!(
        options(&[]),
        Ok(Options {
            base: None,
            min: 0.8,
            record: None
        })
    );
    assert_eq!(
        options(&words("--min 0.5 --base dev")),
        Ok(Options {
            base: Some("dev".into()),
            min: 0.5,
            record: None
        })
    );
}

#[test]
fn bad_flags_are_errors() {
    assert!(options(&words("--min")).is_err());
    assert!(options(&words("--min fast")).is_err());
    assert!(options(&words("--fast 1")).is_err());
}

#[test]
fn tests_run_in_the_sandbox_with_timed_lines() {
    let command = sandboxed(Path::new("/w"), TWICE, &["1", "2"], &["cargo".into()]);
    assert_eq!(command.get_program(), "/w/tools/scripts/dev/sandbox");
    let args: Vec<_> = command.get_args().filter_map(|a| a.to_str()).collect();
    assert_eq!(args[..2], ["env", "NEXTEST_STATUS_LEVEL=pass"]);
    assert_eq!(args[5..10], [TWICE, "sh", "1", "2", "cargo"]);
}

#[test]
fn twice_runs_both_and_reports_each_code() {
    let dir = std::env::temp_dir().join(format!("kit-twice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Each run waits for the other's file, so they must overlap; the later one fails.
    let script = r#"n=0; mkdir a 2>/dev/null || { mkdir b; n=3; }
i=0; until [ -d a ] && [ -d b ]; do i=$((i + 1)); [ $i -lt 500 ] || exit 9; sleep 0.01; done
echo "ran $1"; exit $n"#;
    let out = Command::new("sh")
        .current_dir(&dir)
        .args([
            "-c", TWICE, "sh", "1.log", "2.log", "sh", "-c", script, "x", "y",
        ])
        .output()
        .unwrap();
    let mut found = codes(&String::from_utf8_lossy(&out.stdout)).unwrap();
    found.sort_unstable();
    let logs = ["1.log", "2.log"].map(|l| std::fs::read_to_string(dir.join(l)).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found, [0, 3]);
    assert_eq!(logs, ["ran y\n", "ran y\n"]);
}

#[test]
fn both_runs_can_be_interrupted() {
    let out = Command::new("sh")
        .args(["-c", TWICE, "sh", "/dev/null", "/dev/null"])
        .args(["sh", "-c", "kill -INT $$; exit 7"])
        .output()
        .unwrap();
    assert_eq!(
        codes(&String::from_utf8_lossy(&out.stdout)),
        Some([130, 130])
    );
}

#[test]
fn a_sandbox_that_prints_no_codes_is_not_a_pass() {
    assert_eq!(codes("warning\n0 100\n"), Some([0, 100]));
    assert_eq!(codes("sandbox: no bwrap\n"), None);
    assert_eq!(codes(""), None);
}

#[test]
fn separate_invocations_get_private_logs_and_missing_cases_fail_validation() {
    let dir = std::env::temp_dir().join(format!("kit-log-dirs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| log_dir(&dir).unwrap());
        let b = scope.spawn(|| log_dir(&dir).unwrap());
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_ne!(a, b);
    assert!(dir.join(a).is_dir() && dir.join(b).is_dir());
    let expected = ["first".into(), "second".into()];
    assert!(same_cases(expected.iter(), expected[..1].iter(), "record").is_err());
    assert!(same_cases(expected.iter(), expected.iter(), "record").is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn recording_retains_the_existing_baseline_if_a_timing_is_missing() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("kit-record-{}", std::process::id()));
    let sandbox = dir.join("tools/scripts/dev/sandbox");
    fs::create_dir_all(sandbox.parent().unwrap()).unwrap();
    fs::write(
        &sandbox,
        r#"#!/bin/sh
set -eu
case "$*" in
    *" nextest list "*)
        printf '%s\n' '{"rust-suites":{"pkg::journeys":{"status":"listed","testcases":{"first":{"ignored":false,"filter-match":{"status":"matches"}},"second":{"ignored":false,"filter-match":{"status":"matches"}}}}}}'
        ;;
    *" --no-run "*) ;;
    *)
        one=$8 two=$9
        printf 'PASS [0.200s] pkg::journeys first\n' >"$one"
        cp "$one" "$two"
        printf 'PASS [0.300s] pkg::journeys second\n' >>"$one"
        if [ ! -e incomplete ]; then
            printf 'PASS [0.300s] pkg::journeys second\n' >>"$two"
        fi
        for log in "$one" "$two"; do
            printf 'Summary [0.300s] 2 tests run: 2 passed\n' >>"$log"
        done
        printf '0 0\n'
        ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&sandbox, fs::Permissions::from_mode(0o700)).unwrap();
    let baseline = dir.join(journeys::FILE);
    fs::create_dir_all(baseline.parent().unwrap()).unwrap();
    let prior = " 0.123 pkg::journeys first\n 0.234 pkg::journeys second\n";
    fs::write(&baseline, prior).unwrap();

    let incomplete = dir.join("incomplete");
    fs::write(&incomplete, "").unwrap();
    let record = |which| {
        record::record(
            &dir,
            &log_dir(&dir).unwrap(),
            BTreeSet::from(["pkg::journeys".into()]),
            which,
            &mut String::new(),
        )
    };

    for which in ["all", "missing"] {
        let error = record(which).unwrap_err();
        assert!(error.contains("recorded 1 timings"), "{error}");
    }

    assert_eq!(fs::read_to_string(&baseline).unwrap(), prior);
    fs::remove_file(incomplete).unwrap();
    fs::write(&baseline, " 0.123 pkg::journeys first\n").unwrap();
    assert_eq!(record("missing"), Ok(0));
    let recorded = journeys::read(&dir).unwrap();
    assert_eq!(recorded["pkg::journeys first"], 0.123);
    assert_eq!(recorded["pkg::journeys second"], 0.3);
    assert_eq!(record("all"), Ok(0));
    assert_eq!(
        journeys::read(&dir)
            .unwrap()
            .values()
            .copied()
            .collect::<Vec<_>>(),
        [0.2, 0.3]
    );
    fs::remove_dir_all(dir).unwrap();
}
