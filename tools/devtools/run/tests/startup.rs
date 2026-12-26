//! Exercise the real launcher with isolated stand-ins for Cargo and Nix.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

type Outcome = Result<(), Box<dyn std::error::Error>>;

const CARGO: &str = r#"#!/bin/sh
set -eu
[ "$1" = build ] || { echo version; exit; }
while [ $# -gt 0 ]; do
    case $1 in --package) tool=$2 ;; --target-dir) out=$2 ;; esac
    shift
done
echo "$tool" >> "$HOME/builds"
[ ! -e broken ] || { echo 'broken input' >&2; exit 1; }
mkdir -p "$out/release"
cp program "$out/release/$tool"
"#;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> std::io::Result<Self> {
        let home = std::env::temp_dir().join(format!("startup-{name}-{}", std::process::id()));
        fs::create_dir_all(home.join("bin"))?;
        for (tool, body) in [
            ("cargo", CARGO),
            ("rustc", "#!/bin/sh\necho version"),
            ("git", "#!/bin/sh\nexit 0"),
            (
                "nix",
                "#!/bin/sh\necho nix >> \"$HOME/evals\"; echo 'export LOADED=1'",
            ),
        ] {
            let path = home.join("bin").join(tool);
            fs::write(&path, body)?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
        }
        Ok(Self(home))
    }

    fn checkout(&self, name: &str) -> std::io::Result<PathBuf> {
        let root = self.0.join(name);
        let tools = root.join("tools/devtools");
        fs::create_dir_all(tools.join("run/src/nested"))?;
        fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../dev-env"),
            tools.join("dev-env"),
        )?;
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "run/Cargo.toml",
            "run/src/main.rs",
            "run/src/nested/code.rs",
        ] {
            fs::write(tools.join(file), "original")?;
        }

        fs::write(
            root.join("program"),
            "#!/bin/sh\necho \"$1 ${LOADED:-plain} $KEEP\"",
        )?;
        fs::set_permissions(root.join("program"), fs::Permissions::from_mode(0o755))?;
        Ok(root)
    }

    fn command(&self, tree: &str) -> Command {
        let mut cmd = Command::new(self.0.join(tree).join("tools/devtools/dev-env"));
        cmd.current_dir(self.0.join(tree))
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", format!("{}/bin:/usr/bin:/bin", self.0.display()))
            .env("KEEP", "two words")
            .arg("run");
        cmd
    }

    fn count(&self) -> usize {
        fs::read_to_string(self.0.join("builds")).map_or(0, |s| s.lines().count())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn unchanged_tools_cross_checkouts_once() -> Outcome {
    let f = Fixture::new("share")?;
    let trees = ["first", "second copy"];
    let mut children = Vec::new();
    for tree in trees {
        f.checkout(tree)?;
        children.push(f.command(tree).arg("true").spawn()?);
    }

    for mut child in children {
        assert!(child.wait()?.success());
    }

    assert_eq!(f.count(), 1);
    Ok(())
}

#[test]
fn backdated_nested_edits_and_removed_inputs_cannot_run_an_old_tool() -> Outcome {
    let f = Fixture::new("stale")?;
    let root = f.checkout("tree")?;
    let run = || f.command("tree").arg("true").output();
    assert!(run()?.status.success());

    let nested = root.join("tools/devtools/run/src/nested/code.rs");
    fs::write(&nested, "changed")?;
    fs::File::open(&nested)?.set_modified(SystemTime::UNIX_EPOCH)?;
    fs::write(root.join("broken"), "")?;
    let failed = run()?;
    assert!(!failed.status.success(), "{failed:?}");
    assert!(String::from_utf8(failed.stderr)?.contains("broken input"));

    fs::remove_file(root.join("broken"))?;
    assert!(run()?.status.success());
    fs::remove_file(nested)?;
    assert!(run()?.status.success());
    fs::write(root.join("tools/devtools/Cargo.lock"), "new")?;
    assert!(run()?.status.success());
    assert_eq!(f.count(), 5);
    Ok(())
}

#[test]
fn git_queries_skip_shell_preparation_but_wrapped_builds_keep_it() -> Outcome {
    let f = Fixture::new("query")?;
    let root = f.checkout("tree")?;
    fs::write(root.join("flake.nix"), "input")?;
    let git = || f.command("tree").args(["git", "status"]).output();
    assert!(git()?.status.success());
    fs::write(root.join("flake.nix"), "changed")?;
    assert_eq!(git()?.stdout, b"git plain two words\n");
    let build = f.command("tree").args(["env", "cargo", "build"]).output()?;
    assert_eq!(build.stdout, b"env 1 two words\n");
    Ok(())
}

#[test]
fn damaged_shared_binary_is_never_executed() -> Outcome {
    let f = Fixture::new("damaged")?;
    f.checkout("donor")?;
    f.checkout("receiver")?;
    assert!(f.command("donor").arg("true").output()?.status.success());
    fs::write(f.0.join(".cache/stilra-launcher/run"), "#!/bin/sh\nexit 9")?;
    assert!(f.command("receiver").arg("true").output()?.status.success());
    assert_eq!(f.count(), 2);
    Ok(())
}

#[test]
fn explicit_compiler_options_and_cache_opt_out_take_effect() -> Outcome {
    let f = Fixture::new("settings")?;
    f.checkout("donor")?;
    f.checkout("receiver")?;
    assert!(f.command("donor").arg("true").output()?.status.success());
    assert!(
        f.command("receiver")
            .env("STILRA_TOOL_STORE", "0")
            .arg("true")
            .output()?
            .status
            .success()
    );
    assert_eq!(f.count(), 2);
    assert!(
        f.command("donor")
            .env("RUSTFLAGS", "-Clto=no")
            .arg("true")
            .output()?
            .status
            .success()
    );
    assert_eq!(f.count(), 3);
    Ok(())
}
