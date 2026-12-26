use super::dangling_doc_paths;
use stilra_tool_common::testing::TempDir;

#[test]
fn compact_test_fixtures_are_skipped_while_production_and_local_tests_are_checked() {
    let repo = TempDir::new("docs-compact-paths");
    let named = ["docs", "agents", "fixture.md"].join("/");
    let fixture = ".opencode/compact/plugin.test.ts";
    let production = ".opencode/compact/plugin.ts";
    let local_test = ".opencode/local.test.ts";
    let files = [fixture, production, local_test].map(String::from);
    for path in &files {
        repo.write(path, &named);
    }

    assert_eq!(
        dangling_doc_paths(repo.path(), &files),
        [
            format!("{production}: {named}"),
            format!("{local_test}: {named}")
        ]
    );

    repo.write(format!(".agent-harness/{named}"), "Harness guide");
    assert_eq!(
        dangling_doc_paths(repo.path(), &files),
        [format!("{local_test}: {named}")]
    );
}
