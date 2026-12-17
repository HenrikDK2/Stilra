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
