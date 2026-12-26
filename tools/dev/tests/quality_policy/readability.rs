use super::*;

#[test]
fn readability_follows_written_lines_including_moves_and_clean_commits() {
    let repo = Repo::new("main", "readability");
    repo.write("tools/scripts/checks/baselines/quality-baseline", "");
    repo.write("libs/sample/src/old.rs", "mod helpers;\nmod common;\n");
    repo.commit("legacy");
    repo.git(&["switch", "-qc", "branch"]);
    let run = || check(&repo, &["check-quality"]);

    repo.write("libs/sample/src/old.rs", "mod  helpers;\n");
    repo.write("libs/sample/src/new.rs", "  mod common;\n");
    let moved = run();
    assert_eq!(moved.code, 0, "{}", moved.stderr);
    repo.write("libs/sample/src/new.rs", "mod common;\nmod misc;\n");
    assert!(run().stderr.contains("new.rs:2 vague-module"));
    repo.commit("new module");
    assert!(run().stderr.contains("new.rs:2 vague-module"));
    repo.git(&["branch", "-f", "main", "HEAD"]);
    assert!(run().stderr.contains("new.rs:2 vague-module"));
}

#[test]
fn new_copies_are_reported_with_the_original_but_test_fixtures_are_exempt() {
    let repo = Repo::new("main", "copies");
    repo.write("tools/scripts/checks/baselines/quality-baseline", "");
    let mut lines = String::new();
    for id in 0..10 {
        writeln!(lines, "    render({id});").unwrap();
    }

    let source = format!("fn render_all() {{\n{lines}}}\n");
    repo.write("libs/sample/src/old.rs", &source);
    repo.commit("existing code");
    repo.write("libs/sample/tests/example.rs", &source);
    let ok = check(&repo, &["check-quality"]);
    assert_eq!(ok.code, 0, "{}", ok.stderr);

    repo.write("libs/sample/src/new.rs", &source);
    let output = check(&repo, &["check-quality"]);
    assert!(output.stderr.contains("copied-code"), "{}", output.stderr);
    assert!(output.stderr.contains("old.rs:"));
}

#[test]
fn explicit_push_range_includes_earlier_commits_and_merged_code() {
    let repo = Repo::new("main", "merged");
    repo.write("tools/scripts/checks/baselines/quality-baseline", "");
    repo.commit("base");
    repo.git(&["switch", "-qc", "feature"]);
    repo.write("libs/sample/src/feature.rs", "mod helper;\n");
    repo.commit("feature");
    repo.git(&["switch", "-qc", "work", "main"]);
    repo.write("libs/sample/src/ordinary.rs", "fn ordinary() {}\n");
    repo.commit("ordinary change");
    repo.git(&["merge", "--no-ff", "--no-edit", "feature"]);
    let local = check(&repo, &["check-quality"]);
    assert_eq!(local.code, 0, "{}", local.stderr);

    let pushed = |base: &str| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_stilra-dev"));
        command.arg("check-quality").env("STILRA_CHECK_BASE", base);
        crate::run(&repo, &mut command)
    };
    assert!(pushed("main").stderr.contains("feature.rs:1 vague-module"));
    assert_ne!(pushed("missing-ref").code, 0);
}
