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
    let command = nextest_command("dev", &strings(&["wm"]), &[], &[], "2", &[]);
    let text = command.join(" ");

    assert!(
        text.contains("-p wm -p stilra-sys -E not package(stilra-sys)"),
        "{text}"
    );
    assert!(
        nextest_command("dev", &[], &[], &[], "2", &[])
            .join(" ")
            .contains("--workspace")
    );
}

#[test]
fn building_only_leaves_out_the_options_of_a_run() {
    let has_run_options = |filters: &[String]| {
        nextest_command("dev", &[], filters, &[], "2", &[])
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
    let listed = list_command("dev", &selected, &extra, &[]).join(" ");
    let run = nextest_command("dev", &selected, &extra, &[], "2", &["lens::third"]).join(" ");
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
        nextest_command("dev", &owner, filters, tail, "2", &[]).join(" ")
    };
    assert!(run(&order, &[]).contains("--no-tests pass"));
    assert!(run(&strings(&["missing"]), &[]).contains("--no-tests fail"));
    assert!(run(&order, &strings(&["--", "--exact", "pick"])).contains("--no-tests fail"));
    assert!(run(&strings(&["-Etest(=pick)"]), &[]).contains("--no-tests fail"));
    assert!(run(&strings(&["--test=pick"]), &[]).contains("--no-tests fail"));
}

#[test]
fn filters_keep_option_values_and_arguments_after_the_separator_in_order() {
    let extra = strings(&[
        "-Etest(first)",
        "--run-ignored",
        "only",
        "--filterset=test(second)",
    ]);
    let tail = strings(&["--", "--exact", "one", "two"]);
    let selection = strings(&["files"]);
    let command = nextest_command("dev", &selection, &extra, &tail, "2", &[]);
    let at = command.iter().position(|arg| arg == "-E").unwrap();
    assert_eq!(
        command[at..],
        [
            "-E",
            "not package(stilra-sys) & ((test(first)) | (test(second)))",
            "--run-ignored",
            "only",
            "--",
            "--exact",
            "one",
            "two"
        ]
    );
}

#[test]
fn cargo_doctest_target_covers_block_docs_and_embedded_examples() {
    let fixture = crate::common::testing::TempDir::new("test-crates-doctests");
    let source = fixture.write(
        "custom.rs",
        "/** Example\n * ```\n * assert_eq!(2 + 2, 4);\n * ```\n */\npub fn documented() {}\n",
    );
    fixture.write("example.md", "```rust\nassert!(true);\n```\n");
    let mut package = Package {
        name: "fixture".into(),
        edition: "2024".into(),
        manifest: fixture.join("Cargo.toml"),
        targets: vec![crate::common::cargo::Target {
            name: "fixture".into(),
            kinds: vec!["lib".into()],
            doctest: true,
            source: source.clone(),
        }],
        dependencies: Vec::new(),
    };
    assert!(has_doctests(&package));

    std::fs::write(
        source,
        "#[doc = include_str!(\"example.md\")]\npub fn embedded() {}",
    )
    .unwrap();
    assert!(has_doctests(&package));

    package.targets[0].doctest = false;
    assert!(!has_doctests(&package));
}
