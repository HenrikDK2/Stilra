#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{cell::RefCell, os::unix::fs::symlink};

use stilra_os_files::file_tree::Stage;

use super::*;

#[test]
fn names_and_links_are_single_smb_components() {
    for name in [
        "",
        ".",
        "..",
        ".secret",
        "a.",
        "bad ",
        " home",
        "--long",
        "a/b",
        "a\\b",
        "p%u",
        "IPC$",
        "homes",
        "Global",
        "printers",
        "Ipc",
        "ADMIN",
        "a\n",
        "[share]",
        "*",
        "?",
        &"x".repeat(81),
    ] {
        assert!(!valid_name(name), "{name:?}");
    }
    assert!(valid_name("Årsregnskab (2025)"));
    assert_eq!(
        address("Studio", "New photos").as_deref(),
        Some("smb://studio/New%20photos")
    );
    assert!(address("user@studio", "Photos").is_none());
    assert!(address("studio", "photos/other").is_none());
}

#[test]
fn folder_must_be_local_visible_canonical_and_not_a_link() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".share-test-").unwrap();
    let path = stage.path();
    let folder_path = path.join("folder");
    fs::create_dir(&folder_path).unwrap();
    symlink(&folder_path, path.join("alias")).unwrap();
    fs::write(path.join("file"), b"").unwrap();
    assert!(target(&folder_path, &[]).is_ok());
    let hidden = [path.display().to_string()];
    assert_eq!(target(&folder_path, &hidden), Err(Error::InvalidFolder));
    for rejected in [
        path.join("file"),
        path.join("alias"),
        path.join("missing"),
        "/".into(),
        "/proc/self".into(),
    ] {
        assert_eq!(target(&rejected, &[]), Err(Error::InvalidFolder));
    }
    let source = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n22 21 0:55 / {} rw - cifs //nas/photos rw\n",
        path.display()
    );
    let mounts: Vec<_> = mountinfo::parse(source.as_bytes()).collect();
    assert_eq!(
        folder(&folder_path, &[], &mounts),
        Err(Error::InvalidFolder)
    );
}

#[test]
fn admin_and_other_users_shares_are_display_only() {
    for admin in [false, true] {
        let run = |program: &str, args: &[&str]| {
            let row = "[Photos]\npath=/srv/photos\n";
            Some(match (program, args) {
                ("testparm", ["-s", CONFIG]) if admin => format!("[global]\n{row}"),
                ("testparm", ["-s", CONFIG]) => "[global]\n".into(),
                ("net", [_, _, "usershare", "info", "--long"]) if admin => return None,
                ("net", [_, _, "usershare", "info"]) if !admin => String::new(),
                ("net", [_, _, "usershare", "info", "--long"]) if !admin => row.into(),
                _ => panic!("unexpected command {program} {args:?}"),
            })
        };
        let inspect = change("/srv/photos", &Action::Inspect, &run, || unreachable!())
            .unwrap()
            .unwrap();
        assert_eq!(
            inspect.origin,
            if admin {
                Origin::Configured
            } else {
                Origin::OtherUser
            }
        );
        assert!(!inspect.can_edit() && !inspect.can_stop() && inspect.access.is_none());
        for action in [
            Action::Stop("Photos".into()),
            Action::Create("Other".into(), Access::ReadOnly),
        ] {
            assert_eq!(
                change("/srv/photos", &action, &run, || unreachable!()),
                Err(Error::Managed)
            );
        }
    }
}

#[test]
fn do_not_assume_existing_usershares_have_the_files_access_policy() {
    for (acl, guest) in [
        ("S-1-1-0:F,", "n"),
        ("S-1-1-0:R,", "y"),
        ("S-1-1-0:R,user:F,", "n"),
        ("", ""),
    ] {
        let text = format!("[Photos]\npath=/folder\nusershare_acl={acl}\nguest_ok={guest}\n");
        let rows = sections(&text, &Options::default());
        let share = managed(&rows[0], Origin::Owned);
        assert!(share.can_stop());
        assert_ne!(share.access, Some(Access::ReadOnly));
    }
    let rows = sections("[Photos]\npath=/folder \n", &Options::default());
    assert!(find(&rows, "/folder").unwrap().is_none());
    let rows = sections(
        "[A]\npath=/folder\n[B]\npath=/folder/\n",
        &Options::default(),
    );
    assert!(matches!(find(&rows, "/folder"), Err(Error::Changed)));
}

#[test]
fn add_checks_all_names_rechecks_target_and_verifies_access_before_success() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".share-test-").unwrap();
    let path = stage.path().to_str().unwrap();
    let owned = RefCell::new(String::new());
    let run = |program: &str, args: &[&str]| {
        Some(match (program, args) {
            ("testparm", ["-s", CONFIG]) => "[global]\n[AdminFolder]\npath=/other\n".into(),
            ("testparm", ["-s", "--parameter-name=usershare path", CONFIG]) => path.into(),
            ("test", ["-w" | "-x", dir]) if *dir == path => String::new(),
            ("net", ["-s", CONFIG, "usershare", "info", "--long"]) => {
                format!("[Taken]\npath=/elsewhere\n{}", owned.borrow())
            }
            ("net", ["-s", CONFIG, "usershare", "info"]) => owned.borrow().clone(),
            (
                "net",
                [
                    "-s",
                    CONFIG,
                    "usershare",
                    "add",
                    "--",
                    "Work files",
                    dir,
                    "",
                    "S-1-1-0:R",
                    "guest_ok=n",
                ],
            ) if *dir == path => {
                *owned.borrow_mut() =
                    format!("[Work files]\npath={path}\nusershare_acl=S-1-1-0:R,\nguest_ok=n\n");
                String::new()
            }
            ("net", ["-s", CONFIG, "usershare", "delete", "--", "Work files"]) => {
                owned.borrow_mut().clear();
                String::new()
            }
            _ => panic!("unexpected command {program} {args:?}"),
        })
    };
    for name in ["ADMINFolder", "taken"] {
        assert_eq!(
            change(
                path,
                &Action::Create(name.into(), Access::ReadOnly),
                &run,
                || unreachable!()
            ),
            Err(Error::Conflict)
        );
    }
    let add = Action::Create("Work files".into(), Access::ReadOnly);
    assert_eq!(
        change(path, &add, &run, || Err(Error::Changed)),
        Err(Error::Changed)
    );
    let share = change(path, &add, &run, || Ok(())).unwrap().unwrap();
    assert!(share.can_edit() && share.access == Some(Access::ReadOnly));
    assert_eq!(
        change(path, &add, &run, || unreachable!()),
        Err(Error::Changed)
    );
    let stop = Action::Stop(share.name);
    assert_eq!(
        change("/other/path", &stop, &run, || unreachable!()),
        Err(Error::Changed)
    );
    assert_eq!(change(path, &stop, &run, || Ok(())), Ok(None));
    assert!(owned.borrow().is_empty());
}
