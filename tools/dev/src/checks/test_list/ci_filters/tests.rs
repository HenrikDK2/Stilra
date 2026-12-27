use super::*;

fn test(binary_id: &str, kind: &str, name: &str) -> Test {
    let (package, binary) = binary_id.split_once("::").unwrap_or((binary_id, binary_id));

    Test {
        package: package.into(),
        binary_id: binary_id.into(),
        binary: binary.rsplit('/').next().unwrap().into(),
        kind: kind.into(),
        name: name.into(),
        ignored: name.contains("ignored"),
    }
}

fn known() -> Vec<Test> {
    vec![
        test("ops", "lib", "archiver::zip::tests::packs"),
        test("ops", "lib", "slow::ignored_unless_asked"),
        test("files::bin/files", "bin", "app::pathbar::tests::scrolls"),
        test("files::journeys", "test", "journey_viewer::slide"),
        test("network", "lib", "agent::tests::asks"),
    ]
}

fn found(workflow: &str) -> Vec<String> {
    problems("ci.yml", workflow, &known())
}

#[test]
fn filters_whose_terms_all_match_are_fine() {
    let workflow = r#"
        run: |
          # A comment; then a filter over several lines.
          cargo nextest run --locked -p ops -p files \
            --features "$DEV_FEATURES" -E '
              (binary_id(ops) & (test(archiver::) | test(zip::tests)))
              | (package(files) & test(=app::pathbar::tests::scrolls))' 2>&1 | tee log
          $ND bash -eu -c '
            cargo nextest run -p files --test journeys -E "test(~journey_viewer::)" --no-capture
          '
          cargo nextest run -p network -p ops -E 'not package(network) & (kind(lib) | binary_id(ops))'
          cargo nextest run --locked -p files -E 'kind(proc-macro) | binary_id(files::bin/files)'
          cargo nextest run -p ops --lib
    "#;
    assert_eq!(found(workflow), Vec::<String>::new());
}

/// nextest is content here: the rest of the filter still matches.
#[test]
fn a_term_for_a_moved_test_is_named_with_its_line() {
    let workflow =
        "\n\n cargo nextest run -p ops -p files -E 'test(archiver::) | test(app::old::)'";
    assert_eq!(
        found(workflow),
        ["ci.yml:3: `test(app::old::)` matches no test"]
    );
}

#[test]
fn a_term_must_match_within_its_own_part_of_the_filter() {
    let workflow = "cargo nextest run -p ops -p files -E \
                    '(package(ops) & test(app::pathbar)) | package(files)'";
    assert_eq!(
        found(workflow),
        [
            "ci.yml:1: `package(ops)` matches no test",
            "ci.yml:1: `test(app::pathbar)` matches no test"
        ]
    );
}

#[test]
fn only_tests_that_the_command_runs_count() {
    let dead = |arguments: &str, term: &str| {
        let workflow = format!("cargo nextest run {arguments} -E '{term}'");
        assert_eq!(
            found(&workflow),
            [format!("ci.yml:1: `{term}` matches no test")],
            "{arguments}"
        );
    };
    dead("-p files", "test(archiver::)");
    dead("-p files --test journeys", "test(app::pathbar)");
    dead("-p files --bin files", "test(journey_viewer::)");
    dead("-p ops --lib", "test(ignored_unless_asked)");
    dead("-p ops", "binary_id(op)");

    let asked = "cargo nextest run -p ops --run-ignored all -E 'test(ignored_unless_asked)'";
    assert_eq!(found(asked), Vec::<String>::new());
}

#[test]
fn a_filter_that_is_not_understood_fails() {
    for filter in [
        "test(/a.*b/)",
        "deps(ops)",
        "test(a",
        "(test(a)",
        "test(a) test(b)",
    ] {
        let workflow = format!("cargo nextest run -E '{filter}'");
        assert_eq!(found(&workflow).len(), 1, "{filter}");
    }
}

#[test]
fn ignored_only_and_interpolated_scope_cannot_widen_selection() {
    assert_eq!(
        found("cargo nextest run --run-ignored=only -p ops -E 'test(archiver::)'"),
        ["ci.yml:1: `test(archiver::)` matches no test"]
    );
    assert!(
        found("cargo nextest run -p ops --features \"$DEV_FEATURES\" -E 'test(archiver::)'")
            .is_empty()
    );
    assert_eq!(
        found("cargo nextest run -p files --features \"$DEV_FEATURES\" -E 'test(archiver::)'")
            .len(),
        1
    );
    assert_eq!(
        found("cargo nextest run -p \"$PACKAGE\" -E 'test(archiver::)'").len(),
        1
    );
    assert_eq!(found("cargo nextest run -p ops -E \"$FILTER\"").len(), 1);
}

#[test]
fn affected_units_requires_the_wm_test_binary_to_have_a_runnable_test() {
    let mut tests = known();
    tests.push(test("stilra-wm::compositor", "test", "case"));
    tests.push(test("stilra-wm::unit", "test", "ignored"));
    assert_eq!(
        affected_unit_problems(&tests),
        [
            ".github/workflows/fast.yml (affected units): `binary_id(stilra-wm::unit)` matches no test"
        ]
    );

    tests.push(test("stilra-wm::unit", "test", "render::tests::paints"));
    assert!(affected_unit_problems(&tests).is_empty());
}
