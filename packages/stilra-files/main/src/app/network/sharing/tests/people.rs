use super::*;
use crate::app::network::sharing::menus::Choice;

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

fn waiting_reply(devices: &[Device]) -> Sharing {
    let mut sharing = opened(Some(export(&["anna-k7f3"], &["ben-x2q9"])));
    let mut reply = status(Some(export(&["anna-k7f3"], &["ben-x2q9"])));
    reply
        .people
        .waiting
        .insert("anna-k7f3".into(), devices.to_vec());
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(reply));
    sharing
}

#[test]
fn every_waiting_device_gets_its_own_allow_and_block() {
    let devices = [
        Device::ZeroTier(0x89e92ceee5),
        Device::Mac([2, 0, 0, 0, 0, 7]),
    ];
    let sharing = waiting_reply(&devices);
    assert!(sharing.lines().iter().any(|l| matches!(
        l,
        Line::Person {
            note: "2 devices waiting",
            ..
        }
    )));
    let items = sharing.items(&Opened::Person("anna-k7f3".into()));
    for device in devices {
        assert!(items.iter().any(|i| i.choice == Choice::Allow(device)));
        assert!(items.iter().any(|i| i.choice == Choice::Block(device)));
    }
    let allows = items
        .iter()
        .filter(|i| matches!(i.choice, Choice::Allow(_)))
        .count();
    assert_eq!(allows, 2, "no batch answer, one Allow per device");
}

#[test]
fn a_listed_share_that_does_not_run_says_so_with_retry() {
    let mut reply = status(Some(export(&["anna-k7f3"], &[])));
    reply.people.shared = true;
    let mut sharing = opened(Some(export(&["anna-k7f3"], &[])));
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(reply.clone()));
    let lines = sharing.lines();
    assert!(lines.contains(&Line::Caption(
        "Sharing is off: Samba or the guard didn’t start".into()
    )));
    assert!(
        !lines
            .iter()
            .any(|l| matches!(l, Line::Property(_, "Address", _)))
    );
    let retry = lines.iter().position(|l| *l == Line::Retry).unwrap();
    let effect = sharing.activate_line(retry);
    assert_eq!(submitted(effect), Action::People(Change::Retry));
    // Both units up and no fault: shared as before.
    reply.people.runtime = Runtime {
        smbd: true,
        guard: true,
        fault: None,
    };
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(reply));
    let lines = sharing.lines();
    assert!(!lines.contains(&Line::Retry));
    assert!(
        lines
            .iter()
            .any(|l| matches!(l, Line::Property(_, "Address", _)))
    );
}

#[test]
fn the_latest_attempt_explains_itself() {
    use files_ops::devices::sharing::Attempt;
    let mut reply = status(Some(export(&["anna-k7f3"], &[])));
    reply.people.shared = true;
    reply.people.runtime = Runtime {
        smbd: true,
        guard: true,
        fault: None,
    };
    let attempt = |at, reason| Attempt {
        owner: 1000,
        share: "photos".into(),
        peer: "10.147.17.5".parse().unwrap(),
        at,
        reason,
    };
    reply.people.attempts = vec![attempt(5, Why::Banned), attempt(9, Why::WrongPassword)];
    let mut sharing = opened(Some(export(&["anna-k7f3"], &[])));
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(reply));
    let text = sharing.last_attempt().unwrap();
    assert!(text.starts_with("Last attempt from 10.147.17.5"), "{text}");
    assert!(text.ends_with(": wrong password"), "{text}");
    assert!(sharing.lines().contains(&Line::Caption(text)));
}
