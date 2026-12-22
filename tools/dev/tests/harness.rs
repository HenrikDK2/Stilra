//! Integration tests for `stilra-dev check-harness`.

mod support;

use std::fmt::Write as _;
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

const ROLES: [&str; 6] = [
    "lead",
    "worker",
    "worker-big",
    "reviewer",
    "runner",
    "scout",
];
const CONFIG: &str = ".opencode/opencode.jsonc";
const BASE: &str = ".agent-harness";
const DOCS: &str = ".agent-harness/docs/agents";
const DOCTOR: &str = ".agent-harness/bin/harness-doctor";

fn doctor(repo: &Repo, script: &str) {
    repo.write(DOCTOR, &format!("#!/bin/sh\n{script}\n"));
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(repo.dir.join(DOCTOR), mode).unwrap();
}

fn commit_base(repo: &Repo) {
    repo.git(&["-C", BASE, "add", "-A"]);
    repo.git(&["-C", BASE, "commit", "-qm", "fixture"]);
    repo.git(&["add", BASE]);
}

fn valid_repo(name: &str) -> Repo {
    let repo = Repo::new("main", name);
    repo.write(
        ".gitmodules",
        "[submodule \".agent-harness\"]\n  path = .agent-harness\n  url = fixture\n",
    );
    repo.git(&["init", "-q", BASE]);
    repo.write("AGENTS.md", ".agent-harness/docs/agents/rules/shared.md\n## Project extensions\ndocs/agents/rules/project.md\n");
    std::os::unix::fs::symlink("AGENTS.md", repo.dir.join("CLAUDE.md")).unwrap();
    repo.write("docs/agents/rules/project.md", "Project rules");
    repo.write(&format!("{DOCS}/rules/shared.md"), "Base");
    let mut table = String::from("| Role | Use for |\n| --- | --- |\n");
    let mut upstream = vec![];
    let mut local = vec![];
    for role in ROLES {
        let prompt = if role == "worker-big" { "worker" } else { role };
        let path = format!("roles/{prompt}.md");
        repo.write(&format!("{DOCS}/{path}"), "Role");
        writeln!(table, "| [{role}]({path}) | Work |").unwrap();
        let base =
            format!(r"{{file:../docs/agents/rules/shared.md}}\n{{file:../docs/agents/{path}}}");
        let profile = |system: &str| format!(r#""{role}": {{"system": "{system}"}}"#);
        upstream.push(profile(&base));
        let mut system = base.replace("../docs/", "../.agent-harness/docs/");
        system.push_str(r"\n{file:../docs/agents/rules/project.md}");
        if role != "scout" {
            repo.write(&format!("docs/agents/{path}"), "Stilra role");
            write!(system, r"\n{{file:../docs/agents/{path}}}").unwrap();
        }
        local.push(profile(&system));
    }
    let config =
        |profiles: Vec<String>| format!("{{// comment\n\"agents\": {{{}}}}}", profiles.join(","));
    repo.write(&format!("{BASE}/{CONFIG}"), &config(upstream));
    repo.write(CONFIG, &config(local));
    repo.write(&format!("{DOCS}/README.md"), &table);
    for provider in ["anthropic", "google", "openai"] {
        repo.write(&format!("{DOCS}/providers/{provider}.md"), &table);
    }
    doctor(&repo, "exit 0");
    commit_base(&repo);
    repo
}

#[test]
fn valid_harness_passes() {
    let repo = valid_repo("harness-valid");
    let run = run_harness(&repo);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
}

#[test]
fn reports_what_the_harness_doctor_finds() {
    let repo = valid_repo("harness-doctor");
    doctor(
        &repo,
        "echo 'opencode_compact: DRIFT (diff:logic.ts)'; echo 'check permissions' >&2; exit 1",
    );
    commit_base(&repo);
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    for part in ["DRIFT (diff:logic.ts)", "check permissions", "--update"] {
        assert!(run.stderr.contains(part), "{part}: {}", run.stderr);
    }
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
    repo.write("docs/agents/rules/project.md", &long);
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.contains("docs/agents/rules/project.md"),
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
        ".agent-harness/docs/agents/providers/google.md",
        "# Models\n\n| Role | Model |\n| --- | --- |\n| lead | m1 |\n| extra-role | m3 |\n",
    );
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr
            .contains(".agent-harness/docs/agents/providers/google.md"),
        "{}",
        run.stderr
    );
    assert!(
        run.stderr
            .contains("missing: reviewer, runner, scout, worker, worker-big"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("extra: extra-role"), "{}", run.stderr);
}

