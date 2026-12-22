use super::*;

#[test]
fn output_past_the_limit_is_reported_as_a_failure_with_its_start() {
    let whole = command_within(&["printf", "abcd"], None, 4);
    assert_eq!((whole.returncode, whole.cut), (0, false));
    assert_eq!(whole.stdout, "abcd");

    let cut = command_within(&["printf", "abcde"], None, 4);
    assert_eq!((cut.returncode, cut.cut), (1, true));
    assert_eq!(cut.stdout, "abcd");
    assert_eq!(cut.stderr, "'printf' printed more than 0 MiB");

    // A tool that failed keeps its own words.
    let failed = command_within(
        &["sh", "-c", "printf abcde; printf no >&2; exit 7"],
        None,
        4,
    );
    assert_eq!((failed.returncode, failed.cut), (7, false));
    assert_eq!(failed.stderr, "no");
}
