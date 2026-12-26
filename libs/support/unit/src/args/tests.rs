use super::{Args, Ignored};

fn parse(line: &str) -> Args {
    Args::parse(line.split_whitespace().map(str::to_owned)).expect("parses")
}

#[test]
fn nextest_list_and_exact_run_lines_parse() {
    let list = parse("--list --format terse --ignored");
    assert!(list.list);
    assert!(list.ignored == Ignored::Only);

    let run = parse("a::tests::b --exact --nocapture --test-threads=1");
    assert!(run.output.nocapture);
    assert_eq!(run.threads, 1);
    assert!(run.selects("a::tests::b"));
    assert!(
        !run.selects("a::tests::bc"),
        "--exact matches the whole name"
    );
}

#[test]
fn filters_match_substrings_and_skip_wins() {
    let args = parse("render:: --skip pixels --include-ignored");
    assert!(args.ignored == Ignored::Include);
    assert!(args.selects("render::gpu::tests::retention"));
    assert!(!args.selects("render::gpu::tests::pixels::scene"));
    assert!(!args.selects("state::tests::commit"));
    assert!(
        parse("").selects("anything"),
        "no filter selects every test"
    );
}

#[test]
fn unknown_options_and_missing_values_fail() {
    assert!(Args::parse(["--bogus".to_owned()].into_iter()).is_err());
    assert!(Args::parse(["--skip".to_owned()].into_iter()).is_err());
}

#[test]
fn rejects_fake_success_flags() {
    for line in [
        "--exact=false",
        "--list=0",
        "--format json",
        "--bench",
        "--test-threads 0",
        "--logfile log",
        "--report-time",
        "--show-output",
        "--ignored --include-ignored",
        "--skip --exact",
    ] {
        assert!(
            Args::parse(line.split_whitespace().map(str::to_owned)).is_err(),
            "{line}"
        );
    }
}
