use super::exec::*;
use super::scope::*;
use super::{Args, parse};
use crate::common::testing::TempDir;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn paths(list: &[&str]) -> Vec<String> {
    names(list)
}

#[test]
fn bisect_finds_single_culprit_in_log_n_runs() {
    let all: Vec<String> = (0..16).map(|i| format!("s{i}")).collect();
    let mut runs = 0;
    let found = bisect(
        &mut |subset| {
            runs += 1;
            subset.contains(&"s11".to_owned())
        },
        &all,
    );

    assert_eq!(found, ["s11"]);
    assert!(runs <= 8);
}

#[test]
fn bisect_interaction_returns_the_whole_set() {
    let mut fails = |s: &[String]| s.contains(&"a".into()) && s.contains(&"d".into());

    assert_eq!(
        bisect(&mut fails, &names(&["a", "b", "c", "d"])),
        ["a", "b", "c", "d"]
    );
}

#[test]
fn touched_names_come_from_grep_output() {
    assert_eq!(
        names_in("opt!(\"a\"\nopt_pick!(\"b\"\nopt!(\"a\"\n"),
        ["a", "b"]
    );
    assert!(touched_switches(&paths(&["notes.txt"])).unwrap().is_empty());
}

#[test]
fn pixels_ignore_journeys_docs_and_tools() {
    assert!(!pixels_applicable(&paths(&[
        "packages/stilra-wm/portal/tests/journey_portal_cast_stream.rs"
    ])));
    assert!(!pixels_applicable(&paths(&["README.md"])));
    assert!(pixels_applicable(&paths(&[
        "packages/stilra-wm/kms-timing/src/timing.rs"
    ])));
    assert!(pixels_applicable(&paths(&[
        "README.md",
        "packages/stilra-wm/kms-timing/src/timing.rs"
    ])));
    assert!(!pixels_applicable(&[]));
}

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[test]
fn pixel_env_derives_driver_from_cloud_env() {
    let got = pixel_env(
        &env(&[("VK_ADD_DRIVER_FILES", "/x/other.json:/x/lvp_icd.json")]),
        &[],
    );

    assert_eq!(got["VK_DRIVER_FILES"], "/x/lvp_icd.json");
    assert_eq!(got["VK_LOADER_LAYERS_DISABLE"], "*");
}

#[test]
fn pixel_env_keeps_explicit_driver() {
    let got = pixel_env(
        &env(&[
            ("VK_DRIVER_FILES", "/y.json"),
            ("VK_ADD_DRIVER_FILES", "/x/lvp_icd.json"),
        ]),
        &[],
    );

    assert_eq!(got["VK_DRIVER_FILES"], "/y.json");
}

#[test]
fn pixel_env_falls_back_to_cloud_image_icd() {
    let tmp = TempDir::new("opt-verify-icd");
    let icd = tmp.write("lvp_icd.json", "{}");
    let icd = icd.to_string_lossy().into_owned();

    assert_eq!(
        pixel_env(&env(&[]), &[icd.as_str()])["VK_DRIVER_FILES"],
        icd
    );
}

#[test]
fn changed_paths_union_branch_worktree_and_untracked() {
    let git = |args: &[&str]| -> Result<Vec<String>, String> {
        Ok(match args {
            [
                "diff",
                "--no-renames",
                "--name-only",
                "-z",
                "origin/dev...HEAD",
            ] => names(&["a.rs"]),
            ["diff", "--no-renames", "--name-only", "-z", "HEAD"] => names(&["b.rs", "a.rs"]),
            ["ls-files", "-z", "--others", "--exclude-standard"] => names(&["c.py"]),
            other => panic!("{other:?}"),
        })
    };

    assert_eq!(changed_paths_with(&git).unwrap(), ["a.rs", "b.rs", "c.py"]);
}

#[test]
fn gate_without_pick_is_side_effect_only() {
    let grep = "opt!(\"madvise-a\")\nopt_pick!(\"blend\")\nopt!(\"blend\")\nopt!(\"other\")\n";

    assert_eq!(
        gate_only_in(grep, &names(&["madvise-a", "blend", "other", "absent"])),
        ["madvise-a", "other"]
    );
}

#[test]
fn profile_hits_sum_sites_per_switch() {
    let tmp = TempDir::new("opt-verify-profile");
    let file = tmp.write(
        "profiler.json",
        r#"{"opt_switches": [{"name": "a", "hits": 3, "startup": 9}, {"name": "a", "hits": 4}, {"name": "b", "hits": 0}]}"#,
    );
    let hits = profile_hits(file.to_str().unwrap()).unwrap();

    assert_eq!((hits["a"], hits["b"]), (7, 0));
}

fn fake(outcome: fn(&[String]) -> bool) -> impl FnMut(&[String]) -> (bool, String) {
    move |on| (outcome(on), "log".to_owned())
}

#[test]
fn check_classifies_pass_pre_existing_and_culprit() {
    assert_eq!(check(&mut fake(|_| true), &names(&["a"])).status, "PASS");
    assert_eq!(
        check(&mut fake(|_| false), &names(&["a"])).status,
        "PRE-EXISTING"
    );
    let got = check(
        &mut fake(|n| !n.contains(&"s3".to_owned())),
        &names(&["s0", "s1", "s2", "s3"]),
    );

    assert_eq!(
        (got.status, got.culprit, got.all_off),
        ("FAIL", names(&["s3"]), Some(true))
    );
}

#[test]
fn verdict_reports_fail_warn_needs_measurement_and_pass() {
    let fail = names(&["just t (culprit s1), log /l"]);

    assert_eq!(
        verdict(&fail, &[], &[]),
        (
            1,
            "opt-verify verdict: FAIL, just t (culprit s1), log /l".into()
        )
    );
    assert!(
        verdict(&[], &[], &names(&["madvise-a"]))
            .1
            .contains("NEEDS MEASUREMENT, madvise-a")
    );
    assert_eq!(
        verdict(&[], &names(&["1 pre-existing"]), &[]),
        (0, "opt-verify verdict: WARN, exit 0; 1 pre-existing".into())
    );
    assert_eq!(
        verdict(&[], &[], &[]),
        (0, "opt-verify verdict: PASS".into())
    );
}

#[test]
fn parse_reads_switches_flags_and_paths() {
    let got = parse(&names(&[
        "--switches=a,b",
        "--no-pixels",
        "--profile",
        "p.json",
        "x.rs",
    ]))
    .unwrap();

    assert_eq!(
        got,
        Args {
            switches: Some("a,b".into()),
            no_pixels: true,
            profile: Some("p.json".into()),
            paths: names(&["x.rs"]),
            ..Args::default()
        }
    );
    assert!(parse(&names(&["--bogus"])).is_err());
}
