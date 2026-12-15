use super::*;

#[test]
fn people_menus_hold_every_action_and_blocked_people_are_dimmed() {
    let mut sharing = opened(Some(export(&["anna-k7f3"], &["ben-x2q9"])));
    let mut reply = status(Some(export(&["anna-k7f3"], &["ben-x2q9"])));
    reply.people.people[1].disabled = true;
    reply
        .people
        .waiting
        .insert("anna-k7f3".into(), vec![Device::ZeroTier(0x89e92ceee5)]);
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(reply));
    let lines = sharing.lines();
    assert!(lines.iter().any(|l| matches!(
        l,
        Line::Person {
            note: "1 new device",
            ..
        }
    )));
    assert!(lines.iter().any(|l| matches!(
        l,
        Line::Person {
            note: "Blocked",
            ..
        }
    )));
    let labels = |kind| {
        sharing
            .items(&kind)
            .into_iter()
            .map(|i| i.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(Opened::Person("anna-k7f3".into())),
        [
            "Can view",
            "Can edit",
            "New device: 89e92ceee5",
            "Allow",
            "Block",
            "Devices",
            "New password",
            "Remove access"
        ]
    );
    assert_eq!(
        labels(Opened::Person("ben-x2q9".into())),
        ["Unblock", "Remove access"]
    );
    let anna = lines
        .iter()
        .position(|l| matches!(l, Line::Person { account, .. } if account == "anna-k7f3"))
        .unwrap();
    sharing.activate_line(anna);
    render(&sharing);
    assert!(
        sharing
            .choose(Opened::Person("anna-k7f3".into()), menus::Choice::Devices)
            .is_none()
    );
    assert_eq!(sharing.lines()[0], Line::Back("Anna’s devices".into()));
    render(&sharing);
    assert!(key(&mut sharing, bindings::ESC).is_none());
    assert!(sharing.page.is_none());
    let remove = sharing.choose(Opened::Person("ben-x2q9".into()), menus::Choice::Remove);
    let Action::Apply {
        after: Some(row), ..
    } = submitted(remove)
    else {
        panic!()
    };
    assert!(row.writers.is_empty());
    assert_eq!(
        sharing.then,
        Some(Action::People(Change::Forget("ben-x2q9".into())))
    );
}
