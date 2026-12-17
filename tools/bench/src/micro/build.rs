//! Build one crate's bench targets in a tree and find their executables.

use super::tree::Tree;
use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub fn profile() -> String {
    std::env::var("STILRA_BENCH_PROFILE").unwrap_or_else(|_| "bench-fast".into())
}

/// Bench target name -> executable, after `cargo bench --no-run` of `package` only.
pub fn targets(tree: &Tree, package: &str) -> Result<BTreeMap<String, PathBuf>> {
    let profile = profile();
    let mut command = Command::new("cargo");
    command
        .current_dir(&tree.root)
        .args([
            "bench",
            "--quiet",
            "--no-run",
            "--message-format=json-render-diagnostics",
        ])
        .args(["--profile", &profile, "-p", package, "--bench", "*"])
        // Optimized builds keep per-package features, like shipped binaries.
        .env("CARGO_RESOLVER_FEATURE_UNIFICATION", "package")
        .stderr(Stdio::inherit());

    // A base worktree may need lock entries for the overlaid harness; the head stays locked.
    if tree.target.is_none() {
        command.arg("--locked");
    }

    if let Some(target) = &tree.target {
        command.env("CARGO_TARGET_DIR", target);
    }

    eprintln!("bench: building {package} at {}", tree.label());
    let output = command
        .output()
        .map_err(|error| format!("cargo: {error}"))?;

    if !output.status.success() {
        return Err(format!("building {package} at {} failed", tree.label()));
    }

    let found = executables(&String::from_utf8_lossy(&output.stdout));

    if found.is_empty() {
        return Err(format!(
            "{package} at {} built no bench executable",
            tree.label()
        ));
    }

    Ok(found)
}

fn executables(messages: &str) -> BTreeMap<String, PathBuf> {
    messages
        .lines()
        .filter_map(|line| Json::parse(line).ok())
        .filter(|message| message.get("reason").as_str() == Some("compiler-artifact"))
        .filter(|message| {
            let kinds = message.get("target").get("kind").items();
            kinds.iter().any(|kind| kind.as_str() == Some("bench"))
        })
        .filter_map(|message| {
            let name = message.get("target").get("name").as_str()?.to_owned();
            let executable = message.get("executable").as_str()?;

            Some((name, PathBuf::from(executable)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_artifacts_name_their_executables() {
        let messages = concat!(
            r#"{"reason":"compiler-artifact","target":{"name":"x","kind":["lib"]},"executable":null}"#,
            "\n",
            r#"{"reason":"compiler-artifact","target":{"name":"json","kind":["bench"]},"executable":"/t/json-1"}"#,
            "\n",
            r#"{"reason":"build-finished","success":true}"#,
        );
        let found = executables(messages);
        assert_eq!(found.len(), 1);
        assert_eq!(found["json"], PathBuf::from("/t/json-1"));
    }
}
