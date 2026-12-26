//! The seed-target wrapper builds the tool outside the worktree target and preserves overrides.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use stilra_tool_common::testing::TempDir;

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = TempDir::new("seed-wrapper");
        let root = fs::canonicalize(temp.path()).unwrap();
        let wrapper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/dev/seed-target");

        for tree in ["primary", "worktree"] {
            fs::create_dir_all(root.join(tree).join("tools/scripts/dev")).unwrap();
            fs::copy(
                &wrapper,
                root.join(tree).join("tools/scripts/dev/seed-target"),
            )
            .unwrap();
        }

        fs::create_dir_all(root.join("primary/.git")).unwrap();
        fs::write(root.join("worktree/.git"), "gitdir: fixture\n").unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        symlink(
            env!("CARGO_BIN_EXE_launch-fixture-seed-cargo"),
            root.join("bin/cargo"),
        )
        .unwrap();
        Self { _temp: temp, root }
    }

    fn cargo_log(&self) -> PathBuf {
        self.root.join("cargo.log")
    }

    fn tool_log(&self) -> PathBuf {
        self.root.join("tool.log")
    }

    fn tools_target(&self) -> PathBuf {
        self.root.join("tool target")
    }

    /// Runs `wrapper` (relative to `tree`'s root) from `cwd` with the fixture environment.
    fn run(&self, cwd: &str, wrapper: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let mut command = Command::new(self.root.join(wrapper));
        command
            .args(args)
            .current_dir(self.root.join(cwd))
            .env("PATH", path)
            .env(
                "SEED_TEST_TOOL",
                env!("CARGO_BIN_EXE_launch-fixture-seed-tool"),
            )
            .env("SEED_CARGO_LOG", self.cargo_log())
            .env("SEED_TOOL_LOG", self.tool_log())
            .env("STILRA_TOOLS_TARGET", self.tools_target());

        for name in [
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_TARGET_DIR",
            "CARGO_BUILD_BUILD_DIR",
            "WM_COLD_TARGET",
            "STILRA_LAUNCH_BIN",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "SEED_TEST_STATUS",
            "SEED_CARGO_STATUS",
        ] {
            command.env_remove(name);
        }

        command.envs(env.iter().copied()).output().unwrap()
    }

    fn tool_call(&self) -> Vec<String> {
        let bytes = fs::read(self.tool_log()).unwrap();
        let mut parts: Vec<String> = bytes
            .split(|b| *b == 0)
            .map(|part| String::from_utf8(part.to_vec()).unwrap())
            .collect();
        assert_eq!(parts.pop().as_deref(), Some(""), "NUL-terminated log");
        parts
    }
}

const WORKTREE_WRAPPER: &str = "worktree/tools/scripts/dev/seed-target";
const PRIMARY_WRAPPER: &str = "primary/tools/scripts/dev/seed-target";

#[test]
fn worktree_builds_outside_target_and_passes_arguments_through() {
    let fixture = Fixture::new();
    let out = fixture.run(
        "worktree",
        WORKTREE_WRAPPER,
        &["argument with spaces", ""],
        &[],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cargo = fs::read_to_string(fixture.cargo_log()).unwrap();
    let cargo: Vec<&str> = cargo.lines().collect();
    let worktree = fixture.root.join("worktree");
    assert_eq!(
        cargo,
        [
            worktree.to_str().unwrap(),
            fixture.tools_target().to_str().unwrap()
        ]
    );
    // The build override must not leak to the tool or the Rust seed would itself become a no-op.
    let call = fixture.tool_call();
    assert_eq!(
        call,
        [
            worktree.to_str().unwrap(),
            "unset",
            "seed-target",
            "argument with spaces",
            ""
        ]
    );
}

#[test]
fn primary_wrapper_keeps_the_callers_working_directory() {
    let fixture = Fixture::new();
    let out = fixture.run("worktree", PRIMARY_WRAPPER, &[], &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cargo = fs::read_to_string(fixture.cargo_log()).unwrap();
    assert!(
        cargo.starts_with(fixture.root.join("primary").to_str().unwrap()),
        "{cargo}"
    );
    assert_eq!(
        fixture.tool_call()[0],
        fixture.root.join("worktree").to_str().unwrap()
    );
}

#[test]
fn explicit_binary_wins_and_its_status_propagates() {
    let fixture = Fixture::new();
    let tool = env!("CARGO_BIN_EXE_launch-fixture-seed-tool");
    let env = [
        ("CARGO_TARGET_DIR", "private"),
        ("STILRA_LAUNCH_BIN", tool),
        ("SEED_TEST_STATUS", "37"),
    ];
    let out = fixture.run("primary", PRIMARY_WRAPPER, &["explicit override"], &env);
    assert_eq!(out.status.code(), Some(37));
    assert!(!fixture.cargo_log().exists());
    let call = fixture.tool_call();
    assert_eq!(&call[1..], ["private", "seed-target", "explicit override"]);
}

#[test]
fn failed_bootstrap_is_fail_soft_and_never_runs_an_older_tool() {
    let fixture = Fixture::new();
    let out = fixture.run(
        "worktree",
        WORKTREE_WRAPPER,
        &[],
        &[("SEED_CARGO_STATUS", "43")],
    );
    assert!(out.status.success());
    assert!(!fixture.tool_log().exists());
    assert!(String::from_utf8_lossy(&out.stderr).contains("stilra-launch did not build"));
}

#[test]
fn checkout_relative_linkers_skip_bootstrap_without_masking_explicit_tools() {
    let fixture = Fixture::new();
    let config = fixture.root.join("worktree/.cargo/config.toml");
    fs::create_dir(config.parent().unwrap()).unwrap();
    for linker in [r#""tools/scripts/dev/mold-linker""#, "'other/tool'"] {
        fs::write(&config, format!("[target.x]\n linker = {linker}\n")).unwrap();
        let out = fixture.run("worktree", WORKTREE_WRAPPER, &[], &[]);
        assert!(out.status.success());
        assert!(!fixture.cargo_log().exists() && !fixture.tool_log().exists());
    }

    let tool = env!("CARGO_BIN_EXE_launch-fixture-seed-tool");
    let out = fixture.run(
        "worktree",
        WORKTREE_WRAPPER,
        &[],
        &[("STILRA_LAUNCH_BIN", tool)],
    );
    assert!(out.status.success() && fixture.tool_log().exists());
    assert!(!fixture.cargo_log().exists());

    fs::write(config, "[target.x]\nlinker = '/usr/bin/cc'\n").unwrap();
    let out = fixture.run("worktree", WORKTREE_WRAPPER, &[], &[]);
    assert!(out.status.success() && fixture.cargo_log().exists());
}
