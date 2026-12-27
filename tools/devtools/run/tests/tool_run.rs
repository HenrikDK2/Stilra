//! `tools/scripts/dev/stilra-dev` with a stand-in launcher: an older build runs at once and is
//! refreshed behind the caller, after every edit and also after a refresh that died. A command that
//! gives a verdict waits for the refresh instead.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

type Outcome = Result<(), Box<dyn std::error::Error>>;

const SCRIPTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/dev");
/// Logs each refresh, waits while `hold` exists, and ends like `stilra-dev --help`: usage, exit 2.
/// With `rebuilds` it replaces the tool by a build that knows the changed rule.
const LAUNCHER: &str = r#"#!/bin/sh
root=$1
echo "$2 $3" >> "$root/refreshes"
while [ -e "$root/hold" ]; do sleep 0.01; done
[ ! -e "$root/broken" ] || exit 101
if [ -e "$root/rebuilds" ]; then
  new=$root/.target/stilra-host/stilra-dev.new
  printf '#!/bin/sh\necho "new build ran $1"\n' > "$new"
  chmod 755 "$new"
  mv "$new" "$root/.target/stilra-host/stilra-dev"
fi
echo usage
exit 2
"#;

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Checkout(PathBuf);

impl Checkout {
    fn new(name: &str) -> std::io::Result<Self> {
        let root = std::env::temp_dir().join(format!("tool-run-{name}-{}", std::process::id()));
        for dir in [
            "tools/scripts/dev/lib",
            "tools/dev/src",
            "tools/common/src",
            "libs/platform/file-uri/src",
            ".target/stilra-host",
            ".cargo",
            "nix",
        ] {
            fs::create_dir_all(root.join(dir))?;
        }

        let checkout = Self(root.clone());
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            ".cargo/config.toml",
            "nix/rust-toolchain.toml",
            "tools/scripts/dev/mold-linker",
            "tools/dev/src/main.rs",
            "libs/platform/file-uri/src/lib.rs",
        ] {
            checkout.edit(file, Duration::from_secs(60))?;
        }

        for script in ["stilra-dev", "lib/tool-run"] {
            let to = root.join("tools/scripts/dev").join(script);
            fs::copy(Path::new(SCRIPTS).join(script), to)?;
        }
        for (path, body) in [
            ("tools/scripts/dev/lib/launcher", LAUNCHER),
            ("tools/scripts/dev/lib/tool-fetch", "#!/bin/sh\nexit 1\n"),
            (
                ".target/stilra-host/stilra-dev",
                "#!/bin/sh\necho \"ran $1\"\n",
            ),
        ] {
            fs::write(root.join(path), body)?;
            fs::set_permissions(root.join(path), fs::Permissions::from_mode(0o755))?;
        }
        Ok(checkout)
    }

    /// Write `file` as if it was edited `ago`.
    fn edit(&self, file: &str, ago: Duration) -> std::io::Result<()> {
        let path = self.0.join(file);
        fs::write(&path, "edited")?;
        fs::File::open(path)?.set_modified(SystemTime::now() - ago)
    }

    fn start(&self, command: &str) -> std::io::Result<Child> {
        Command::new(self.0.join("tools/scripts/dev/stilra-dev"))
            .arg(command)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("STILRA_DEV_BIN")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
    }

    /// One lookup: it must run the existing build, whatever the refresh does.
    fn call(&self) -> std::io::Result<()> {
        let out = self.start("doc-budget")?.wait_with_output()?;
        assert!(out.stdout.ends_with(b"ran doc-budget\n"), "{out:?}");
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        Ok(())
    }

    fn refreshes(&self) -> usize {
        fs::read_to_string(self.0.join("refreshes")).map_or(0, |log| log.lines().count())
    }

    /// Wait until `count` refreshes started and none still holds the lock.
    fn settled(&self, count: usize) {
        let lock = self.0.join(".target/stilra-host/stilra-dev.refresh-lock");
        let idle = || fs::File::open(&lock).is_ok_and(|lock| lock.try_lock().is_ok());
        wait("the refreshes ended", || {
            self.refreshes() >= count && idle()
        });
        assert_eq!(self.refreshes(), count);
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The launcher's `--help` exits 2, which once ended the refresh before it freed its marker: no
/// later edit was ever built.
#[test]
fn every_edit_refreshes_the_tool() -> Outcome {
    let checkout = Checkout::new("edits")?;
    fs::write(checkout.0.join("rebuilds"), "")?;
    checkout.call()?;
    assert!(
        !checkout
            .0
            .join(".target/stilra-host/stilra-dev.refresh-lock")
            .exists()
    );
    for (count, file) in [
        (1, "tools/dev/src/main.rs"),
        (2, "libs/platform/file-uri/src/lib.rs"),
    ] {
        checkout.edit(file, Duration::ZERO)?;
        checkout.call()?;
        checkout.settled(count);
    }
    Ok(())
}

/// A touched source leaves the launcher's binary as it is: one refresh settles it.
#[test]
fn a_refresh_that_keeps_the_binary_is_not_repeated() -> Outcome {
    let checkout = Checkout::new("kept")?;
    checkout.edit("tools/dev/src/main.rs", Duration::ZERO)?;
    checkout.call()?;
    checkout.settled(1);
    checkout.call()?;
    checkout.settled(1);
    fs::write(checkout.0.join("broken"), "")?;
    checkout.edit("tools/dev/src/main.rs", Duration::ZERO)?;
    for count in [2, 3] {
        checkout.call()?;
        checkout.settled(count);
    }
    Ok(())
}

#[test]
fn callers_never_wait_and_share_one_refresh() -> Outcome {
    let checkout = Checkout::new("shared")?;
    checkout.edit("tools/dev/src/main.rs", Duration::ZERO)?;
    fs::write(checkout.0.join("hold"), "")?;
    // The marker an earlier version left behind blocks nothing.
    fs::create_dir(checkout.0.join(".target/stilra-host/stilra-dev.rebuild"))?;
    checkout.call()?;
    wait("a refresh started", || checkout.refreshes() == 1);
    checkout.call()?;
    fs::remove_file(checkout.0.join("hold"))?;
    checkout.settled(1);
    Ok(())
}

/// An older build does not know a rule that its sources now have, so it may not judge the tree.
#[test]
fn a_verdict_comes_from_the_current_sources() -> Outcome {
    let checkout = Checkout::new("verdict")?;
    fs::write(checkout.0.join("rebuilds"), "")?;
    checkout.edit("tools/dev/src/main.rs", Duration::ZERO)?;
    for command in ["lint", "check-lines"] {
        let out = checkout.start(command)?.wait_with_output()?;
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("new build ran {command}\n")
        );
        assert!(out.status.success(), "{out:?}");
    }
    assert_eq!(checkout.refreshes(), 1, "one build serves both");
    Ok(())
}

