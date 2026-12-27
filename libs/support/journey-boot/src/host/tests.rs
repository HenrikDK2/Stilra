use super::{CaseDir, copy_executables};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use stilra_test::Sandbox;

const CHILD_ROOT: &str = "STILRA_CASE_DIR_TEST_ROOT";

struct Repo(Sandbox);

impl Repo {
    fn new() -> Self {
        Self(Sandbox::new("stilra-case-dir"))
    }
}

fn populate(dir: &CaseDir) {
    for (path, contents) in [
        (dir.root.join("report.json"), b"{\"owner\":1}".as_slice()),
        (dir.home.join("config/stilra/config"), b"original config"),
        (
            dir.home.join("data/applications/owner.desktop"),
            b"original entry",
        ),
        (dir.home.join("state/owner"), b"original state"),
        (dir.home.join("cache/owner"), b"original cache"),
        (dir.runtime.join("owner"), b"\x00\xffruntime bytes"),
        (dir.logs.join("stderr.log"), b"original failure evidence\n"),
    ] {
        fs::write(path, contents).expect("write owner evidence");
    }
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root).expect("read case tree") {
        let path = entry.expect("case entry").path();
        if path.is_dir() {
            files.extend(snapshot(&path));
        } else {
            files.insert(path.clone(), fs::read(path).expect("read case contents"));
        }
    }
    files
}

fn assert_busy(repo: &Path) {
    let Err(error) = CaseDir::create(repo, "same-case") else {
        panic!("a competing owner replaced the active case");
    };
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    assert!(error.to_string().contains("same-case"));
    assert!(error.to_string().contains(&repo.display().to_string()));
}

