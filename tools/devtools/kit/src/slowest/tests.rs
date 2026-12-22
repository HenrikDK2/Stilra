use super::*;

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

#[test]
fn defaults_and_flags() {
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
