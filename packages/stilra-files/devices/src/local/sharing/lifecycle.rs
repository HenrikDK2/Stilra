#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use std::cell::Cell;
use std::fmt::Write as _;

use stilra_os_files::file_tree::Stage;

use super::*;

#[test]
fn configured_folder_stays_visible_when_usershares_are_disabled() {
    let path = "/home/alex/Shared";
    let setup = |program: &str, args: &[&str]| match (program, args) {
        ("testparm", ["-s", CONFIG]) => Some(format!(
            "[global]\nusershare max shares = 0\n[custom-share]\npath = {path}\nvalid users = alex\nread only = no\ncreate mask = 0600\ndirectory mask = 0700\nfollow symlinks = no\n"
        )),
        ("net", ["-s", CONFIG, "usershare", "info", "--long"]) => None,
        _ => panic!("unexpected command"),
    };
    let original = change(path, &Action::Inspect, &setup, || unreachable!())
        .unwrap()
        .unwrap();
    assert_eq!(original.origin, Origin::Configured);
    assert_eq!(original.name, "custom-share");
    assert!(!original.can_edit() && !original.can_stop());
    assert_eq!(original.access, None);
    for action in [
        Action::Create("Alternative".into(), Access::ReadOnly),
        Action::Stop(original.name.clone()),
        Action::Edit {
            original,
            name: "Renamed".into(),
            access: None,
        },
    ] {
        assert_eq!(
            change(path, &action, &setup, || unreachable!()),
            Err(Error::Managed)
        );
    }
    assert_eq!(
        change("/other", &Action::Inspect, &setup, || unreachable!()),
        Err(Error::Setup)
    );
}

struct Fixture {
    stage: Stage,
    deletes: Cell<usize>,
    adds: Cell<usize>,
    fail_readback: Cell<bool>,
}

const COMMENT: &str = "  --work = 2026  ";
const CUSTOM: &str = "S-1-1-0:R,S-1-22-1-1000:F";

impl Fixture {
    fn new(acl: &str) -> Self {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".share-test-").unwrap();
        fs::create_dir(stage.path().join("shares")).unwrap();
        let data = Self {
            stage,
            deletes: Cell::new(0),
            adds: Cell::new(0),
            fail_readback: Cell::new(false),
        };
        data.publish("Original", COMMENT, acl);
        data
    }

    fn path(&self) -> &str {
        self.stage.path().to_str().unwrap()
    }

    fn publish(&self, name: &str, text: &str, acl: &str) {
        let path = self.path();
        fs::write(self.stage.path().join("shares").join(name.to_lowercase()),format!(
            "#VERSION 2\npath={path}\ncomment={text}\nusershare_acl={acl}\nguest_ok=n\nsharename={name}\n"
        )).unwrap();
    }

    fn run(&self, command: &str, args: &[&str]) -> Option<String> {
        let dir = self.stage.path().join("shares");
        Some(match (command, args) {
            ("testparm", ["-s", CONFIG]) => "[global]\n[System]\npath=/other\n".into(),
            ("testparm", ["-s", "--parameter-name=usershare path", CONFIG]) => {
                dir.display().to_string()
            }
            ("test", ["-w" | "-x", path]) if Path::new(path) == dir => String::new(),
            ("net", ["-s", CONFIG, "usershare", "info", ..]) => {
                if self.fail_readback.get() && self.adds.get() > 0 {
                    return None;
                }
                let mut listing = String::new();
                for file in fs::read_dir(dir).unwrap() {
                    let record = fs::read_to_string(file.unwrap().path()).unwrap();
                    let name = record
                        .lines()
                        .last()
                        .unwrap()
                        .strip_prefix("sharename=")
                        .unwrap();
                    let _ = write!(listing, "[{name}]\n{record}\n");
                }
                listing
            }
            (
                "net",
                [
                    "-s",
                    CONFIG,
                    "usershare",
                    "add",
                    "--",
                    name,
                    path,
                    text,
                    acl,
                    "guest_ok=n",
                ],
            ) => {
                assert_eq!(*path, self.path());
                assert_eq!(*text, COMMENT);
                self.adds.set(self.adds.get() + 1);
                self.publish(name, text, acl);
                String::new()
            }
            ("net", ["-s", CONFIG, "usershare", "delete", "--", name]) => {
                self.deletes.set(self.deletes.get() + 1);
                fs::remove_file(dir.join(name.to_lowercase())).unwrap();
                String::new()
            }
            _ => panic!("unexpected command {command} {args:?}"),
        })
    }

    fn execute(&self, action: Action) -> Result<Option<Usershare>, Error> {
        change(self.path(), &action, &|c, a| self.run(c, a), || Ok(()))
    }

    fn edit(&self, name: &str, access: Option<Access>) -> Action {
        let original = self.execute(Action::Inspect).unwrap().unwrap();
        Action::Edit {
            original,
            name: name.to_owned(),
            access,
        }
    }
}

#[test]
fn rename_preserves_custom_rules_and_comment_and_stop_leaves_files_alone() {
    let f = Fixture::new(CUSTOM);
    let doc = f.stage.path().join("notes");
    fs::write(&doc, b"untouched").unwrap();
    assert_eq!(f.execute(f.edit("SYSTEM", None)), Err(Error::Conflict));
    assert_eq!(
        f.execute(f.edit("Team", Some(Access::ReadWrite))),
        Err(Error::Unsupported)
    );
    assert_eq!(f.adds.get(), 0);
    let renamed = f.execute(f.edit("Team", None)).unwrap().unwrap();
    assert_eq!(renamed.name, "Team");
    assert_eq!(renamed.acl, CUSTOM);
    assert_eq!(renamed.access, None);
    assert_eq!(f.deletes.get(), 1);
    assert_eq!(f.execute(Action::Stop(renamed.name)), Ok(None));
    assert_eq!(fs::read(doc).unwrap(), b"untouched");
}

#[test]
fn updating_access_or_case_never_withdraws_the_existing_name() {
    let f = Fixture::new("S-1-1-0:R");
    let stale = f.edit("Previous", None);
    let changed = f
        .execute(f.edit("Original", Some(Access::ReadWrite)))
        .unwrap()
        .unwrap();
    assert_eq!(changed.access, Some(Access::ReadWrite));
    assert_eq!(f.execute(stale), Err(Error::Changed));
    let case = f.execute(f.edit("ORIGINAL", None)).unwrap().unwrap();
    assert_eq!(case.name, "ORIGINAL");
    assert_eq!(case.access, Some(Access::ReadWrite));
    assert_eq!(f.deletes.get(), 0);
}

#[test]
fn failed_confirmation_or_changed_folder_keeps_the_old_export() {
    for readback in [false, true] {
        let f = Fixture::new("S-1-1-0:R");
        let rename = f.edit("Team", None);
        f.fail_readback.set(readback);
        let result = change(f.path(), &rename, &|c, a| f.run(c, a), || {
            if f.adds.get() == 0 {
                Ok(())
            } else {
                Err(Error::Changed)
            }
        });
        assert_eq!(result, Err(Error::Partial));
        assert_eq!(f.deletes.get(), 0);
        assert!(f.stage.path().join("shares/original").exists());
    }
}