fn child(repo: &Path, test: &str) {
    let mut child = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", &format!("host::tests::{test}"), "--nocapture"])
        .env(CHILD_ROOT, repo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start contender");
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("contender did not finish promptly: {result:?}");
            }
        }
    }
    let output = child.wait_with_output().expect("collect contender output");
    assert!(
        output.status.success(),
        "contender failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// Risk: a second owner in the same process deletes the first owner's live files.
#[test]
fn concurrent_owner_preserves_every_file() {
    let repo = Repo::new();
    let first = CaseDir::create(repo.0.path(), "same-case").expect("first owner");
    populate(&first);
    let before = snapshot(&first.root);
    let inode = fs::metadata(&first.root).unwrap().ino();
    assert_busy(repo.0.path());
    assert_eq!(snapshot(&first.root), before);
    assert_eq!(fs::metadata(&first.root).unwrap().ino(), inode);
    assert_eq!(
        fs::metadata(&first.runtime).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

// Risk: process-local exclusion misses an independent harness using the same evidence path.
#[test]
fn concurrent_process_preserves_every_file() {
    if let Some(repo) = std::env::var_os(CHILD_ROOT) {
        let repo = Path::new(&repo);
        assert_busy(repo);
        fs::write(repo.join("child-observed-contention"), b"busy").unwrap();
        return;
    }
    let repo = Repo::new();
    let first = CaseDir::create(repo.0.path(), "same-case").expect("first owner");
    populate(&first);
    let before = snapshot(&first.root);
    child(repo.0.path(), "concurrent_process_preserves_every_file");
    assert_eq!(
        fs::read(repo.0.join("child-observed-contention")).unwrap(),
        b"busy"
    );
    assert_eq!(snapshot(&first.root), before);
}

// Risk: a global lease unnecessarily prevents independent case fixtures from running.
#[test]
fn independent_names_have_independent_leases() {
    let repo = Repo::new();
    let first = CaseDir::create(repo.0.path(), "same-case").unwrap();
    populate(&first);
    let before = snapshot(&first.root);
    let second = CaseDir::create(repo.0.path(), "other-case").unwrap();
    assert_ne!(first.root, second.root);
    assert_eq!(snapshot(&first.root), before);
    assert_busy(repo.0.path());
}

// Risk: inherited descriptors retain a finished lease, or sidecar replacement splits its inode.
#[test]
fn drop_releases_lease_and_retains_sidecar_inode() {
    let repo = Repo::new();
    let first = CaseDir::create(repo.0.path(), "same-case").unwrap();
    populate(&first);
    let root = first.root.clone();
    let before = snapshot(&root);
    let sidecar = repo.0.join(".target/journey-boot-locks/same-case.lock");
    let inode = fs::metadata(&sidecar).unwrap().ino();
    let inherited = first._lease.0.try_clone().unwrap();
    drop(first);
    assert_eq!(snapshot(&root), before);
    let next = CaseDir::create(repo.0.path(), "same-case").unwrap();
    assert_eq!(next.root, root);
    assert!(snapshot(&next.root).is_empty());
    assert_eq!(fs::metadata(sidecar).unwrap().ino(), inode);
    drop(inherited);
    assert_busy(repo.0.path());
}

// Risk: a failure while preparing the tree retains a lease and prevents a repaired retry.
#[test]
fn constructor_failure_releases_lease() {
    let repo = Repo::new();
    let root = repo.0.join(".target/journey-boot/same-case");
    fs::create_dir_all(root.parent().unwrap()).unwrap();
    fs::write(&root, b"directory obstruction").unwrap();
    assert!(CaseDir::create(repo.0.path(), "same-case").is_err());
    fs::remove_file(&root).unwrap();
    let repaired = CaseDir::create(repo.0.path(), "same-case").unwrap();
    assert_eq!(repaired.root, root);
}

// Risk: a caller's failed preparation leaves a lease held after its CaseDir goes out of scope.
#[test]
fn caller_preparation_failure_releases_lease() {
    fn prepare(repo: &Path, inherited: &mut Option<fs::File>) -> io::Result<()> {
        let dir = CaseDir::create(repo, "same-case")?;
        *inherited = Some(dir._lease.0.try_clone()?);
        fs::read(dir.home.join("missing-input"))?;
        Ok(())
    }
    let repo = Repo::new();
    let mut inherited = None;
    assert_eq!(
        prepare(repo.0.path(), &mut inherited).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    let repaired = CaseDir::create(repo.0.path(), "same-case").unwrap();
    assert!(repaired.logs.is_dir());
    drop(inherited);
    assert_busy(repo.0.path());
}

// Risk: relying on Rust destructors or PID cleanup prevents recovery after abrupt process exit.
#[test]
fn process_exit_releases_lease() {
    if let Some(repo) = std::env::var_os(CHILD_ROOT) {
        let dir = CaseDir::create(Path::new(&repo), "same-case").unwrap();
        fs::write(dir.logs.join("before-exit"), b"owned by child").unwrap();
        std::process::exit(0);
    }
    let repo = Repo::new();
    child(repo.0.path(), "process_exit_releases_lease");
    let marker = repo
        .0
        .join(".target/journey-boot/same-case/logs/before-exit");
    assert_eq!(fs::read(&marker).unwrap(), b"owned by child");
    let next = CaseDir::create(repo.0.path(), "same-case").unwrap();
    assert!(!marker.exists());
    assert!(next.logs.is_dir());
}

// Risk: path-like names make otherwise distinct leases protect overlapping removable trees.
#[test]
fn case_names_are_single_components() {
    let repo = Repo::new();
    let first = CaseDir::create(repo.0.path(), "same-case").unwrap();
    populate(&first);
    let before = snapshot(&first.root);
    for name in [
        "",
        ".",
        "..",
        "same-case/nested",
        "../same-case",
        "/absolute",
        "same-case/",
    ] {
        let Err(error) = CaseDir::create(repo.0.path(), name) else {
            panic!("accepted path-like case name {name:?}");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
    }
    assert_eq!(snapshot(&first.root), before);
}

fn executable(path: &Path, contents: &str) {
    fs::write(path, contents).expect("write binary");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mark executable");
}

/// A dangling link is listed but cannot be opened, like a binary Cargo is replacing.
#[test]
fn a_binary_replaced_during_the_copy_is_copied() {
    let repo = Repo::new();
    let (from, to) = (repo.0.join("from"), repo.0.join("to"));
    fs::create_dir(&from).expect("create source");
    executable(&from.join("steady"), "steady");
    // A rebuild removes this one until it ends, long after the copy gives up.
    std::os::unix::fs::symlink("/nonexistent", from.join("steady.d")).expect("link");
    // The test build links these alone and may take its time; no session runs them.
    for tool in ["launch-fixture-cargo", "stilra-launch"] {
        std::os::unix::fs::symlink("/nonexistent", from.join(tool)).expect("link");
    }
    fs::write(from.join(".cargo-lock"), "not executable").expect("write lock");
    let late = repo.0.join("late");
    std::os::unix::fs::symlink(&late, from.join("replaced")).expect("link");
    let linker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        let ready = late.with_extension("tmp");
        executable(&ready, "new");
        fs::rename(ready, late).expect("publish binary");
    });
    copy_executables(&from, &to, super::REPLACED).expect("copy during a replacement");
    linker.join().expect("linker thread");
    let copied: Vec<_> = snapshot(&to).into_values().collect();
    assert_eq!(copied, [b"new".to_vec(), b"steady".to_vec()]);
    let mode = fs::metadata(to.join("replaced")).expect("copy").mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn a_binary_that_stays_missing_is_named() {
    let repo = Repo::new();
    let from = repo.0.join("from");
    fs::create_dir(&from).expect("create source");
    std::os::unix::fs::symlink("/nonexistent", from.join("lost")).expect("link");
    let error = copy_executables(&from, &repo.0.join("to"), Duration::from_millis(50))
        .expect_err("a lost binary");
    assert!(error.to_string().contains("from/lost: "), "{error}");
}

#[test]
fn selected_snapshot_omits_unused_examples_and_cleans_up() {
    let repo = Sandbox::new("selected-snapshot");
    let bin = repo.create_dir("bin");
    fs::create_dir(bin.join("examples")).unwrap();
    for file in ["wm", "examples/flow-client"] {
        fs::write(bin.join(file), file).unwrap();
        fs::set_permissions(bin.join(file), fs::Permissions::from_mode(0o700)).unwrap();
    }

    let mut host = super::Host {
        repo: repo.path().to_owned(),
        binaries: bin.clone(),
        uid: 1,
        user: "test".into(),
        path: String::new(),
        mesa: PathBuf::new(),
        passthrough: Vec::new(),
        fonts: None,
        shell: PathBuf::new(),
        env: PathBuf::new(),
    };
    for examples in [false, true] {
        host.binaries = bin.clone();
        let guard = host.snapshot_selected(examples).unwrap();
        assert_eq!(fs::read(host.binaries.join("wm")).unwrap(), b"wm");
        assert_eq!(
            host.binaries.join("examples/flow-client").is_file(),
            examples
        );
        drop(guard);
        assert!(!host.binaries.exists());
    }
}
