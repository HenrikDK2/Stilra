//! Warm-path regression: one complete check under the canonical target lock, reselection when a
//! target alias moves, and a selection change after the scan. The hooks stop each run at the
//! execution or validation boundary, so nothing is built or executed.

use super::{Hooks, files, launch, validate};
use crate::Error;
use crate::inputs::{self, Env, digest, identity};
use crate::json::Json;
use crate::py;
use std::fs::{self, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

fn bytes(path: &Path) -> Vec<u8> {
    path.as_os_str().as_encoded_bytes().to_vec()
}

fn locked(directory: &Path) -> bool {
    let path = directory.join(".stilra-launchers/lock");
    if !path.exists() {
        return false;
    }
    let file = OpenOptions::new().append(true).open(&path).unwrap();
    match file.try_lock() {
        Ok(()) => {
            file.unlock().unwrap();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(error)) => panic!("{error}"),
    }
}

fn point(alias: &Path, destination: &Path) {
    let _ignored = fs::remove_file(alias);
    std::os::unix::fs::symlink(destination, alias).unwrap();
}

struct Case {
    base: PathBuf,
    root: Vec<u8>,
    target: PathBuf,
    other: PathBuf,
    alias: PathBuf,
    environment: Env,
    saved: Json,
}

impl Case {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "stilra-launcher-warm-{name}-{}",
            std::process::id()
        ));
        let _ignored = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let base = fs::canonicalize(&base).unwrap();
        let (root, target, other) = (base.join("root"), base.join("target"), base.join("A"));
        fs::create_dir_all(target.join("stilra-host")).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::create_dir_all(&root).unwrap();
        let (marker, binary) = (
            root.join("Cargo.toml"),
            target.join("stilra-host/stilra-dev"),
        );
        fs::write(&marker, "marker").unwrap();
        fs::write(&binary, "binary").unwrap();
        let alias = base.join("alias");
        point(&alias, &target);
        let mut environment = Env(vec![]);
        environment.set("PATH", b"/usr/bin:/bin".to_vec());
        environment.set("PWD", bytes(&root));
        environment.set("OLDPWD", bytes(&base));
        let mut saved = Json::obj();
        saved.set("tool", Json::str("dev"));
        saved.set("version", Json::Int(inputs::VERSION));
        saved.set("root", Json::str(bytes(&root)));
        saved.set("target", Json::str(bytes(&target)));
        saved.set("build_directory", Json::str(bytes(&target)));
        saved.set("eligible", Json::Bool(true));
        let file = |path: &Path| {
            (
                bytes(path),
                Json::Arr(vec![identity(&bytes(path)).unwrap()]),
            )
        };
        saved.set("files", Json::Obj(vec![file(&marker)]));
        let listing = Json::strs(py::listdir(&bytes(&root)).unwrap());
        let directory = (
            bytes(&root),
            Json::Arr(vec![identity(&bytes(&root)).unwrap(), listing]),
        );
        saved.set("directories", Json::Obj(vec![directory]));
        saved.set("absent", Json::Arr(vec![]));
        let record = Json::Arr(vec![
            Json::str(bytes(&binary)),
            identity(&bytes(&binary)).unwrap(),
        ]);
        saved.set("binary", record);
        let mut case = Self {
            base,
            root: bytes(&root),
            target,
            other,
            alias,
            environment,
            saved,
        };
        case.rebase();
        assert!(inputs::current(
            &case.saved,
            &case.root,
            "dev",
            &case.environment
        ));
        case
    }

    /// Rebase the stamp's environment digest and routes on the current process environment.
    fn rebase(&mut self) {
        self.saved
            .set("environment", Json::str(digest(&self.environment.json())));
        self.saved
            .set("routes", inputs::routes(&self.root, &self.environment));
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.base);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Warm,
    Stale,
    Alias,
}

struct Probe<'a> {
    case: &'a Case,
    mode: Mode,
    full_checks: u32,
    executed: bool,
    reselected: bool,
}

fn stopped() -> Error {
    Error::Fail("stopped".into())
}

