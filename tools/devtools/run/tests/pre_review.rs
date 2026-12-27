//! `just pre-review` with stand-ins for the programs it calls.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// The step that `$FAILS` names fails, with a word of its own.
const RUN: &str = "#!/bin/sh
case $* in *gate) step=gate ;; *devtools*) step=devtools ;; *package-source) step=packages ;; esac
echo \"$step says why\"
[ \"$step\" != \"$FAILS\" ]
";
const SLOWEST: &str = "#!/bin/sh
echo \"slowest says why\"
[ slowest != \"$FAILS\" ]
";

struct Checkout(PathBuf);

impl Checkout {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("pre-review-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tools/devtools"))?;
        std::fs::create_dir_all(dir.join(".target/logs"))?;
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../pre-review");
        std::fs::copy(script, dir.join("tools/devtools/pre-review"))?;

        for (name, text) in [("execute", RUN), ("review", SLOWEST)] {
            let path = dir.join("tools/devtools").join(name);
            std::fs::write(&path, text)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }

        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ],
        ] {
            assert!(
                Command::new("git")
                    .args(args)
                    .current_dir(&dir)
                    .status()?
                    .success()
            );
        }

        Ok(Self(dir))
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

#[test]
fn the_first_failing_step_ends_the_run_and_says_why() -> Outcome {
    let steps = ["gate", "devtools", "packages", "slowest"];

    for (at, fails) in steps.iter().enumerate() {
        let checkout = Checkout::new(fails)?;
        let output = Command::new(checkout.0.join("tools/devtools/pre-review"))
            .env("FAILS", fails)
            .output()?;
        let text = String::from_utf8(output.stdout)? + &String::from_utf8(output.stderr)?;
        let record =
            std::fs::read_to_string(checkout.0.join("target/agent-metrics/pre-review.jsonl"))?;

        assert_eq!(output.status.code(), Some(1), "{text}");
        assert!(text.contains(&format!("{fails} says why")), "{text}");
        assert!(
            text.contains(&format!("pre-review: FAIL {fails}")),
            "{text}"
        );
        assert!(!text.contains("PASS"), "{text}");

        for (other, step) in steps.iter().enumerate() {
            let field = format!("\"{step}_pass\":{}", other < at);
            assert!(record.contains(&field), "{field} missing in {record}");
            // Only the steps up to the failing one have a row.
            let row = text.contains(&format!("\n  {step}"));
            assert_eq!(row, (1..=at).contains(&other), "{step} in {text}");
        }
    }

    Ok(())
}

#[test]
fn all_steps_passing_ends_with_the_evidence_block() -> Outcome {
    let checkout = Checkout::new("pass")?;
    let output = Command::new(checkout.0.join("tools/devtools/pre-review"))
        .env("FAILS", "")
        .output()?;
    let text = String::from_utf8(output.stdout)?;

    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(text.contains("pre-review: PASS (main @ "), "{text}");
    assert!(text.contains("\nDONE "), "{text}");
    let table = std::fs::read_to_string(checkout.0.join(".target/logs/gate-summary.log"))?;
    assert_eq!(table.lines().count(), 3, "{table}");

    Ok(())
}

#[test]
fn quoted_refs_are_valid_json_and_unmeasured_fields_are_open() -> Outcome {
    let checkout = Checkout::new("quoted")?;
    let reference = "review\"quoted";
    assert!(
        Command::new("git")
            .args(["branch", "-m", reference])
            .current_dir(&checkout.0)
            .status()?
            .success()
    );
    let output = Command::new(checkout.0.join("tools/devtools/pre-review"))
        .env("FAILS", "")
        .args(["--base", reference])
        .output()?;
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout)?;
    assert!(text.contains("timing: <fill measured timings>"), "{text}");
    assert!(
        text.contains("gaps: <fill remaining verification>"),
        "{text}"
    );
    let parsed = Command::new("python3")
        .args(["-c", "import json, sys; row = json.loads(open(sys.argv[1]).read()); assert row['branch'] == row['base'] == sys.argv[2]"])
        .arg(checkout.0.join("target/agent-metrics/pre-review.jsonl"))
        .arg(reference).status()?;
    assert!(parsed.success());
    Ok(())
}
