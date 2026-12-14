//! Incremental packets preserve freshness, isolation and successful-delivery state.

mod failures;
mod lifecycle;
mod limits;
mod manifests;
mod paths;

use super::support::{Repo, Run};
use super::{context, fixture};
use std::io::Write;
use std::process::{Command, Stdio};

const RECEIPT: &str = ".target/agent-context/session.json";
const SESSION: &str = "worker-test-1";

fn recorded(repo: &Repo, scope: &[&str]) -> Run {
    let mut args = vec!["worker", "--session", SESSION, "--manifest", RECEIPT];
    args.extend_from_slice(scope);
    let run = context(repo, &args);
    assert_eq!(run.code, 0, "{}", run.stderr);

    run
}

fn continued(repo: &Repo, scope: &[&str]) -> Run {
    let mut args = vec![
        "worker",
        "--session",
        SESSION,
        "--since",
        RECEIPT,
        "--manifest",
        RECEIPT,
    ];
    args.extend_from_slice(scope);

    context(repo, &args)
}

fn receipt(repo: &Repo) -> String {
    std::fs::read_to_string(repo.dir.join(RECEIPT)).unwrap()
}

fn sources(packet: &str) -> Vec<&str> {
    packet
        .lines()
        .filter_map(|line| line.strip_prefix("## Source: "))
        .collect()
}

fn field<'a>(json: &'a str, key: &str) -> &'a str {
    let key = format!("\"{key}\"");
    let tail = json.split_once(&key).unwrap().1;

    tail.trim_start()
        .strip_prefix(':')
        .unwrap()
        .trim_start()
        .strip_prefix('"')
        .unwrap()
        .split('"')
        .next()
        .unwrap()
}

fn sha256(bytes: &[u8]) -> String {
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());

    String::from_utf8(output.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

fn assert_failed_without_update(repo: &Repo, run: &Run, before: &str) {
    assert_ne!(run.code, 0, "{}", run.stdout);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(!run.stderr.is_empty());
    assert_eq!(receipt(repo), before);
}
