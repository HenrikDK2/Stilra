#[path = "../../../tests/support/mod.rs"]
mod support;

use super::{Changes, Directories, Member, affected_crates, branch_changes, changed_files};
use crate::checks::rustfmt::run_format;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use support::Repo;

fn paths(names: &[&str]) -> Changes {
    names.iter().map(PathBuf::from).collect()
}

fn check(lint: &[&str], branch: &[&str], owners: Option<&[&str]>) {
    let found = changed_files().expect("working tree is known");
    assert_eq!(found, paths(lint));
    assert_eq!(
        branch_changes(),
        (!branch.is_empty()).then(|| paths(branch))
    );

    let demo = Member {
        name: "demo".into(),
        edition: "2024".into(),
    };
    let dirs = Directories::from([("src".into(), demo)]);
    assert_eq!(
        affected_crates(&found, &[], &dirs, &Default::default()),
        owners.map(|names| names.iter().map(|name| name.to_string()).collect())
    );
}

#[test]
fn lint_includes_branch_and_local_edits() {
    // The dev tool caches its repository root. Isolate that cache and cwd from other tests.
    if std::env::var_os("STILRA_SCOPE_FIXTURE").is_none() {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "checks::scope::tests::lint_includes_branch_and_local_edits",
            ])
            .env("STILRA_SCOPE_FIXTURE", "1")
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert!(String::from_utf8_lossy(&run.stdout).contains("1 passed"));
        return;
    }

    let repo = Repo::new("feature", "lint");
    std::env::set_current_dir(&repo.dir).unwrap();
    let file = "src/main.rs";
    let demo = Some(&["demo"][..]);
    repo.write(file, "fn main() {}\n");
    repo.commit("add program");

    check(&[], &[], Some(&[]));
    repo.write(file, "changed");
    check(&[file], &[], demo);
    repo.git(&["restore", file]);

    repo.git(&["tag", "main"]);
    repo.git(&["tag", "origin/main"]);
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    check(&[], &[], Some(&[]));
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    check(&[file], &[file], demo);
    repo.write(file, "dirty");
    check(&[file], &[file], demo);
    repo.git(&["restore", file]);
    for extra in ["src/a b\nc.rs", "Cargo.toml", "orphan.rs"] {
        repo.write(extra, "");
        let owners = if extra.starts_with("src/") {
            demo
        } else {
            None
        };
        check(&[file, extra], &[file, extra], owners);
        std::fs::remove_file(extra).unwrap();
    }

    repo.git(&["mv", file, "src/new.rs"]);
    check(&[file, "src/new.rs"], &["src/new.rs"], demo);
    repo.git(&["mv", "src/new.rs", file]);
    std::fs::remove_file(file).unwrap();
    check(&[file], &[], demo);
    repo.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    repo.git(&["branch", "main", "HEAD~1"]);
    check(&[file], &[], demo);
    repo.git(&["restore", file]);
    check(&[file], &[file], demo);
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    repo.git(&["branch", "-f", "main", "HEAD"]);
    check(&[], &[], Some(&[]));
    check_formatting(&repo);
}

fn check_formatting(repo: &Repo) {
    let dirs = Directories::new();
    for name in [
        OsStr::from_bytes(b"src/a\xff.rs"),
        OsStr::new("src/a\nb.rs"),
    ] {
        std::fs::write(name, "fn test(){}").unwrap();
        let changes = changed_files().unwrap();
        assert_eq!(changes, Changes::from([PathBuf::from(name)]));
        let error = run_format(Some(&changes), &dirs).unwrap_err();
        assert!(error.contains("UTF-8 path without line breaks"), "{error}");
        std::fs::remove_file(name).unwrap();
    }

    repo.write("src/good file.rs", "fn good(){}");
    repo.write("src/bad.rs", "fn bad( {");
    let changes = changed_files().unwrap();
    let error = run_format(Some(&changes), &dirs).unwrap_err();
    assert!(error.contains("bad.rs"), "{error}");
    assert_eq!(
        std::fs::read_to_string("src/good file.rs").unwrap(),
        "fn good(){}"
    );
    std::fs::remove_file("src/bad.rs").unwrap();
    let written = run_format(changed_files().as_ref(), &dirs).unwrap();
    assert_eq!(written, [PathBuf::from("src/good file.rs")]);
}
