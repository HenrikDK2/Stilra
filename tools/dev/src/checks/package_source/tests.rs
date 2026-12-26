//! Fixture isolation and timing diagnostics must expose costs without changing proof results.

use super::assertions::check_identities;
use super::fixtures::{clone_tree, replace, source_entries, unlisted_dependency};
use super::graphs::materialize;
use super::timing::{PACKAGES, Timer};
use crate::common::json::Json;
use crate::common::testing::TempDir;
use std::cell::RefCell;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Sink(Rc<RefCell<(Vec<u8>, usize)>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.borrow_mut().1 += 1;
        Ok(())
    }
}

struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

fn rows(sink: &Sink) -> Vec<Json> {
    let text = String::from_utf8(sink.0.borrow().0.clone()).unwrap();

    text.lines()
        .map(|line| Json::parse(line.strip_prefix("package-source-timing: ").unwrap()).unwrap())
        .collect()
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn base(directory: &TempDir, mode_bits: u32) -> std::path::PathBuf {
    let source = directory.write("base/nested/script", b"original");
    fs::set_permissions(&source, fs::Permissions::from_mode(mode_bits)).unwrap();

    directory.join("base")
}

#[test]
fn inventory_rejects_missing_and_unreviewed_packages() {
    let missing: Vec<&str> = PACKAGES
        .iter()
        .copied()
        .filter(|name| *name != "files")
        .collect();
    let extra: Vec<&str> = PACKAGES.iter().copied().chain(["unexpected"]).collect();

    for names in [missing, extra] {
        let packages = Json::Obj(
            names
                .iter()
                .map(|n| ((*n).to_string(), Json::Null))
                .collect(),
        );
        let baseline = Json::Obj(vec![
            ("success".into(), Json::Bool(true)),
            (
                "value".into(),
                Json::Obj(vec![("packages".into(), packages)]),
            ),
        ]);
        let error = check_identities(&Json::Obj(vec![("baseline".into(), baseline)])).unwrap_err();

        assert!(error.contains("component inventory changed"), "{error}");
    }
}

#[test]
fn clones_keep_links_and_isolate_replacements() {
    let directory = TempDir::new("source-clones");
    let base = base(&directory, 0o755);
    symlink("nested", base.join("alias")).unwrap();
    symlink("missing", base.join("dangling")).unwrap();
    let entries = source_entries(&base).unwrap();
    let (first, second) = (directory.join("first"), directory.join("second"));
    clone_tree(&entries, &first, false).unwrap();
    clone_tree(&entries, &second, false).unwrap();

    assert_eq!(
        fs::metadata(first.join("nested/script")).unwrap().ino(),
        fs::metadata(base.join("nested/script")).unwrap().ino()
    );
    replace(&first.join("nested/script"), b"edited").unwrap();
    assert_eq!(fs::read(first.join("nested/script")).unwrap(), b"edited");

    for root in [&base, &second] {
        assert_eq!(fs::read(root.join("nested/script")).unwrap(), b"original");
        assert_eq!(mode(&root.join("nested/script")), 0o755);
        assert_eq!(
            fs::read_link(root.join("alias")).unwrap(),
            Path::new("nested")
        );
        assert_eq!(
            fs::read_link(root.join("dangling")).unwrap(),
            Path::new("missing")
        );
    }
}

#[test]
fn unlisted_dependency_rejects_an_existing_crate_before_writing() {
    let directory = TempDir::new("source-unlisted");
    let manifest = directory.write("base/nix/unlisted-crate/Cargo.toml", b"existing");
    let target = directory.join("case");
    clone_tree(
        &source_entries(&directory.join("base")).unwrap(),
        &target,
        false,
    )
    .unwrap();

    let error = unlisted_dependency(&target).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(manifest).unwrap(), b"existing");
}

