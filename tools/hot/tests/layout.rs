//! `layout`: source-map lookups in isolated repositories.

#[path = "../../dev/tests/support/mod.rs"]
mod support;

use std::process::Command;
use support::{Repo, Run};

fn tool(repo: &Repo, command: &str, args: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-hot"))
        .arg(command)
        .args(args)
        .current_dir(&repo.dir)
        .output()
        .unwrap();
    Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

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
