//! Fast check (no Nix) that every audited file still matches its pinned hash.

use crate::common::rx::re;
use crate::common::sha256::sha256;
use crate::common::{Result, repo};
use std::path::Path;
use std::process::ExitCode;

const TABLE: &str = "nix/lib/audited-hashes.nix";
const ENTRY: &str = r#"(?m)^\s*"([^"]+)"\s*=\s*"([0-9a-f]{64})";"#;

/// One line per stale, missing or unpinned entry; empty when every pin holds.
fn problems(root: &Path) -> Result<Vec<String>> {
    let table = std::fs::read_to_string(root.join(TABLE)).map_err(|e| format!("{TABLE}: {e}"))?;
    let pinned: Vec<(&str, &str)> = re(ENTRY)
        .captures_iter(&table)
        .map(|c| {
            (
                c.get(1).map_or("", |m| m.as_str()),
                c.get(2).map_or("", |m| m.as_str()),
            )
        })
        .collect();

    if pinned.is_empty() {
        return Ok(vec![format!(
            "{TABLE} audited-hash: no pinned entries found. Fix: list `\"path\" = \"sha256\";` lines."
        )]);
    }

    let mut found = Vec::new();

    for (path, expected) in pinned {
        let Ok(bytes) = std::fs::read(root.join(path)) else {
            found.push(format!(
                "{path} audited-hash: file is missing. Fix: remove or move its entry in {TABLE}."
            ));
            continue;
        };
        let actual = sha256(&bytes);

        if actual != expected {
            found.push(format!(
                "{path} audited-hash: sha256 is {actual}, expected {expected}. \
                 Fix: review the change to {path}, then re-pin its hash in {TABLE}."
            ));
        }
    }

    Ok(found)
}

pub fn run(_args: &[String]) -> ExitCode {
    match problems(repo::root()) {
        Ok(found) if found.is_empty() => ExitCode::SUCCESS,
        Ok(found) => {
            println!("{}", found.join("\n"));
            ExitCode::FAILURE
        }
        Err(message) => crate::common::finish(Err(message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;
    use std::process::Command;

    const SOURCES: [&str; 5] = [
        TABLE,
        "Cargo.lock",
        "libs/support/log/build.rs",
        "libs/platform/sys-vulkan/shaders/mod.rs",
        "libs/support/unit-macros/src/lib.rs",
    ];

    fn copy(directory: &TempDir) {
        for relative in SOURCES {
            directory.write(
                relative,
                std::fs::read(repo::root().join(relative)).unwrap(),
            );
        }
    }

    #[test]
    fn current_hashes_match() {
        assert_eq!(problems(repo::root()).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn stale_hash_fails_with_actionable_message() {
        let directory = TempDir::new("audited-hashes");
        copy(&directory);
        let lock = directory.join("Cargo.lock");
        let mut text = std::fs::read(&lock).unwrap();
        text.extend_from_slice(b"# stale\n");
        std::fs::write(&lock, text).unwrap();

        let found = problems(directory.path()).unwrap();

        assert_eq!(found.len(), 1);
        let message = &found[0];
        assert!(
            re(r"^Cargo\.lock audited-hash: sha256 is [0-9a-f]{64}, expected [0-9a-f]{64}\. Fix: review")
                .is_match(message),
            "{message}"
        );
        assert!(message.contains(&format!("re-pin its hash in {TABLE}")));
    }

    #[test]
    fn nix_evaluation_throws_on_stale_hash() {
        if Command::new("nix").arg("--version").output().is_err() {
            return;
        }

        let directory = TempDir::new("audited-hashes-nix");
        copy(&directory);
        directory.write("libs/platform/sys-vulkan/shaders/mod.rs", "// stale\n");
        let expression = format!(
            "(import {}/nix/lib/audited.nix {{ root = /. + \"{}\"; }}).checked",
            repo::root().display(),
            directory.path().display()
        );

        let result = Command::new("nix")
            .args(["eval", "--impure", "--expr", &expression])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&result.stderr);

        assert!(!result.status.success());
        assert!(
            stderr.contains("shaders/mod.rs audited-hash: sha256 is"),
            "{stderr}"
        );
        assert!(stderr.contains("Fix: review the change"), "{stderr}");
    }
}
