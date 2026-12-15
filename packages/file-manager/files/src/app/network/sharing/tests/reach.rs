use super::*;
use files_ops::devices::sharing::{Entry, Known, Permission, Reach, Reachable, Reason};

const HOME: &str = "ethernet:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:02:00:00:00:00:09";

fn network(kind: Reach, key: &str, name: &str, ip: &str, private: Option<bool>) -> Reachable {
    Reachable {
        kind,
        network: Lan::parse(key),
        name: name.into(),
        interface: String::new(),
        addresses: vec!["fe80::1".parse().unwrap(), ip.parse().unwrap()],
        zerotier_private: private,
        shares: vec!["Photos".into()],
    }
}

fn networks() -> Vec<Reachable> {
    vec![
        network(Reach::Ethernet, HOME, "Home", "192.168.0.146", None),
        network(
            Reach::ZeroTier,
            "zerotier:8056c2e21c000001",
            "Friends",
            "10.147.17.5",
            Some(true),
        ),
        network(
            Reach::ZeroTier,
            "zerotier:8056c2e21c000002",
            "Games",
            "10.9.0.7",
            Some(false),
        ),
    ]
}

fn here() -> Here {
    Here {
        network: Lan::parse(HOME).unwrap(),
        name: "Home".into(),
        wifi: false,
        addresses: vec!["192.168.0.146".parse().unwrap()],
    }
}

fn reply(sharing: &mut Sharing, status: Status) {
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(status));
}

#[test]
fn addresses_use_each_networks_ip_and_the_name_only_without_networks() {
    let mut sharing = opened(Some(export(&["anna-k7f3"], &[])));
    sharing.details = true;
    let address = |s: &Sharing| s.lines()[0].clone();
    assert_eq!(
        address(&sharing),
        Line::Property(IconKind::Plug, "Address", "smb://studio/Photos".into())
    );
    // Before the guard reports networks, NetworkManager's address stands in.
    sharing.here = Some(here());
    assert_eq!(
        address(&sharing),
        Line::Property(
            IconKind::Plug,
            "Address",
            "smb://192.168.0.146/Photos".into()
        )
    );
    let mut status = status(Some(export(&["anna-k7f3"], &[])));
    status.people.networks = Some(networks());
    reply(&mut sharing, status.clone());
    let lines = sharing.lines();
    assert_eq!(
        lines[0],
        Line::Property(
            IconKind::Plug,
            "Address",
            "smb://192.168.0.146/Photos".into()
        )
    );
    assert!(lines.contains(&Line::Network(
        "Friends".into(),
        "smb://10.147.17.5/Photos".into()
    )));
    assert!(lines.contains(&Line::Property(
        IconKind::Window,
        "Windows",
        "\\\\192.168.0.146\\Photos".into()
    )));
    render(&sharing);
    // Away from home, the first network that reaches the share leads.
    status.people.networks.as_mut().unwrap()[0].shares.clear();
    reply(&mut sharing, status);
    sharing.here = None;
    assert_eq!(
        address(&sharing),
        Line::Property(IconKind::Plug, "Address", "smb://10.147.17.5/Photos".into())
    );
}

#[test]
fn zerotier_networks_are_offered_by_name_and_only_public_ones_warn() {
    let mut sharing = opened(Some(export(&[], &[])));
    let mut status = status(Some(export(&[], &[])));
    status.people.networks = Some(networks());
    reply(&mut sharing, status);
    let labels: Vec<_> = sharing
        .items(&Opened::Available)
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(
        labels,
        [
            "Private networks",
            "Only Friends",
            "Only Games",
            "All networks"
        ]
    );
    let only = |key| Availability::Only(Lan::parse(key).unwrap());
    let friends = only("zerotier:8056c2e21c000001");
    let effect = sharing.choose(Opened::Available, menus::Choice::Available(friends));
    assert!(matches!(submitted(effect), Action::Apply { .. }));
    let games = only("zerotier:8056c2e21c000002");
    let effect = sharing.choose(Opened::Available, menus::Choice::Available(games.clone()));
    assert!(effect.is_none());
    assert_eq!(sharing.question, Some(Question::Risk(games)));
    assert!(sharing.lines().contains(&Line::Note(
        "Anyone on Games can see this share and try to sign in.".into()
    )));
}

