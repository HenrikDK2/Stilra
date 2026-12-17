//! Per-test worktrees and bounded child processes for cloud Nix preparation.

use crate::launch_case::{LaunchCase, Spawned};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use stilra_tool_common::json::Json;

pub fn path_a() -> String {
    format!("/nix/store/{}-input-a-source", "0".repeat(32))
}

pub fn path_b() -> String {
    format!("/nix/store/{}-input-b-source", "1".repeat(32))
}

pub fn path_source() -> String {
    format!("/nix/store/{}-fixture-source", "2".repeat(32))
}

pub fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths
}

/// What one invocation of the preparation command does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Main,
    Key,
    Configure,
}

pub struct PreparationCase {
    pub case: LaunchCase,
    pub stamp: PathBuf,
}

impl PreparationCase {
    pub fn new() -> Self {
        let case = LaunchCase::new("stilra-nix-prep-");
        case.write("flake.nix", "fixture flake\n");
        let node = |rev: &str| {
            let locked = Json::Obj(
                [
                    ("type", "github"),
                    ("owner", "fixture"),
                    ("repo", rev),
                    ("rev", rev),
                    ("narHash", &format!("hash-{rev}")),
                ]
                .map(|(key, value)| (key.to_string(), Json::Str(value.to_string())))
                .to_vec(),
            );
            (rev.to_string(), Json::Obj(vec![("locked".into(), locked)]))
        };
        let lock = Json::Obj(vec![(
            "nodes".into(),
            Json::Obj(vec![node("a"), node("b")]),
        )]);
        case.write("flake.lock", &lock.write());
        case.write("nix/a.nix", "1");
        case.write("nix/b.nix", "23");
        case.write("proxy-ca", "fixture CA\n");
        let valid = Json::Arr([path_a(), path_b()].map(Json::Str).to_vec());
        case.write(
            "state.json",
            &Json::Obj(vec![("valid".into(), valid)]).write(),
        );
        fs::create_dir(case.path("bin")).unwrap();
        for name in ["nix", "nix-store", "git"] {
            symlink(
                env!("CARGO_BIN_EXE_launch-fixture-prep-nix"),
                case.path(&format!("bin/{name}")),
            )
            .unwrap();
        }
        let stamp = case.path(".target/dev-env/cloud-nix-prep.stamp");

        Self { case, stamp }
    }

    pub fn write(&self, name: &str, contents: &str) -> PathBuf {
        self.case.write(name, contents)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.case.path(name)
    }

    pub fn events(&self) -> Vec<Json> {
        self.case.events()
    }

    pub fn start(&self, mode: &str, action: Action) -> Spawned {
        let fault = match mode {
            "key-read-fails" => "open",
            "key-walk-fails" => "iterdir",
            "replace-fails" => "replace",
            _ => "",
        };
        let path = std::env::var("PATH").unwrap_or_default();
        let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-launch"));
        command
            .arg("cloud-nix-prep")
            .args(match action {
                Action::Main => &[][..],
                Action::Key => &["--print-key"],
                Action::Configure => &["--configure-only"],
            })
            .current_dir(self.case.root.path())
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("XDG_CONFIG_HOME", self.path(".config"))
            .env("STILRA_NIX_PREP_ROOT", self.case.root.path())
            .env("STILRA_NIX_PREP_CA", self.path("proxy-ca"))
            .env("STILRA_NIX_PREP_FAULT", fault)
            .env("PREP_TEST_ROOT", self.case.root.path())
            .env("PREP_TEST_MODE", mode);
        self.case.spawn(command)
    }

    pub fn finish(&self, child: Spawned) -> Output {
        self.case.finish(
            child,
            Duration::from_secs(5),
            "preparation fixture retained a lock",
        )
    }

    pub fn invoke(&self, mode: &str, action: Action) -> Output {
        self.finish(self.start(mode, action))
    }

    /// Runs to a zero exit and returns the trimmed standard output.
    pub fn success(&self, action: Action) -> String {
        let output = self.invoke("normal", action);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Calls whose first words are `prefix`.
    pub fn count(&self, prefix: &[&str]) -> usize {
        self.events()
            .iter()
            .filter(|event| strings(event).starts_with(&to_owned(prefix)))
            .count()
    }

    pub fn await_build(&self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if self.count(&["nix", "build"]) > 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("fixture did not reach dry-run");
    }

    fn edit_valid(&self, change: impl FnOnce(&mut Vec<String>)) {
        let file = self.path("state.json");
        let state = Json::parse(&fs::read_to_string(&file).unwrap()).unwrap();
        let mut valid: Vec<String> = state
            .get("valid")
            .items()
            .iter()
            .map(|item| item.as_str().unwrap().to_string())
            .collect();
        change(&mut valid);
        let revisions = state.get("revisions").clone();
        let mut fields = vec![(
            "valid".to_string(),
            Json::Arr(valid.into_iter().map(Json::Str).collect()),
        )];
        if revisions != Json::Null {
            fields.push(("revisions".into(), revisions));
        }
        fs::write(file, Json::Obj(fields).write()).unwrap();
    }

    pub fn remove_store_path(&self, path: &str) {
        self.edit_valid(|valid| {
            let at = valid.iter().position(|item| item == path).unwrap();
            valid.remove(at);
        });
    }

    pub fn add_store_path(&self, path: &str) {
        self.edit_valid(|valid| {
            valid.push(path.to_string());
            valid.sort();
            valid.dedup();
        });
    }

    pub fn assert_store_path(&self, path: &str) {
        let state = Json::parse(&fs::read_to_string(self.path("state.json")).unwrap()).unwrap();
        let found = state
            .get("valid")
            .items()
            .iter()
            .any(|i| i.as_str() == Some(path));
        assert!(found, "{path} is not in the fixture store");
    }

    pub fn manifest(&self) -> Json {
        let text = fs::read_to_string(&self.stamp)
            .unwrap_or_else(|error| panic!("missing versioned completion manifest: {error}"));
        Json::parse(&text)
            .unwrap_or_else(|error| panic!("missing versioned completion manifest: {error}"))
    }

    pub fn manifest_paths(&self) -> Vec<String> {
        strings(self.manifest().get("paths"))
    }
}

pub fn to_owned(words: &[&str]) -> Vec<String> {
    words.iter().map(ToString::to_string).collect()
}

/// The strings of a JSON array.
pub fn strings(value: &Json) -> Vec<String> {
    value
        .items()
        .iter()
        .map(|item| item.as_str().unwrap().to_string())
        .collect()
}
