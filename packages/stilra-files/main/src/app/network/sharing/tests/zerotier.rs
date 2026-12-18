use super::*;
use files_ops::devices::sharing::Seen;

const FRIENDS: &str = "zerotier:8056c2e21c000001";
const GAMES: &str = "zerotier:8056c2e21c000002";

fn seen(id: &str, name: &str, private: bool) -> Seen {
    Seen {
        network: Lan::parse(id).unwrap(),
        name: name.into(),
        private,
    }
}

fn before_sharing(rows: Vec<Seen>) -> Sharing {
    let mut sharing = opened(None);
    let mut reply = status(None);
    reply.people.zerotier_seen = rows;
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(reply));
    sharing
}

fn only(id: &str) -> menus::Choice {
    menus::Choice::Available(Availability::Only(Lan::parse(id).unwrap()))
}

#[test]
fn available_on_lists_zerotier_networks_before_the_first_share() {
    let sharing = before_sharing(vec![
        seen(FRIENDS, "Friends", true),
        seen(GAMES, "Games", false),
    ]);
    assert!(sharing.status.as_ref().unwrap().people.networks.is_none());
    let labels: Vec<_> = sharing
        .items(&Opened::Available)
        .into_iter()
        .map(|item| item.label)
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
    // Nothing is addressed or reached while the guard is down.
    assert!(sharing.other_places().is_empty() && sharing.main_place().is_none());
    assert!(sharing.private_network(&Lan::parse(FRIENDS).unwrap()));
    assert!(!sharing.private_network(&Lan::parse(GAMES).unwrap()));
}

#[test]
fn a_private_network_is_chosen_without_a_warning_and_applied_only_on_the_switch() {
    let mut sharing = before_sharing(vec![seen(FRIENDS, "Friends", true)]);
    assert!(sharing.choose(Opened::Available, only(FRIENDS)).is_none());
    assert_eq!(sharing.question, None);
    // A draft: the helper hears nothing until the switch.
    assert!(!sharing.shared() && sharing.pending.is_none());
    let create = submitted(key(&mut sharing, bindings::ENTER));
    let Action::Apply {
        after: Some(row), ..
    } = create
    else {
        panic!()
    };
    assert_eq!(
        row.available,
        Availability::Only(Lan::parse(FRIENDS).unwrap())
    );
}

#[test]
fn unknown_and_public_networks_ask_and_the_choice_is_checked_again_on_apply() {
    let mut sharing = before_sharing(vec![seen(GAMES, "Games", false)]);
    sharing.choose(Opened::Available, only(GAMES));
    let games = Availability::Only(Lan::parse(GAMES).unwrap());
    assert_eq!(sharing.question, Some(Question::Risk(games.clone())));
    assert!(sharing.answer(false).is_none());
    assert_eq!(sharing.available, Availability::Private);

    // Chosen while the network looked private, then its rows changed.
    let mut sharing = before_sharing(vec![seen(GAMES, "Games", true)]);
    sharing.choose(Opened::Available, only(GAMES));
    assert_eq!(sharing.question, None);
    assert_eq!(sharing.available, games);
    let mut fresh = status(None);
    fresh.people.zerotier_seen = vec![seen(GAMES, "Games", false)];
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(fresh));
    assert!(key(&mut sharing, bindings::ENTER).is_none());
    assert_eq!(sharing.question, Some(Question::Risk(games.clone())));
    // Accepting starts the share now, on the network chosen.
    let Action::Apply {
        after: Some(row), ..
    } = submitted(sharing.answer(true))
    else {
        panic!()
    };
    assert_eq!(row.available, games);

    // The network vanished from the rows: no rows means not private.
    let mut gone = before_sharing(vec![]);
    gone.choose(Opened::Available, only(GAMES));
    assert!(matches!(gone.question, Some(Question::Risk(_))));
    let mut all = before_sharing(vec![]);
    all.choose(
        Opened::Available,
        menus::Choice::Available(Availability::All),
    );
    assert_eq!(all.question, Some(Question::Risk(Availability::All)));
}
