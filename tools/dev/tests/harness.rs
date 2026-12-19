//! Integration tests for `stilra-dev check-harness`.

mod support;

use std::process::Command;
use support::Repo;

fn run_harness(repo: &Repo) -> support::Run {
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .arg("check-harness")
        .env("STILRA_CHECK_CACHE", "0")
        .current_dir(&repo.dir)
        .output()
        .unwrap();

    support::Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn valid_repo(name: &str) -> Repo {
    let repo = Repo::new("main", name);
    repo.write(".claude/CLAUDE.md", "@../AGENTS.md\n");
    repo.write(
        ".opencode/opencode.jsonc",
        r#"{
  // comment
  "agents": {
    "lead": { "system": "{file:../docs/agents/rules/shared.md}" },
    "worker": { "system": "{file:../docs/agents/rules/shared.md}" }
  }
}
"#,
    );
    repo.write("docs/agents/rules/shared.md", "# Shared\nShort rule.\n");
    repo.write(
        "docs/agents/README.md",
        "# Agents\n\n| Role | Use for |\n| --- | --- |\n| [lead](roles/lead.md) | Plan |\n| [worker](roles/worker.md) | Code |\n",
    );
    let provider = "# Models\n\n| Role | Model |\n| --- | --- |\n| lead | m1 |\n| worker | m2 |\n";
    repo.write("docs/agents/providers/anthropic.md", provider);
    repo.write("docs/agents/providers/openai.md", provider);
    repo.write("docs/agents/providers/google.md", provider);
    repo
}

#[test]
fn valid_harness_passes() {
    let repo = valid_repo("harness-valid");
    let run = run_harness(&repo);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
}

#[test]
fn rejects_long_provider_markdown_shim() {
    let repo = valid_repo("harness-shim");
    let long = "word ".repeat(21);
    repo.write(".claude/CLAUDE.md", &long);
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(run.stderr.contains(".claude/CLAUDE.md"), "{}", run.stderr);
    assert!(run.stderr.contains("limit 20"), "{}", run.stderr);
}

#[test]
fn rejects_long_docs_agents_file() {
    let repo = valid_repo("harness-doc-cap");
    let long = "word ".repeat(401);
    repo.write("docs/agents/rules/shared.md", &long);
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.contains("docs/agents/rules/shared.md"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("limit 400"), "{}", run.stderr);
}

#[test]
fn rejects_unresolved_opencode_file_ref() {
    let repo = valid_repo("harness-file-ref");
    repo.write(
        ".opencode/opencode.jsonc",
        r#"{
  "agents": {
    "lead": { "system": "{file:../docs/agents/missing.md}" },
    "worker": { "system": "{file:../docs/agents/rules/shared.md}" }
  }
}
"#,
    );
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr
            .contains("unresolved {file:../docs/agents/missing.md}"),
        "{}",
        run.stderr
    );
}

#[test]
fn rejects_role_mismatch_in_opencode_or_providers() {
    let repo = valid_repo("harness-roles");
    repo.write(
        "docs/agents/providers/google.md",
        "# Models\n\n| Role | Model |\n| --- | --- |\n| lead | m1 |\n| extra-role | m3 |\n",
    );
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.contains("docs/agents/providers/google.md"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("missing: worker"), "{}", run.stderr);
    assert!(run.stderr.contains("extra: extra-role"), "{}", run.stderr);
}
