use super::*;
use std::cell::Cell;
use stilra_os_files::file_tree::Stage;
use stilra_samba_admin::folder::Identity;

fn request(old: &str, new: &str) -> Change {
    let person = |name: &str| if name.is_empty() { "" } else { "anna-k7f3" };
    let available = |name: &str| if name.is_empty() { "" } else { "private" };
    Change::parse(
        "alex",
        &[
            "/home/alex/docs",
            "1",
            "2",
            old,
            person(old),
            "",
            available(old),
            new,
            person(new),
            "",
            available(new),
        ]
        .map(str::to_owned),
    )
    .unwrap()
}

fn place_of(path: &str) -> Place {
    let identity = Identity::of(&fs::symlink_metadata(path).unwrap());
    Place {
        folder: identity,
        home: identity,
    }
}

#[test]
fn another_folder_at_the_path_never_gets_the_old_ones_people() {
    let users = ["anna-k7f3".into()];
    let (shared, other) = (place_of("/"), place_of("/proc"));
    let rows = proposed(vec![], &request("", "First"), &users, Some(shared)).unwrap();
    let edit = request("First", "Second");
    assert_eq!(
        proposed(rows.clone(), &edit, &users, Some(other)),
        Err(Error::Changed)
    );
    assert!(proposed(rows.clone(), &edit, &users, Some(shared)).is_ok());
    // It can still be ended, and an older entry adopts its folder.
    assert_eq!(
        proposed(rows.clone(), &request("First", ""), &users, None),
        Ok(vec![])
    );
    let mut old = rows;
    old[0].place = None;
    let adopted = proposed(old, &edit, &users, Some(other)).unwrap();
    assert_eq!(adopted[0].place, Some(other));
}

#[test]
fn owner_changes_preserve_unrelated_exports_and_reject_stale_state() {
    let users = ["anna-k7f3".into()];
    let extra = Export {
        owner: "bob".into(),
        path: "/home/bob/Media".into(),
        name: "Other".into(),
        readers: vec![],
        writers: vec!["carl-2222".into()],
        available: stilra_samba_admin::Availability::All,
    };
    let original = vec![Record {
        export: extra,
        place: None,
    }];
    let place = place_of("/");
    let proposed = |rows, change: &Change, users: &[String]| {
        proposed(rows, change, users, change.after.is_some().then_some(place))
    };
    let created = proposed(original.clone(), &request("", "First"), &users).unwrap();
    assert_eq!(
        proposed(created.clone(), &request("First", "OTHER"), &users),
        Err(Error::Conflict)
    );
    let renamed = proposed(created, &request("First", "Second"), &users).unwrap();
    assert_eq!(
        proposed(renamed.clone(), &request("First", ""), &users),
        Err(Error::Changed)
    );
    assert_eq!(
        proposed(renamed.clone(), &request("Second", "Third"), &[]),
        Err(Error::Invalid)
    );
    assert_eq!(
        proposed(renamed, &request("Second", ""), &users).unwrap(),
        original
    );
}

#[test]
fn failed_validation_or_reload_restores_the_original_include() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-state-").unwrap();
    let path = stage.path().join("shares.conf");
    for bad_config in [true, false] {
        fs::write(&path, "old").unwrap();
        let attempts = Cell::new(0);
        let result = commit(
            &path,
            "old",
            "next",
            || {
                assert_eq!(fs::read_to_string(&path).unwrap(), "next");
                if bad_config {
                    Err(Error::Changed)
                } else {
                    Ok(())
                }
            },
            || {
                attempts.set(attempts.get() + 1);
                if !bad_config && attempts.get() == 1 {
                    Err(Error::Failed)
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(attempts.get(), if bad_config { 1 } else { 2 });
    }
}
