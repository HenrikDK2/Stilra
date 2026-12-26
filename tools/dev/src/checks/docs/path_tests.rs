use super::dangling_doc_paths;
use stilra_tool_common::testing::TempDir;

#[test]
fn check_every_reference_against_the_repository_root() {
    let repo = TempDir::new("docs-paths");
    let named = ["docs", "agents", "fixture.md"].join("/");
    let files = ["src/main.rs", "tests/check.ts", "tests/fixture.test.ts"].map(String::from);
    for path in &files {
        repo.write(path, &named);
    }

    assert_eq!(
        dangling_doc_paths(repo.path(), &files),
        files.each_ref().map(|path| format!("{path}: {named}"))
    );

    repo.write(named, "Local guide");
    assert!(dangling_doc_paths(repo.path(), &files).is_empty());
}
