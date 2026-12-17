//! Desktop smoke route and verdict controls.

use super::exec::{Runner, execute};
use super::plan::{CASES, authorized, passed, resolve};
use super::shard;
use crate::common::json::Json;
use crate::common::testing::TempDir;
use std::path::Path;

const SUCCESS: &str = "test result: ok. 1 passed; 0 failed; 0 ignored;";

#[test]
fn strict_verdict() {
    assert!(passed(0, SUCCESS));
    assert!(!passed(1, SUCCESS));

    for output in [
        "".to_owned(),
        SUCCESS.repeat(2),
        format!("SKIPPED\n{SUCCESS}"),
        SUCCESS.replace("1 passed", "0 passed"),
    ] {
        assert!(!passed(0, &output), "{output}");
    }
}

fn entry(full_only: bool) -> Json {
    Json::parse(&format!(
        r#"{{"name": "example", "full_suite_only": {full_only}}}"#
    ))
    .unwrap()
}

#[test]
fn catalog_must_authorize_exactly_one_case() {
    assert!(authorized(&[entry(false)], "example"));

    for catalog in [vec![], vec![entry(false), entry(false)], vec![entry(true)]] {
        assert!(!authorized(&catalog, "example"));
    }
}

fn metadata(src: &Path, packages: &[&str]) -> Json {
    let target = format!(
        r#"{{"kind": ["test"], "name": "journey_new", "src_path": {:?}}}"#,
        src.to_str().unwrap()
    );
    let list: Vec<String> = packages
        .iter()
        .map(|p| format!(r#"{{"name": "{p}", "targets": [{target}]}}"#))
        .collect();

    Json::parse(&format!(r#"{{"packages": [{}]}}"#, list.join(","))).unwrap()
}

#[test]
fn resolve_assigns_each_case_to_one_owning_journey() {
    let tmp = TempDir::new("de-smoke-own");
    let src = tmp.write("journey_new.rs", "fn example() {}");
    let one = metadata(&src, &["new"]);

    assert_eq!(
        resolve(&one, &["example"]).unwrap(),
        [("example".into(), "new".into(), "journey_new".into())]
    );
    assert!(resolve(&one, &["missing"]).is_err());
    assert!(resolve(&one, &["example", "example"]).is_err());
    let err = resolve(&metadata(&src, &["new", "duplicate"]), &["example"]).unwrap_err();
    assert!(err.contains("ambiguous"), "{err}");
}

struct Fake<'a> {
    root: &'a Path,
    plan: Vec<String>,
    calls: Vec<String>,
    builds: usize,
}

impl Runner for Fake<'_> {
    fn build(&mut self, _command: &[String]) -> Result<(), String> {
        self.builds += 1;

        Ok(())
    }

    fn run(&mut self, command: &[String], _log: &Path) -> bool {
        assert_eq!(command[..2], ["tools/scripts/dev/sandbox", "env"]);
        assert_eq!(
            command[command.len() - 4..],
            ["--", "--exact", "--nocapture", "--test-threads=1"]
        );
        let called = command[command.len() - 5].clone();
        self.calls.push(called.clone());

        if called == "journey_catalog" {
            let value = command
                .iter()
                .find_map(|a| a.strip_prefix("STILRA_JOURNEY_CATALOG="))
                .unwrap();
            let rows: Vec<String> = self
                .plan
                .iter()
                .map(|n| format!(r#"{{"name": "{n}", "full_suite_only": false}}"#))
                .collect();
            std::fs::write(
                self.root
                    .join(Path::new(value).strip_prefix("/workspace").unwrap()),
                rows.join("\n"),
            )
            .unwrap();
        }

        called != "first"
    }

    fn skipped(&self) -> &[String] {
        &[]
    }
}

#[test]
fn reuse_catalog_and_continue_after_failure() {
    let plan: Vec<_> = ["first", "second"]
        .map(|c| (c.to_owned(), "foo".to_owned(), "journey_new".to_owned()))
        .to_vec();
    let tmp = TempDir::new("de-smoke-run");
    tmp.write("mesa/share/vulkan/icd.d/lvp_icd.json", "");
    let driver = tmp.join("mesa/share/vulkan/icd.d/lvp_icd.json");
    let mut fake = Fake {
        root: tmp.path(),
        plan: vec!["first".into(), "second".into()],
        calls: vec![],
        builds: 0,
    };
    let result = execute(&mut fake, tmp.path(), &plan, &tmp.join("logs"), &driver, 2);

    assert!(result.unwrap_err().ends_with("cases: first"));
    assert_eq!(fake.builds, 1);
    assert_eq!(fake.calls, ["journey_catalog", "first", "second"]);
}

#[test]
fn shards_parse_and_cover_the_range() {
    assert_eq!(shard("1/1").unwrap(), (1, 1));
    assert_eq!(shard("3/4").unwrap(), (3, 4));

    for bad in ["0/4", "5/4", "x", "1/", "1/0"] {
        assert!(shard(bad).is_err(), "{bad}");
    }
}

fn workflow_text() -> String {
    std::fs::read_to_string(
        crate::common::repo::root().join(".github/workflows/de-reliability.yml"),
    )
    .unwrap()
}

#[test]
fn trigger_coverage() {
    let workflow = workflow_text();
    // Staging pushes run every path except documentation: no source folder may be ignored.
    let routes = workflow
        .split("  push:\n")
        .nth(1)
        .unwrap()
        .split("\nconcurrency:")
        .next()
        .unwrap();
    assert!(routes.lines().any(|l| l == "    branches: [staging]"));
    let ignored: Vec<&str> = routes
        .split("paths-ignore:\n")
        .nth(1)
        .unwrap()
        .lines()
        .filter(|l| l.trim().starts_with("- "))
        .map(|l| l.trim()[2..].trim().trim_matches('\''))
        .collect();

    assert!(!ignored.is_empty());
    assert!(ignored.iter().all(|i| i.ends_with(".md")), "{ignored:?}");
    assert!(CASES.contains(&"files_frost"));
    assert!(workflow.contains("tools/scripts/dev/stilra-dev de-smoke"));
    assert!(workflow.contains("-p stilra-dev -- package-scope"));
    let unique: std::collections::BTreeSet<_> = CASES.iter().collect();
    assert_eq!(CASES.len(), unique.len());
}
