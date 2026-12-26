use super::*;

#[test]
fn nextest_receives_only_the_affected_packages_and_the_unit_filter() {
    let names = BTreeSet::from(["stilra-json".into(), "stilra-wm".into()]);
    let command = nextest(&names);
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "nextest",
            "run",
            "--locked",
            "--no-tests=pass",
            "-E",
            UNIT_FILTER,
            "-p",
            "stilra-json",
            "-p",
            "stilra-wm",
        ]
    );
}
