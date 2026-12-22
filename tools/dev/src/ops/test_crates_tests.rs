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
    let command = nextest_command(&strings(&["wm"]), &[], &[], &[], "2", &[]);
    let text = command.join(" ");

    assert!(
        text.contains("-p wm -p stilra-sys -E not package(stilra-sys)"),
        "{text}"
    );
    assert!(
        nextest_command(&[], &[], &[], &[], "2", &[])
            .join(" ")
            .contains("--workspace")
    );
}

#[test]
fn building_only_leaves_out_the_options_of_a_run() {
    let has_run_options = |filters: &[String]| {
        nextest_command(&[], filters, &[], &[], "2", &[])
            .iter()
            .any(|argument| argument == "--no-fail-fast" || argument == "--test-threads")
    };

    assert!(has_run_options(&[]));
    assert!(!has_run_options(&strings(&["--no-run"])));
}
