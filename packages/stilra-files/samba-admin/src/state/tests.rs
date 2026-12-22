use super::*;
use std::cell::Cell;
use stilra_os::file_tree::Stage;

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
    let original = vec![extra];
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