#[test]
fn a_failed_build_gives_no_verdict() -> Outcome {
    let checkout = Checkout::new("failed")?;
    fs::write(checkout.0.join("broken"), "")?;
    checkout.edit("tools/dev/src/main.rs", Duration::ZERO)?;
    for command in ["gate", "check-docs"] {
        let out = checkout.start(command)?.wait_with_output()?;
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("the build failed"));
    }
    Ok(())
}

#[test]
fn a_verdict_waits_for_a_refresh_that_is_already_running() -> Outcome {
    let checkout = Checkout::new("running")?;
    fs::write(checkout.0.join("rebuilds"), "")?;
    fs::write(checkout.0.join("hold"), "")?;
    checkout.edit("tools/dev/src/main.rs", Duration::ZERO)?;
    checkout.call()?;
    wait("a refresh started", || checkout.refreshes() == 1);
    let lint = checkout.start("lint")?;
    fs::remove_file(checkout.0.join("hold"))?;
    let out = lint.wait_with_output()?;
    assert_eq!(String::from_utf8_lossy(&out.stdout), "new build ran lint\n");
    checkout.settled(1);
    Ok(())
}

#[test]
fn deleted_modules_trigger_refresh_and_missing_workspace_inputs_block_verdicts() -> Outcome {
    let checkout = Checkout::new("deleted")?;
    // Cross a filesystem timestamp tick before unlinking the module.
    let binary = checkout
        .0
        .join(".target/stilra-host/stilra-dev")
        .metadata()?
        .modified()?;
    let clock = checkout.0.join("clock");
    wait("filesystem timestamp advanced", || {
        fs::write(&clock, "").unwrap();
        clock.metadata().unwrap().modified().unwrap() > binary
    });
    fs::remove_file(checkout.0.join("tools/dev/src/main.rs"))?;
    let out = checkout.start("lint")?.wait_with_output()?;
    assert!(out.status.success(), "{out:?}");
    assert_eq!(checkout.refreshes(), 1);

    fs::remove_file(checkout.0.join("Cargo.lock"))?;
    let out = checkout.start("lint")?.wait_with_output()?;
    assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("Cargo.lock"));
    Ok(())
}

#[test]
fn replacement_binary_cannot_hide_a_concurrent_manifest_edit() -> Outcome {
    let checkout = Checkout::new("raced")?;
    fs::write(checkout.0.join("rebuilds"), "")?;
    fs::write(checkout.0.join("hold"), "")?;
    checkout.edit(".cargo/config.toml", Duration::ZERO)?;
    let lint = checkout.start("lint")?;
    wait("a refresh started", || checkout.refreshes() == 1);
    checkout.edit("Cargo.toml", Duration::ZERO)?;
    fs::remove_file(checkout.0.join("hold"))?;
    let out = lint.wait_with_output()?;
    assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("inputs changed during refresh"));

    let retry = checkout.start("lint")?.wait_with_output()?;
    assert!(retry.status.success(), "{retry:?}");
    assert_eq!(retry.stdout, b"new build ran lint\n");
    assert_eq!(checkout.refreshes(), 2);
    Ok(())
}

#[test]
fn bootstrap_and_verdict_reuse_a_fresh_manual_build_without_fetching() -> Outcome {
    let checkout = Checkout::new("manual")?;
    let root = &checkout.0;
    let scripts = root.join("tools/scripts/dev");
    fs::copy(Path::new(SCRIPTS).join("dev"), scripts.join("dev"))?;
    fs::write(
        scripts.join("lib/tool-fetch"),
        "#!/bin/sh\ntouch \"$2/fetched\"\nexit 1\n",
    )?;
    fs::rename(root.join(".target/stilra-host"), root.join(".target/debug"))?;
    let dev = Command::new(scripts.join("dev"))
        .env_remove("STILRA_DEV_BIN")
        .arg("true")
        .output()?;
    assert!(dev.status.success(), "{dev:?}");
    assert_eq!(dev.stdout, b"ran dev\n");

    let verdict = checkout.start("lint")?.wait_with_output()?;
    assert!(verdict.status.success(), "{verdict:?}");
    assert_eq!(verdict.stdout, b"ran lint\n");
    assert_eq!(checkout.refreshes(), 0);
    assert!(!root.join("fetched").exists());
    Ok(())
}
