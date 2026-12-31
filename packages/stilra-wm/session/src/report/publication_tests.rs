#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::Barrier;

#[test]
fn simultaneous_writers_preserve_existing_destinations_and_partials() {
    let dir = std::env::temp_dir().join(format!("publication-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let request = Request {
        kind: Kind::Manual,
        home: &dir,
        logs: &dir,
        config: &dir,
        now: UNIX_EPOCH,
        stamp: "synthetic",
        live: "",
        recording: None,
    };
    let existing = dir.join("stilra-report-synthetic.zip");
    let partial = dir.join("stilra-report-synthetic-2.zip.part");
    let target = dir.join("other");
    fs::write(&existing, b"existing").unwrap();
    fs::write(&target, b"keep").unwrap();
    symlink(&target, &partial).unwrap();
    let dangling = dir.join("stilra-report-synthetic-3.zip");
    symlink(dir.join("missing"), &dangling).unwrap();
    let staged = dir.join("stilra-report-synthetic-4.zip.part");
    fs::write(&staged, b"not ours").unwrap();
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o644)).unwrap();
    let start = Barrier::new(4);
    let paths = std::thread::scope(|scope| {
        let writers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    write(&request)
                })
            })
            .collect();
        writers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(fs::read(&target).unwrap(), b"keep");
    assert_eq!(fs::read(existing).unwrap(), b"existing");
    assert_eq!(fs::read(staged).unwrap(), b"not ours");
    assert!(partial.is_symlink() && dangling.is_symlink());
    let mut names: Vec<_> = paths.into_iter().map(Result::unwrap).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 4);
    for name in names {
        assert_eq!(
            fs::metadata(&name).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            zip::read_all(&fs::read(name).unwrap())
                .iter()
                .any(|(name, _)| name == "report.txt")
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
