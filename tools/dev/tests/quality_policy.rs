//! Real CLI regressions for source size, naming and documentation policy.

use crate::support::Repo;
use std::fmt::Write as _;

use crate::check;

#[test]
fn crate_growth_is_advisory_but_file_limit_still_blocks() {
    let repo = Repo::new("test/size", "size");

    for name in [
        "tools/scripts/checks/baselines/crate-size-caps",
        "tools/scripts/checks/baselines/error-result-baseline",
        "tools/scripts/checks/baselines/line-limit-exempt",
        "libs/toolkit/image/tests/images/fixture.png",
        "packages/stilra-wallpaper/main/tests/images/1x1-baseline.jpg",
        "packages/stilra-wallpaper/main/tests/images/1x1-progressive.jpg",
        "packages/stilra-wallpaper/main/tests/images/2x1-baseline.jpg",
        "packages/stilra-wallpaper/main/tests/images/2x1-progressive.jpg",
        "packages/stilra-wallpaper/main/tests/images/2x2-baseline.jpg",
        "packages/stilra-wallpaper/main/tests/images/2x2-progressive.jpg",
        "packages/stilra-wallpaper/main/tests/images/gray.jpg",
        "tools/fixtures/wallpaper.png",
    ] {
        repo.write(name, "");
    }

    // The guard rejects unused socket exceptions, even in a miniature workspace.
    repo.write(
        "packages/stilra-wm/xwayland/src/server.rs",
        "fn listen(path: &str) { let _ = UnixListener::bind(path); }\n",
    );

    let body: String = (0..250).fold(String::new(), |mut out, index| {
        let _ = writeln!(out, "const ITEM_{index}: usize = {index};");
        out
    });

    for index in 0..101 {
        repo.write(&format!("tools/sample/src/part{index}.rs"), &body);
    }

    repo.commit("size fixtures");
    let run = check(&repo, &["check-guards"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("crate size advice: tools/sample"));
    assert_eq!(check(&repo, &["check-lines"]).code, 0);

    let missing = "packages/stilra-wallpaper/main/tests/images/gray.jpg";
    std::fs::remove_file(repo.dir.join(missing)).unwrap();
    repo.write(&format!("{missing}.preview.jpg"), "");
    repo.commit("substitute a lookalike for a required fixture");
    let run = check(&repo, &["check-guards"]);
    assert_ne!(run.code, 0);
    assert!(
        run.stderr
            .contains(&format!("entry {missing} matches no file")),
        "{}",
        run.stderr
    );
    assert!(
        run.stderr
            .contains(&format!("{missing}.preview.jpg: stored image")),
        "{}",
        run.stderr
    );

    let oversized: String = (0..301).fold(String::new(), |mut out, index| {
        let _ = writeln!(out, "const ITEM_{index}: usize = {index};");
        out
    });
    repo.write("tools/sample/src/part0.rs", &oversized);

    let run = check(&repo, &["check-lines"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("301 code lines"));
}

#[test]
fn quality_checks_names_without_rewriting_formatting() {
    let repo = Repo::new("test/quality", "quality");
    let path = "tools/sample/src/lib.rs";
    let compact = "fn first() {\n}\nfn second() {\n    let x = 1; let y = 2;\n}\n";
    repo.write("tools/scripts/checks/baselines/quality-baseline", "");
    repo.write(path, compact);
    repo.commit("quality fixtures");

    let run = check(&repo, &["check-quality", "--fix", path]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        std::fs::read_to_string(repo.dir.join(path)).unwrap(),
        compact
    );

    repo.write(path, "#[test]\nfn works() {}\n");
    let run = check(&repo, &["check-quality", path]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("vague-test-name"));
    assert!(run.stderr.contains(&format!("{path}:2 vague-test-name: ")));
    assert!(
        run.stderr
            .contains("Fix: rename the test to state the behavior it checks")
    );
    assert!(
        run.stderr
            .contains("(docs/development/coding-style.md#code-and-ownership)")
    );
}

fn docs_repo(branch: &str, name: &str) -> Repo {
    let repo = Repo::new(branch, name);
    repo.write("AGENTS.md", "Project rules.\n");
    std::os::unix::fs::symlink("AGENTS.md", repo.dir.join("CLAUDE.md")).unwrap();
    repo
}

#[test]
fn docs_require_a_direct_link_to_the_project_rules() {
    let repo = docs_repo("test/agent-link", "agent-link");
    let link = repo.dir.join("CLAUDE.md");
    let reject = || {
        let run = check(&repo, &["check-docs"]);
        assert_eq!(run.code, 1, "{}", run.stderr);
        assert!(run.stderr.contains("CLAUDE.md must link to AGENTS.md"));
    };
    assert_eq!(check(&repo, &["check-docs"]).code, 0);
    std::fs::remove_file(&link).unwrap();
    reject();
    repo.write("CLAUDE.md", "AGENTS.md");
    reject();
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("README.md", &link).unwrap();
    reject();
}

#[test]
fn docs_check_keeps_plain_path_references_and_rejects_missing_targets() {
    let repo = docs_repo("test/paths", "paths");
    let path = ["docs", "asset.txt"].join("/");
    repo.write(&path, "asset");
    repo.write("tools/scripts/tool", &path);
    repo.commit("plain path fixture");
    assert_eq!(check(&repo, &["check-docs"]).code, 0);

    repo.write("tools/scripts/tool", &format!("{path}\n{path}missing"));
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("tools/scripts/tool"));
}

#[test]
fn docs_are_reachable_from_project_readmes() {
    let repo = docs_repo("test/docs", "docs");
    repo.write("README.md", "[Guide](docs/README.md)\n");
    repo.write(
        "docs/README.md",
        "[Architecture](development/architecture.md)\n",
    );
    repo.write("docs/development/architecture.md", "# Architecture\n");
    repo.commit("project documentation");
    assert_eq!(check(&repo, &["check-docs"]).code, 0);

    let unlinked = ["docs", "unlinked.md"].join("/");
    repo.write(&unlinked, "# Unlinked\n");
    repo.commit("unlinked document");
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains(&unlinked));
}