#[test]
fn device_rows_show_announced_names_and_when_they_were_last_seen() {
    let laptop = Device::Mac([2, 0, 0, 0, 0, 7]);
    let unnamed = Device::ZeroTier(0x89e92ceee5);
    let mut sharing = opened(Some(export(&["anna-k7f3"], &[])));
    let mut status = status(Some(export(&["anna-k7f3"], &[])));
    status
        .people
        .pins
        .insert("anna-k7f3".into(), vec![laptop, unnamed]);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let known = Known {
        name: Some("ANNA-LAPTOP".into()),
        seen: now,
        address: Some("10.147.17.23".parse().unwrap()),
    };
    status.people.devices.insert(laptop, known);
    reply(&mut sharing, status);
    sharing.page = Some("anna-k7f3".into());
    let rows: Vec<_> = sharing
        .lines()
        .into_iter()
        .filter_map(|line| match line {
            Line::Device { name, seen, .. } => Some((name, seen)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("ANNA-LAPTOP".into(), "10.147.17.23 · Now".into()),
            ("89e92ceee5".into(), String::new())
        ]
    );
    render(&sharing);
    let utc = stilra_time::TimeZone::utc();
    // A blocked device that was never pinned: its uppercase MAC, then where
    // and when it last tried.
    let stranger = Device::Mac([2, 0, 0, 0, 0, 0xa]);
    let mut status = super::status(Some(export(&["anna-k7f3"], &[])));
    status.people.banned.push(Entry {
        key: stranger.to_string(),
        reason: Reason::Owner,
        at: now,
        owner: Some(1000),
    });
    let seen = Known {
        name: None,
        seen: now,
        address: Some("192.168.0.77".parse().unwrap()),
    };
    status.people.devices.insert(stranger, seen);
    reply(&mut sharing, status);
    sharing.page = None;
    sharing.details = true;
    assert!(sharing.lines().contains(&Line::Banned(
        stranger,
        "02:00:00:00:00:0A".into(),
        "192.168.0.77 · Now".into()
    )));
    // 2026-12-15 is a Tuesday.
    let noon = 1_797_336_000;
    assert_eq!(menus::seen_at(&utc, noon - 3600, noon), "Today");
    assert_eq!(menus::seen_at(&utc, noon - 86_400, noon), "Monday");
    assert_eq!(
        menus::seen_at(&utc, noon - 30 * 86_400, noon),
        "15 Nov 2026"
    );
}

#[test]
fn people_invited_before_sharing_stay_listed_for_their_folder() {
    let mut status = status(None);
    status.people.people[0].pending = Some("/home/alex/Pictures/Photos".into());
    status.people.people[0].permission = Permission::Edit;
    status.people.people[1].pending = Some("/home/alex/Pictures/Other".into());
    let mut sharing = opened(None);
    reply(&mut sharing, status.clone());
    assert_eq!(
        sharing.members(),
        [("anna-k7f3".to_string(), Access::ReadWrite)]
    );
    // Their permission is the helper's to keep until the folder is shared.
    let effect = sharing.choose(
        Opened::Person("anna-k7f3".into()),
        menus::Choice::Access(Access::ReadOnly),
    );
    assert_eq!(
        submitted(effect),
        Action::People(Change::Permit("anna-k7f3".into(), Permission::View))
    );
    // Sharing lists them on the share; a forgotten person leaves the draft.
    let Some(Action::Apply {
        after: Some(row), ..
    }) = sharing.create()
    else {
        panic!()
    };
    assert_eq!(row.writers, ["anna-k7f3"]);
    status.people.people.remove(0);
    reply(&mut sharing, status);
    assert!(sharing.members().is_empty());
}

#[test]
fn not_shared_here_follows_the_guard_and_the_private_mark_only_without_it() {
    let here_row = |s: &Sharing| {
        s.lines()
            .iter()
            .any(|l| matches!(l, Line::Here(name, false, false) if name == "Home"))
    };
    let mut sharing = opened(Some(export(&[], &[])));
    sharing.here = Some(here());
    assert!(here_row(&sharing), "unmarked network, no guard report");
    let mut status = status(Some(export(&[], &[])));
    status.people.networks = Some(networks());
    reply(&mut sharing, status.clone());
    assert!(!here_row(&sharing), "the guard says it answers here");
    status.people.networks.as_mut().unwrap()[0].shares.clear();
    reply(&mut sharing, status);
    assert!(here_row(&sharing));
    assert!(sharing.lines().contains(&Line::Caption(
        "Not shared here. Private networks still reach it.".into()
    )));
}

#[test]
fn view_changes_apply_without_samba_and_reads_wait_for_requests() {
    let mut sharing = opened(Some(export(&["anna-k7f3"], &[])));
    let mut people = status(None).people;
    assert!(
        !sharing.refresh_people(people.clone()),
        "own change, same view"
    );
    people
        .waiting
        .insert("anna-k7f3".into(), vec![Device::ZeroTier(0x89e92ceee5)]);
    assert!(sharing.refresh_people(people));
    assert!(sharing.lines().iter().any(|l| matches!(
        l,
        Line::Person {
            note: "1 new device",
            ..
        }
    )));
    // A read asked for while a request was out follows its reply.
    sharing.reread = true;
    sharing.pending = Some(Action::Inspect);
    let follow = sharing.receive(&Action::Inspect, Ok(status(Some(export(&[], &[])))));
    assert_eq!(follow, Some(Action::Inspect));
    assert!(!sharing.reread);
}