#[test]
fn missing_checkout_explains_how_to_initialize() {
    let repo = valid_repo("harness-empty");
    std::fs::remove_dir_all(repo.dir.join(BASE)).unwrap();
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.contains("git submodule update --init"),
        "{}",
        run.stderr
    );
}

#[test]
fn rejects_modified_and_unpinned_base() {
    let repo = valid_repo("harness-dirty");
    repo.write(&format!("{DOCS}/rules/shared.md"), "Changed");
    assert_eq!(run_harness(&repo).code, 1);
    repo.git(&["-C", BASE, "commit", "-qam", "bump"]);
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.contains("git submodule update --init"),
        "{}",
        run.stderr
    );
}

#[test]
fn rejects_generic_rules_in_project_overlays() {
    let repo = valid_repo("harness-copy");
    let path = ["docs/agents/rules", "shared.md"].join("/");
    repo.write(&path, "Base");
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(run.stderr.contains(&path), "{}", run.stderr);
}

#[test]
fn rejects_wrong_overlay_order_and_missing_role_overlay() {
    let repo = valid_repo("harness-order");
    let config = std::fs::read_to_string(repo.dir.join(CONFIG)).unwrap();
    let role = r"\n{file:../docs/agents/roles/worker.md}";
    let project = r"\n{file:../docs/agents/rules/project.md}";
    for wrong in [
        config.replace(&format!("{project}{role}"), &format!("{role}{project}")),
        config.replace(role, ""),
        config.replace("roles/worker.md", "roles/runner.md"),
    ] {
        repo.write(CONFIG, &wrong);
        let run = run_harness(&repo);
        assert_eq!(run.code, 1);
        assert!(run.stderr.contains("worker-big"), "{}", run.stderr);
    }
}

#[test]
fn rejects_role_dropped_everywhere() {
    let repo = valid_repo("harness-parity");
    for path in [
        "README.md",
        "providers/google.md",
        "providers/openai.md",
        "providers/anthropic.md",
    ] {
        let file = format!("{DOCS}/{path}");
        let contents = std::fs::read_to_string(repo.dir.join(&file)).unwrap();
        repo.write(&file, &contents.replace("[scout]", "[other]"));
    }
    for file in [CONFIG.to_string(), format!("{BASE}/{CONFIG}")] {
        let config = std::fs::read_to_string(repo.dir.join(&file)).unwrap();
        repo.write(&file, &config.replace("\"scout\"", "\"other\""));
    }
    commit_base(&repo);
    let run = run_harness(&repo);
    assert_eq!(run.code, 1);
    assert!(run.stderr.contains("missing: scout"), "{}", run.stderr);
}

#[test]
fn cached_pass_cannot_hide_a_missing_checkout() {
    let repo = valid_repo("harness-cache");
    repo.commit("install");
    let check = || {
        Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .arg("check-harness")
            .current_dir(&repo.dir)
            .env("STILRA_CHECK_CACHE", "1")
            .env("STILRA_CHECK_CACHE_DIR", repo.dir.join(".target"))
            .output()
            .unwrap()
    };
    assert!(check().status.success());
    std::fs::remove_dir_all(repo.dir.join(BASE)).unwrap();
    std::fs::create_dir(repo.dir.join(BASE)).unwrap();
    let after = check();
    assert_eq!(after.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&after.stderr).contains("git submodule update --init"));
}

#[test]
fn optional_worker_big_additions_follow_common_worker_rules() {
    let repo = valid_repo("harness-worker-big");
    let path = ["docs/agents/roles", "worker-big.md"].join("/");
    repo.write(&path, "Large Stilra tasks");
    let config = std::fs::read_to_string(repo.dir.join(CONFIG)).unwrap();
    let (before, worker_big) = config.split_once("\"worker-big\":").unwrap();
    let worker = "{file:../docs/agents/roles/worker.md}";
    let extra = format!(r"{worker}\n{{file:../{path}}}");
    let changed = worker_big.replacen(worker, &extra, 1);
    repo.write(CONFIG, &format!(r#"{before}"worker-big":{changed}"#));
    let run = run_harness(&repo);
    assert_eq!(run.code, 0, "{}", run.stderr);
}