#[test]
fn docs_word_limit_counts_markdown_markup_and_preserves_input() {
    let repo = docs_repo("test/docs-length", "docs-length");
    // Heading, fences and table contribute thirteen words beyond the code text.
    let exact = format!(
        "# Overview\n\n```text\n{}\n```\n\n| Detail |\n| --- |\n| Value |\n",
        "word\t".repeat(387)
    );
    repo.write("README.md", &exact);
    let run = check(&repo, &["check-docs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    let oversized = format!("{exact}\nextra\n");
    repo.write("README.md", &oversized);
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("README.md: 401 words (limit 400)"));
    assert!(run.stderr.contains("docs/development/documentation.md"));
    assert!(run.stderr.contains("cut text or link to details"));
    assert!(
        run.stderr
            .contains("do not cram text or split pages solely")
    );
    assert_eq!(
        std::fs::read_to_string(repo.dir.join("README.md")).unwrap(),
        oversized
    );
}

#[test]
fn docs_word_limit_keeps_reference_exemptions_specific() {
    let repo = docs_repo("test/docs-data", "docs-data");
    let reference = ["docs", "reference"].join("/");
    repo.write("README.md", &format!("[Reference]({reference})\n"));

    for name in ["source-map.md", "trace.md", "profiler-rules.md"] {
        repo.write(&format!("{reference}/{name}"), &"data ".repeat(401));
    }

    repo.commit("reference data fixtures");
    let run = check(&repo, &["check-docs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    let guide = format!("{reference}/new-guide.md");
    repo.write(&guide, &"word ".repeat(400));
    let run = check(&repo, &["check-docs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    repo.write(&guide, &"word ".repeat(401));
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(
        run.stderr
            .contains(&format!("{guide}: 401 words (limit 400)"))
    );
}

#[test]
fn roadmap_exemption_covers_docs_roadmaps_and_still_checks_links() {
    let repo = docs_repo("test/docs-roadmap", "docs-roadmap");
    let roadmap = "docs/roadmap.md";
    repo.write("README.md", &format!("[Roadmap]({roadmap})\n"));
    let long = "word ".repeat(401);
    repo.write(roadmap, &long);
    let run = check(&repo, &["check-docs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    repo.write(roadmap, &format!("{long}[Broken](missing.md)\n"));
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("missing.md"), "{}", run.stderr);

    for rel in [
        "Roadmap.md",
        "development/refactor-roadmap.md",
        "roadmaps/q1.md",
        "development/roadmaps/q1.md",
    ] {
        let exempt = format!("docs/{rel}");
        repo.write(&exempt, &long);
        let run = check(&repo, &["doc-budget", roadmap, &exempt]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(run.stdout.trim().is_empty(), "{}", run.stdout);
    }

    let capped = ["docs", "usage", "foo.md"].join("/");
    repo.write(&capped, &long);
    let run = check(&repo, &["doc-budget", roadmap, &capped]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout.trim(), format!("{capped} 401/400 (1 OVER)"));
}

#[test]
fn docs_word_limit_is_400_for_agent_pages_too() {
    let repo = docs_repo("test/docs-agents-cap", "docs-agents-cap");
    let role = ["docs", "agents", "roles", "worker.md"].join("/");
    let normal = ["docs", "normal.md"].join("/");
    repo.write("README.md", &format!("[Normal]({normal})\n"));

    repo.write(&role, &"word ".repeat(350));
    let run = check(&repo, &["doc-budget", &role]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains(&format!("{role} 350/400 (50 left)")));

    repo.write(&role, &"word ".repeat(401));
    let run = check(&repo, &["doc-budget", &role]);
    assert!(run.stdout.contains(&format!("{role} 401/400 (1 OVER)")));

    // Drop the agent tree so check-docs needs no full agent fixture.
    std::fs::remove_dir_all(repo.dir.join("docs/agents")).unwrap();
    repo.write(&normal, &"word ".repeat(401));
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(
        run.stderr
            .contains(&format!("{normal}: 401 words (limit 400)"))
    );
}

#[test]
fn docs_word_limit_ignores_other_repository_markdown_and_non_markdown() {
    let repo = docs_repo("test/docs-scope", "docs-scope");
    let asset = ["docs", "asset.txt"].join("/");
    repo.write("README.md", &format!("[Asset]({asset})\n"));

    for path in ["LICENSE.md", "tools/sample/tests/golden/README.md", &asset] {
        repo.write(path, &"word ".repeat(401));
    }

    repo.commit("out of scope fixtures");
    let run = check(&repo, &["check-docs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
}

#[test]
fn docs_word_limit_reports_unreadable_markdown() {
    let repo = docs_repo("test/docs-unreadable", "docs-unreadable");
    let readme = repo.dir.join("README.md");
    std::fs::write(&readme, [b'#', b' ', 0xff]).unwrap();
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("README.md: cannot read Markdown"));

    std::fs::remove_file(&readme).unwrap();
    std::os::unix::fs::symlink("missing.md", &readme).unwrap();
    let run = check(&repo, &["check-docs"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("README.md: cannot read Markdown"));
}

#[test]
fn docs_word_limit_allows_deleted_documents() {
    let repo = docs_repo("test/docs-deleted", "docs-deleted");
    let guide = ["docs", "old-guide.md"].join("/");
    repo.write("README.md", &format!("[Guide]({guide})\n"));
    repo.write(&guide, "Old guide\n");
    repo.commit("old guide fixture");

    std::fs::remove_file(repo.dir.join(&guide)).unwrap();
    repo.write("README.md", "Current overview\n");
    let run = check(&repo, &["check-docs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
}

mod readability;
