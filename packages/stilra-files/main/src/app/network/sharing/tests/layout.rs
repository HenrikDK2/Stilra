use super::*;
use files_ops::devices::sharing::{Reach, Reachable};
use stilra_app::ui::interact::PointerHit;

const ZT: &str = "zerotier:8056c2e21c000001";

fn placed(sharing: &Sharing) -> super::place::Placed {
    sharing.place(&mut Text::hermetic(), BOUNDS)
}

fn disclosure(sharing: &Sharing) -> Option<usize> {
    sharing
        .lines()
        .iter()
        .position(|l| matches!(l, Line::Disclosure(_)))
}

#[test]
fn addresses_only_exist_once_something_is_shared() {
    let mut sharing = opened(None);
    sharing.details = true;
    assert!(disclosure(&sharing).is_none());
    assert!(!sharing.lines().iter().any(|l| matches!(l, Line::Here(..))));
    // Waiting for the administrator still shows nothing.
    sharing.pending = Some(Action::Apply {
        before: None,
        after: Some(Box::new(export(&[], &[]))),
    });
    assert!(sharing.starting() && disclosure(&sharing).is_none());
    let shared = opened(Some(export(&[], &[])));
    assert!(disclosure(&shared).is_some());
}

#[test]
fn addresses_grow_in_when_sharing_turns_on_and_are_unreachable_until_then() {
    let mut sharing = opened(None);
    let mut reply = status(Some(export(&["anna-k7f3"], &[])));
    reply.people.people.clear();
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(status(None)));
    sharing.details = true;
    sharing.status = Some(reply);
    assert_eq!(sharing.reveal, 0.);
    let from = disclosure(&sharing).unwrap();
    let hidden = placed(&sharing);
    assert_eq!(hidden.rows[from].0.height, 0);
    assert!(!hidden.reachable(from) && hidden.reachable(from - 1));
    let target = hidden.rows[from].0;
    let at = (target.x + 4, target.y + 1);
    let mut text = Text::hermetic();
    assert!(matches!(
        sharing.hit(&mut text, Scale::ONE, BOUNDS, at),
        PointerHit::None
    ));
    assert!(sharing.activate_line(from).is_none() && sharing.focus != Focus::Line(from));
    let stops = sharing.stops(&mut text, BOUNDS);
    assert!(!stops.contains(&Focus::Line(from)));
    // Half way: partly tall and faded, still unreachable.
    assert!(sharing.advance(1_000, true));
    assert!(sharing.advance(1_000 + fit::REVEAL_NS / 2, true));
    let half = placed(&sharing);
    let height = half.rows[from].0.height;
    assert!(height > 0 && height < Line::Disclosure(false).height());
    assert!(half.fade(from).is_some_and(|a| a > 0. && a < 1.));
    assert!(!half.reachable(from));
    // Done: everything is back.
    assert!(!sharing.advance(1_000 + 2 * fit::REVEAL_NS, true));
    let full = placed(&sharing);
    assert!(full.reachable(from) && full.fade(from).is_none());
    assert!(
        sharing
            .stops(&mut text, BOUNDS)
            .contains(&Focus::Line(from))
    );
    // Without animation it snaps.
    let mut snap = opened(None);
    snap.status = sharing.status.clone();
    assert!(!snap.advance(5, false));
    assert_eq!(snap.reveal, 1.);
    // Stopping hides it again for the next time.
    snap.status = Some(status(None));
    snap.advance(6, true);
    assert_eq!(snap.reveal, 0.);
}

#[test]
fn a_long_network_name_widens_its_dropdown_without_leaving_the_row() {
    let mut sharing = opened(Some(export(&[], &[])));
    let row = |sharing: &Sharing| {
        let placed = placed(sharing);
        let index = sharing
            .lines()
            .iter()
            .position(|l| matches!(l, Line::Available(_)))
            .unwrap();
        (placed.choice(index), placed.rows[index].0)
    };
    let (short, _) = row(&sharing);
    assert!(short.width >= paint::CHOICE);
    let mut long = status(Some(Export {
        available: Availability::Only(Lan::parse(ZT).unwrap()),
        ..export(&[], &[])
    }));
    long.people.networks = Some(vec![Reachable {
        kind: Reach::ZeroTier,
        network: Lan::parse(ZT),
        name: "gaming-pc-with-a-long-name".into(),
        interface: String::new(),
        addresses: vec!["10.147.17.5".parse().unwrap()],
        zerotier_private: Some(true),
        shares: vec![],
    }]);
    sharing.status = Some(long);
    let (wide, line) = row(&sharing);
    assert!(wide.width > short.width, "{wide:?} {short:?}");
    assert!(wide.right() <= line.right() && wide.x > line.x + 60);
    render(&sharing);
}