impl Hooks for Probe<'_> {
    fn read_json(&mut self, _path: &[u8]) -> Json {
        self.case.saved.clone()
    }

    fn current(&mut self, saved: &Json, root: &[u8], tool: &str, environment: &Env) -> bool {
        self.full_checks += 1;
        let held = if self.mode == Mode::Alias {
            &self.case.other
        } else {
            &self.case.target
        };
        assert!(
            locked(held),
            "the full check ran without the canonical lock"
        );
        let result = inputs::current(saved, root, tool, environment);
        assert_eq!(result, self.mode != Mode::Stale);
        result
    }

    fn lock(
        &mut self,
        held: &mut Vec<std::fs::File>,
        directories: &[Vec<u8>],
    ) -> Result<Vec<Vec<u8>>, Error> {
        if self.mode != Mode::Alias {
            return files::lock(held, directories);
        }
        point(&self.case.alias, &self.case.other);
        let selected = files::lock(held, directories)?;
        assert!(selected == vec![bytes(&self.case.other)] && locked(&self.case.other));
        point(&self.case.alias, &self.case.target);
        Ok(selected)
    }

    fn execute(&mut self, binary: &[u8], arguments: &[Vec<u8>]) -> Error {
        assert!(self.mode != Mode::Stale, "stale input reached execution");
        assert_eq!(self.full_checks, 1);
        assert!(arguments.is_empty() && binary == files::binary_of(&self.case.saved));
        assert!(locked(&self.case.target) && !locked(&self.case.other));
        if self.mode == Mode::Alias {
            assert!(
                self.reselected,
                "execution preceded canonical lock reselection"
            );
        }
        self.executed = true;
        stopped()
    }

    fn validate(
        &mut self,
        root: &[u8],
        tool: &str,
        environment: &Env,
        held: &mut Vec<std::fs::File>,
    ) -> Result<Vec<u8>, Error> {
        assert!(
            self.mode != Mode::Warm,
            "eligible explicit target entered Cargo validation"
        );
        assert!(root == self.case.root && tool == "dev" && *environment == self.case.environment);
        assert!(!locked(&self.case.other) && !locked(&self.case.target));
        self.reselected = true;
        if self.mode == Mode::Stale {
            return Err(stopped());
        }
        let alias = bytes(&self.case.alias);
        let selected = files::lock(held, &[alias.clone(), alias])?;
        assert!(selected == vec![bytes(&self.case.target)]);
        assert!(locked(&self.case.target) && !locked(&self.case.other));
        Ok(files::binary_of(&self.case.saved).to_vec())
    }
}

fn run(case: &Case, mode: Mode) {
    let mut probe = Probe {
        case,
        mode,
        full_checks: 0,
        executed: false,
        reselected: false,
    };
    let result = launch(&mut probe, &case.root, "dev", &case.environment, &[]);
    assert!(matches!(result, Err(Error::Fail(ref text)) if text == "stopped"));
    assert_eq!(probe.full_checks, 1);
    assert_eq!(probe.executed, mode != Mode::Stale);
    assert_eq!(probe.reselected, mode != Mode::Warm);
    assert!(!locked(&case.target) && !locked(&case.other));
}

#[test]
fn eligible_target_runs_one_full_check_under_the_canonical_lock() {
    let mut case = Case::new("scenarios");
    run(&case, Mode::Warm);
    let binary = case.saved.get("binary").cloned().unwrap();
    let path = binary.as_arr().unwrap()[0].clone();
    case.saved
        .set("binary", Json::Arr(vec![path, Json::Arr(vec![])]));
    run(&case, Mode::Stale);
    case.saved.set("binary", binary);
    let alias = bytes(&case.alias);
    case.environment.set("CARGO_TARGET_DIR", alias.clone());
    case.saved.set("target", Json::str(&alias));
    case.saved.set("build_directory", Json::str(&alias));
    case.rebase();
    // The current schema and full inventory must pass before introducing B -> A -> B.
    assert!(inputs::current(
        &case.saved,
        &case.root,
        "dev",
        &case.environment
    ));
    run(&case, Mode::Alias);
}

struct Moving<'a> {
    case: &'a Case,
    swap: bool,
}

impl Hooks for Moving<'_> {
    fn topology(&mut self, _root: &[u8], _environment: &Env) -> Result<Vec<Vec<u8>>, Error> {
        let alias = bytes(&self.case.alias);
        Ok(vec![alias.clone(), alias])
    }

    fn read_json(&mut self, _path: &[u8]) -> Json {
        self.case.saved.clone()
    }

    fn current(&mut self, saved: &Json, root: &[u8], tool: &str, environment: &Env) -> bool {
        if self.swap {
            assert!(locked(&self.case.target) && inputs::current(saved, root, tool, environment));
            point(&self.case.alias, &self.case.other);
            return true;
        }
        inputs::current(saved, root, tool, environment)
    }
}

#[test]
fn selection_moved_after_the_scan_is_denied_then_accepted_once_stable() {
    let mut case = Case::new("cached");
    let alias = bytes(&case.alias);
    case.environment.set("CARGO_TARGET_DIR", alias.clone());
    case.saved.set("target", Json::str(&alias));
    case.saved.set("build_directory", Json::str(&alias));
    case.rebase();
    let mut moving = Moving {
        case: &case,
        swap: true,
    };
    let mut held = Vec::new();
    let denied = validate(&mut moving, &case.root, "dev", &case.environment, &mut held);
    assert!(matches!(denied, Err(Error::Changed)));
    drop(held);
    assert!(!locked(&case.target) && !locked(&case.other));
    point(&case.alias, &case.target);
    let mut stable = Moving {
        case: &case,
        swap: false,
    };
    let mut held = Vec::new();
    let binary = validate(&mut stable, &case.root, "dev", &case.environment, &mut held);
    assert_eq!(binary.ok().as_deref(), Some(files::binary_of(&case.saved)));
    assert!(locked(&case.target));
}

mod identity;
