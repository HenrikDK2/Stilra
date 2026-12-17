//! Exercise documentation companions and source lookups in isolated repositories.

mod support;

use std::process::Command;
use support::Repo;

const SOURCE: &str = "tools/sample/src/lib.rs";
const DOC: &str = "docs/development/checks.md";

fn tool(repo: &Repo, command: &str, args: &[&str]) -> support::Run {
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .arg(command)
        .args(args)
        .current_dir(&repo.dir)
        .output()
        .unwrap();

    support::Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn check(repo: &Repo, args: &[&str]) -> support::Run {
    tool(repo, "check-docs-sync", args)
}

mod layout {
    use super::{Repo, tool};

    #[test]
    fn layout_preserves_matching_branches_from_the_first_source_map_block() {
        let repo = Repo::new("main", "layout");
        repo.write(
            "docs/reference/source-map.md",
            "# Source map

Renderer lookup.

```text
packages/
  app/
    renderer/
      gpu.rs
    input/
libs/
  colors/
    palette.rs
```

```text
renderer-second-block/
```
",
        );
        repo.write(
            &["docs", "architecture", "architecture-layout-apps.md"].join("/"),
            "```text\nrenderer-legacy-map/\n```\n",
        );

        for (words, expected) in [
            (
                vec!["RENDERER"],
                "packages/\n  app/\n    renderer/\n      gpu.rs\n",
            ),
            (
                vec!["gpu.rs"],
                "packages/\n  app/\n    renderer/\n      gpu.rs\n",
            ),
            (
                vec!["gpu.rs", "palette.rs"],
                "packages/\n  app/\n    renderer/\n      gpu.rs\nlibs/\n  colors/\n    palette.rs\n",
            ),
        ] {
            let run = tool(&repo, "layout", &words);
            assert_eq!(run.code, 0, "{words:?}: {}", run.stderr);
            assert_eq!(run.stdout, expected, "{words:?}");
        }
    }

    #[test]
    fn layout_reports_missing_source_map_even_when_legacy_parts_exist() {
        let repo = Repo::new("main", "layout-missing");
        repo.write(
            &["docs", "architecture", "architecture-layout-apps.md"].join("/"),
            "```text\nrenderer/\n```\n",
        );

        let run = tool(&repo, "layout", &["renderer"]);
        assert_eq!(run.code, 1, "{}", run.stderr);
        assert!(run.stdout.is_empty());
        assert!(
            run.stderr
                .contains("Cannot read docs/reference/source-map.md:")
        );
    }

    #[test]
    fn layout_reports_invalid_blocks_and_unmatched_words_with_the_source_map_path() {
        let repo = Repo::new("main", "layout-errors");

        for (source, message) in [
            ("# Source map\n", "No fenced layout block"),
            ("```text\npackages/\n", "Unclosed layout block"),
            (
                "```text\npackages/\n```\n",
                "No layout entry matches absent",
            ),
        ] {
            repo.write("docs/reference/source-map.md", source);
            let run = tool(&repo, "layout", &["absent"]);
            assert_eq!(run.code, 1, "{}", run.stderr);
            assert!(run.stdout.is_empty());
            assert!(run.stderr.contains(message), "{}", run.stderr);
            assert!(run.stderr.contains("docs/reference/source-map.md"));
        }
    }
}

#[test]
fn code_without_documentation_is_rejected_even_when_untracked_or_staged() {
    let repo = Repo::new("main", "code");
    repo.write(SOURCE, "pub fn changed() {}\n");
    let untracked = check(&repo, &[]);
    assert_eq!(untracked.code, 1, "{}", untracked.stderr);
    assert!(untracked.stderr.contains("documentation update"));

    repo.git(&["add", SOURCE]);
    assert_eq!(check(&repo, &[]).code, 1);
}

#[test]
fn code_with_changed_project_documentation_is_accepted() {
    let repo = Repo::new("main", "companion");
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.write(
        DOC,
        "# Checks\nThe new code validates a documentation companion.\n",
    );
    let run = check(&repo, &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
}

#[test]
fn technique_register_changes_need_no_development_log_entry() {
    let repo = Repo::new("main", "technique-register");
    repo.write("tools/perf/techniques.toml", "[[technique]]\nid = \"x\"\n");
    assert_eq!(check(&repo, &[]).code, 0);
}

#[test]
fn documentation_only_changes_need_no_extra_companion() {
    let repo = Repo::new("main", "docs");
    repo.write("AGENTS.md", "Read the role policy.\n");
    repo.write(DOC, "# Checks\nDocumented checks.\n");
    assert_eq!(check(&repo, &[]).code, 0);
}

#[test]
fn removing_code_still_requires_documentation() {
    let repo = Repo::new("main", "removal");
    repo.write(SOURCE, "pub fn obsolete() {}\n");
    repo.commit("existing code");
    std::fs::remove_file(repo.dir.join(SOURCE)).unwrap();
    assert_eq!(check(&repo, &[]).code, 1);

    repo.write(
        "docs/development/development-log.md",
        "The obsolete internal code was removed.\n",
    );
    assert_eq!(check(&repo, &[]).code, 0);
}

#[test]
fn deleted_documentation_cannot_satisfy_code_changes() {
    let repo = Repo::new("main", "deleted-doc");
    repo.write(DOC, "# Existing documentation\n");
    repo.commit("existing docs");
    std::fs::remove_file(repo.dir.join(DOC)).unwrap();
    repo.write(SOURCE, "pub fn changed() {}\n");
    assert_eq!(check(&repo, &[]).code, 1);
}

#[test]
fn empty_documentation_and_role_policies_do_not_satisfy_code_changes() {
    let repo = Repo::new("main", "policies");
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.write("AGENTS.md", "Read the role policy.\n");
    repo.write("CLAUDE.md", "Read AGENTS.md.\n");
    let policy = ["docs", "agents", "LEAD.md"].join("/");
    repo.write(&policy, "Lead policy.\n");
    repo.write(DOC, "  \n\t");
    assert_eq!(check(&repo, &[]).code, 1);
}

#[test]
fn explicit_base_must_resolve_to_a_commit() {
    let repo = Repo::new("test/base", "base");

    for invalid in ["missing-ref", "--all", "HEAD:README.md"] {
        let run = check(&repo, &["--base", invalid]);
        assert_eq!(run.code, 1, "{invalid}: {}", run.stderr);
        assert!(run.stderr.contains("rev-parse"));
    }

    assert_eq!(check(&repo, &["--base", "HEAD"]).code, 0);
    assert_eq!(check(&repo, &["--base"]).code, 2);
}

#[test]
fn main_merge_base_includes_committed_code_changes() {
    let repo = Repo::new("main", "main");
    repo.git(&["checkout", "-q", "-b", "test/committed"]);
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.commit("code without docs");
    assert_eq!(check(&repo, &[]).code, 1);

    repo.write(DOC, "# Checks\nThe code now has its companion.\n");
    repo.commit("document changed code");
    assert_eq!(check(&repo, &[]).code, 0);
}

#[test]
fn remote_main_is_used_when_local_main_is_absent() {
    let repo = Repo::new("test/remote", "remote");
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.commit("code without docs");
    assert_eq!(check(&repo, &[]).code, 1);
    assert_eq!(check(&repo, &["--base", "HEAD"]).code, 0);
}

#[test]
fn origin_dev_is_the_fallback_when_main_is_absent() {
    let repo = Repo::new("test/dev-fallback", "dev-fallback");
    repo.git(&["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.commit("code without docs");

    let run = check(&repo, &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stderr.contains("origin/dev"), "{}", run.stderr);
    assert!(run.stderr.contains("documentation update"));
}

#[test]
fn missing_default_baseline_requires_an_explicit_reference() {
    let repo = Repo::new("test/missing-base", "missing-base");
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.commit("code without docs");

    let missing = check(&repo, &[]);
    assert_eq!(missing.code, 1, "{}", missing.stderr);
    assert!(missing.stderr.contains("--base REF"));
    assert_eq!(check(&repo, &["--base", "HEAD"]).code, 0);

    let explicit = check(&repo, &["--base", "HEAD^"]);
    assert_eq!(explicit.code, 1, "{}", explicit.stderr);
    assert!(explicit.stderr.contains("documentation update"));
}

#[test]
fn unrelated_main_requires_an_explicit_baseline() {
    let repo = Repo::new("test/unrelated", "unrelated");
    repo.write(SOURCE, "pub fn changed() {}\n");
    repo.commit("code without docs");
    repo.git(&["checkout", "-q", "--orphan", "main"]);
    repo.commit("unrelated main");
    repo.git(&["checkout", "-q", "test/unrelated"]);

    let run = check(&repo, &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stderr.contains("--base REF"));
}

#[test]
fn ignored_build_outputs_do_not_require_documentation() {
    let repo = Repo::new("main", "ignored");
    repo.write(".target/generated.rs", "pub fn generated() {}\n");
    assert_eq!(check(&repo, &[]).code, 0);
}

#[test]
fn build_configuration_and_product_assets_require_documentation() {
    for (index, path) in [
        "Cargo.toml",
        "tools/scripts/dev/custom",
        "packages/demo/icon.png",
    ]
    .into_iter()
    .enumerate()
    {
        let repo = Repo::new("main", &format!("config-{index}"));
        repo.write(path, "changed\n");
        assert_eq!(check(&repo, &[]).code, 1, "{path}");
    }
}

#[test]
fn git_inspection_failure_is_not_treated_as_an_empty_diff() {
    let repo = Repo::new("main", "git");
    std::fs::write(repo.dir.join(".git/index"), "not a Git index").unwrap();
    let run = check(&repo, &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stderr.contains("git diff"));
}

#[test]
fn unrelated_documentation_does_not_cover_multiple_components() {
    let repo = Repo::new("main", "unrelated-doc");
    repo.write("packages/stilra-files/main/src/view.rs", "changed\n");
    repo.write("packages/stilra-wm/gpu/src/render.rs", "changed\n");
    repo.write("docs/usage/files.md", "File behavior changed.\n");
    assert_eq!(check(&repo, &[]).code, 1);
    repo.write("docs/usage/display.md", "Rendering behavior changed.\n");
    assert_eq!(check(&repo, &[]).code, 0);
}
