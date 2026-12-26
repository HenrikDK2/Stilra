use super::*;

fn user(name: &str, label: &str) -> User {
    User {
        name: name.into(),
        label: label.into(),
        shown: label.into(),
        home: None,
        uid: None,
    }
}

#[test]
fn equal_labels_show_the_login_name() {
    let mut users = [
        user("ann", "Ann Lee"),
        user("ann2", "ann lee"),
        user("bob", "Bob"),
    ];
    distinguish(&mut users);

    assert_eq!(users[0].shown, "Ann Lee · ann");
    assert_eq!(users[1].shown, "ann lee · ann2");
    assert_eq!(users[2].shown, "Bob");
}

#[test]
fn label_equal_to_login_name_stays_plain() {
    let mut users = [user("ann", "ann"), user("ann2", "Ann")];
    distinguish(&mut users);

    assert_eq!(users[0].shown, "ann");
    assert_eq!(users[1].shown, "Ann · ann2");
}

#[test]
fn only_the_stock_stilra_session_requests_handoff() {
    let entry =
        DesktopEntry::parse("stilra", stilra_desktop::STILRA_SESSION, &Locale::default()).unwrap();
    let mut session = Session {
        command: entry.command(&[]).unwrap(),
        id: entry.id,
        desktop: entry.desktop_names.join(":"),
    };
    assert!(session.is_stilra());
    session.id = "different".into();
    assert!(!session.is_stilra());
    session.id = "stilra".into();
    session.desktop = "another".into();
    assert!(!session.is_stilra());
    session.desktop = "wm".into();
    session.command.push("--other".into());
    assert!(!session.is_stilra());
    session.command = vec!["different-session".into()];
    assert!(!session.is_stilra());
}

#[test]
fn duplicate_sessions_show_distinct_ids_and_keep_launch_identity() {
    let entries = [("one", "Work"), ("two", "WORK"), ("three", "Home")].map(|(id, label)| {
        (
            Session {
                id: id.into(),
                command: vec![id.into()],
                desktop: id.into(),
            },
            label.to_owned(),
        )
    });
    let mut sessions = Sessions::from_entries(entries);
    assert_eq!(sessions.labels, ["Work · one", "WORK · two", "Home"]);
    sessions.recall(Some("two"));
    assert_eq!(sessions.current().command, ["two"]);
}
