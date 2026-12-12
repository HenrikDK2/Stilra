//! Exercise the real audit CLI with a private database and no network.
mod support;

use std::process::Command;
use support::Repo;

#[test]
fn locked_vulnerability_blocks_until_patched() {
    let repo = Repo::new("worker/audit", "audit");
    repo.write(
        "advisory-db/crates/fixture/RUSTSEC-2024-0001.md",
        r#"```toml
[advisory]
id = "RUSTSEC-2024-0001"
package = "fixture"
date = "2024-01-01"
[versions]
patched = [">=1.0.1"]
```

# Test vulnerability

Fixture.
"#,
    );

    let audit = |version: &str| {
        repo.write(
            "Cargo.lock",
            &format!(
                r#"version = 4
[[package]]
name = "fixture"
version = "{version}"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#
            ),
        );
        Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .args(["check-advisories", "--no-fetch"])
            .env("CARGO_HOME", &repo.dir)
            .current_dir(&repo.dir)
            .output()
            .unwrap()
    };

    let affected = audit("1.0.0");
    assert!(!affected.status.success());
    assert!(
        [&affected.stdout, &affected.stderr]
            .iter()
            .any(|out| String::from_utf8_lossy(out).contains("RUSTSEC-2024-0001")),
        "{affected:?}"
    );
    let patched = audit("1.0.1");
    assert!(patched.status.success(), "{patched:?}");
}
