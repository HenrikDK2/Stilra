//! `tools/devtools/dev-env` with a stand-in `nix`: what reaches the command and when the flake
//! is evaluated again.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};

type Outcome = Result<(), Box<dyn std::error::Error>>;

const DEV_ENV: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../dev-env");
/// Logs each evaluation, then prints what `nix print-dev-env` prints: plain bash assignments.
const NIX: &str = r#"#!/bin/sh
root=$(dirname "$0")/..
echo "$1" >> "$root/evaluations"
[ ! -e "$root/broken" ] || { echo "error: no network" >&2; exit 1; }
cat <<'SH'
FIXTURE_FONTS='/store/two words'
export FIXTURE_FONTS
PATH=/store/bin
export PATH
SH
"#;

struct Checkout(PathBuf);

impl Checkout {
    fn new(name: &str) -> std::io::Result<Self> {
        let root = std::env::temp_dir().join(format!("dev-env-{name}-{}", std::process::id()));
        for dir in ["fake", "nix", "tools/devtools", ".target/dev-env"] {
            fs::create_dir_all(root.join(dir))?;
        }
        fs::copy(DEV_ENV, root.join("tools/devtools/dev-env"))?;
        for file in ["flake.nix", "flake.lock", "nix/packages.nix"] {
            fs::write(root.join(file), "1")?;
        }
        for (tool, body) in [("nix", NIX), ("cargo", "#!/bin/sh\n")] {
            let path = root.join("fake").join(tool);
            fs::write(&path, body)?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        }
        Ok(Self(root))
    }

    /// `dev-env sh -c SCRIPT` and what it wrote to stdout and stderr.
    fn run(&self, script: &str, env: &[(&str, &str)]) -> std::io::Result<(String, String)> {
        let path = std::env::var("PATH").unwrap_or_default();
        let out = Command::new(self.0.join("tools/devtools/dev-env"))
            .args(["sh", "-c", script])
            .env_remove("STILRA_DEV_ENV")
            .env("PATH", format!("{}:{path}", self.0.join("fake").display()))
            .envs(env.iter().copied())
            .output()?;
        assert!(out.status.success(), "{out:?}");
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_string();
        Ok((text(&out.stdout), text(&out.stderr)))
    }

    fn evaluations(&self) -> usize {
        fs::read_to_string(self.0.join("evaluations")).map_or(0, |log| log.lines().count())
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

#[test]
fn every_shell_variable_reaches_the_command() -> Outcome {
    let checkout = Checkout::new("variables")?;
    for _ in 0..2 {
        let (out, _) = checkout.run("echo \"$FIXTURE_FONTS|${PATH%%:*}\"", &[])?;
        assert_eq!(out, "/store/two words|/store/bin");
    }
    assert_eq!(checkout.evaluations(), 1);
    Ok(())
}

#[test]
fn a_change_under_nix_evaluates_the_flake_again() -> Outcome {
    let checkout = Checkout::new("inputs")?;
    checkout.run(":", &[])?;
    fs::write(checkout.0.join("nix/packages.nix"), "2")?;
    checkout.run(":", &[])?;
    fs::write(checkout.0.join("nix/added.nix"), "")?;
    checkout.run(":", &[])?;
    assert_eq!(checkout.evaluations(), 3);
    Ok(())
}

#[test]
fn the_dev_wrappers_shell_is_kept_until_its_inputs_change() -> Outcome {
    let checkout = Checkout::new("inside")?;
    let env = [("STILRA_DEV_ENV", ".target/dev-env/0123456789abcdef.sh")];
    // A shell of another checkout: its file is not here.
    checkout.run(":", &env)?;
    assert_eq!(checkout.evaluations(), 1);
    let file = checkout.0.join(env[0].1);
    fs::write(&file, "x")?;
    let later = SystemTime::now() + Duration::from_secs(60);
    fs::File::open(&file)?.set_modified(later)?;
    let (out, _) = checkout.run("echo \"[$FIXTURE_FONTS]\"", &env)?;
    assert_eq!((out.as_str(), checkout.evaluations()), ("[]", 1));
    let input = fs::File::open(checkout.0.join("nix/packages.nix"))?;
    input.set_modified(later + Duration::from_secs(1))?;
    let (out, _) = checkout.run("echo \"[$FIXTURE_FONTS]\"", &env)?;
    assert_eq!(out, "[/store/two words]");
    Ok(())
}

#[test]
fn a_failed_evaluation_is_reported_and_its_log_kept() -> Outcome {
    let checkout = Checkout::new("failure")?;
    fs::write(checkout.0.join("broken"), "")?;
    let (out, error) = checkout.run("echo ran", &[])?;
    assert_eq!(out, "ran");
    assert!(error.contains("target/dev-env/failed.log"), "{error}");
    let log = fs::read_to_string(checkout.0.join("target/dev-env/failed.log"))?;
    assert_eq!(log, "error: no network\n");
    Ok(())
}