#[test]
fn graph_copy_is_writable_and_independent() {
    let directory = TempDir::new("source-graph");
    let base = base(&directory, 0o555);
    symlink("nested/script", base.join("link")).unwrap();
    let target = directory.join("graph");
    materialize(&base, &target).unwrap();
    let script = target.join("nested/script");

    assert_ne!(
        fs::metadata(&script).unwrap().ino(),
        fs::metadata(base.join("nested/script")).unwrap().ino()
    );
    assert_eq!(mode(&script), 0o755);
    assert_eq!(mode(&target.join("nested")), 0o755);
    assert_eq!(
        fs::read_link(target.join("link")).unwrap(),
        Path::new("nested/script")
    );
    fs::write(&script, b"patched").unwrap();
    assert_eq!(fs::read(base.join("nested/script")).unwrap(), b"original");
    assert_eq!(mode(&base.join("nested/script")), 0o555);
}

#[test]
fn success_flushes_numeric_duration_and_fixed_fields() {
    let sink = Sink::default();
    let mut timer = Timer::new(Box::new(sink.clone()));
    timer.enter("materialize", "files");
    timer.finish(2.0, true);

    assert_eq!(sink.0.borrow().1, 1);
    assert_eq!(
        rows(&sink)[0].write(),
        r#"{"phase":"materialize","component":"files","parent":null,"includes_children":false,"seconds":2,"success":true}"#
    );
}

#[test]
fn nested_failure_marks_inclusive_parent() {
    let sink = Sink::default();
    let mut timer = Timer::new(Box::new(sink.clone()));
    timer.enter("cargo-graphs", "all");
    let started = timer.enter("source-bytes", "panel");
    timer.leave(started, false);
    timer.finish(1.0, false);
    let rows = rows(&sink);
    let (child, parent) = (&rows[0], &rows[1]);

    assert_eq!(child.get("success").as_bool(), Some(false));
    assert_eq!(parent.get("success").as_bool(), Some(false));
    assert_eq!(child.get("parent").as_str(), Some("cargo-graphs"));
    assert_eq!(child.get("includes_children").as_bool(), Some(false));
    assert_eq!(parent.get("parent"), &Json::Null);
    assert_eq!(parent.get("includes_children").as_bool(), Some(true));
    assert_eq!(sink.0.borrow().1, 2);
}

#[test]
fn closed_output_cannot_fail_a_check_or_leave_a_parent() {
    let mut timer = Timer::new(Box::new(Closed));
    timer.enter("metadata", "files");
    timer.finish(0.0, false);
    let sink = Sink::default();
    let mut timer = Timer::new(Box::new(sink.clone()));
    timer.enter("snapshot", "all");
    timer.finish(0.0, true);

    assert_eq!(rows(&sink)[0].get("parent"), &Json::Null);
}

#[test]
fn unknown_labels_never_expose_arbitrary_data() {
    let sink = Sink::default();
    let mut timer = Timer::new(Box::new(sink.clone()));
    timer.enter(
        &format!("argument={}", "private".repeat(1000)),
        "environment=private",
    );
    timer.finish(0.0, true);
    let row = rows(&sink).remove(0);
    let text = String::from_utf8(sink.0.borrow().0.clone()).unwrap();

    assert_eq!(
        (row.get("phase").as_str(), row.get("component").as_str()),
        (Some("other"), Some("other"))
    );
    assert!(!text.contains("private"));
    assert!(text.len() < 300);
}

#[test]
fn repository_snapshot_skips_gitlinks_without_copying_submodule_contents() {
    let directory = TempDir::new("source-gitlink");
    let repo = directory.join("repo");
    let snapshot = directory.join("snapshot");
    directory.write("repo/vendor-component/file", b"external");
    directory.write("repo/Cargo.toml", b"package");
    symlink("vendor-component", repo.join("alias")).unwrap();
    let git =
        |args: &[&str]| super::run(&[&["git"][..], args].concat(), Some(&repo), None).unwrap();
    git(&["init", "-q"]);
    git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        "160000,1111111111111111111111111111111111111111,vendor-component",
    ]);
    super::snapshot_repository(&repo, &snapshot).unwrap();
    assert_eq!(fs::read(snapshot.join("Cargo.toml")).unwrap(), b"package");
    assert_eq!(
        fs::read_link(snapshot.join("alias")).unwrap(),
        Path::new("vendor-component")
    );
    assert!(!snapshot.join("vendor-component").exists());
}
