use super::*;

#[test]
fn package_spellings_parse() {
    let args = strings(&[
        "-p",
        "wm",
        "-pfiles",
        "--package=panel",
        "--changed",
        "filter",
        "--",
        "x",
    ]);
    let (names, changed, rest) = parse(&args);

    assert_eq!(names, ["wm", "files", "panel"]);
    assert!(changed);
    assert_eq!(rest, ["filter", "--", "x"]);
}

#[test]
fn feature_package_is_added_and_filtered() {
    let command = nextest_command(&strings(&["wm"]), &[], &[], "2", &[]);
    let text = command.join(" ");

    assert!(
        text.contains("-p wm -p stilra-sys -E not package(stilra-sys)"),
        "{text}"
    );
    assert!(
        nextest_command(&[], &[], &[], "2", &[])
            .join(" ")
            .contains("--workspace")
    );
}

#[test]
fn building_only_leaves_out_the_options_of_a_run() {
    let has_run_options = |filters: &[String]| {
        nextest_command(&[], filters, &[], "2", &[])
            .iter()
            .any(|argument| argument == "--no-fail-fast" || argument == "--test-threads")
    };

    assert!(has_run_options(&[]));
    assert!(!has_run_options(&strings(&["--no-run"])));
}

#[test]
fn the_separator_protects_test_arguments() {
    let args = strings(&["-p", "a", "--", "--exact", "--changed", "-pb"]);
    let (names, changed, rest) = parse(&args);
    assert_eq!(names, ["a"]);
    assert!(!changed);
    assert_eq!(rest, ["--", "--exact", "--changed", "-pb"]);
}

#[test]
fn explicit_filtersets_never_undo_feature_or_cache_exclusions() {
    let extra = strings(&["-E", "test(=pick)", "--filterset=test(=other)"]);
    let selected = strings(&["lens"]);
    let listed = list_command(&selected, &extra, &[]).join(" ");
    let run = nextest_command(&selected, &extra, &[], "2", &["lens::third"]).join(" ");
    for line in [&listed, &run] {
        assert_eq!(line.matches(" -E ").count(), 1);
        assert!(line.contains("not package(stilra-sys) & "));
        assert!(line.ends_with("((test(=pick)) | (test(=other)))"));
    }

    assert!(run.contains("not (binary_id(=lens::third)) & "));
}

#[test]
fn priority_and_profile_leave_an_empty_owner_phase_nonfatal() {
    let order = strings(&[
        "--tool-config-file",
        "stilra:/tmp/order.toml",
        "--profile",
        "default",
    ]);
    let owner = strings(&["lens"]);
    let run = |filters: &[String], tail: &[String]| {
        nextest_command(&owner, filters, tail, "2", &[]).join(" ")
    };
    assert!(run(&order, &[]).contains("--no-tests pass"));
    assert!(run(&strings(&["missing"]), &[]).contains("--no-tests fail"));
    assert!(run(&order, &strings(&["--", "--exact", "pick"])).contains("--no-tests fail"));
    assert!(run(&strings(&["-Etest(=pick)"]), &[]).contains("--no-tests fail"));
    assert!(run(&strings(&["--test=pick"]), &[]).contains("--no-tests fail"));
}
