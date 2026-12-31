#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

mod layout;
mod people;
mod reach;
mod zerotier;

use super::{choices::Effect, *};
use files_ops::devices::sharing::{Device, People, Runtime, Unsafe, Why};
use stilra_app::keymap as bindings;
use stilra_app::ui::IconKind;
use stilra_app::{
    ui::{Scale, Shapes, Text, Theme},
    wl::KeyEvent,
};

const BOUNDS: Rect = Rect::new(0, 0, 1000, 700);

pub(super) fn person(account: &str, name: &str, disabled: bool) -> Person {
    Person {
        account: account.into(),
        name: name.into(),
        owner: 1000,
        uid: 60706,
        disabled,
        pending: None,
        permission: Default::default(),
    }
}

pub(super) fn export(readers: &[&str], writers: &[&str]) -> Export {
    Export {
        owner: "alex".into(),
        name: "Photos".into(),
        path: "/home/alex/Pictures/Photos".into(),
        readers: readers.iter().map(|s| s.to_string()).collect(),
        writers: writers.iter().map(|s| s.to_string()).collect(),
        available: Availability::Private,
    }
}

pub(super) fn status(current: Option<Export>) -> Status {
    Status {
        host: "studio".into(),
        current: current.map(Share::Managed),
        owner: "alex".into(),
        accounts: vec![],
        managed: true,
        eligible: true,
        blocked_at: None,
        refusal: None,
        people: People {
            people: vec![
                person("anna-k7f3", "Anna", false),
                person("ben-x2q9", "Ben", false),
            ],
            ..People::default()
        },
        issued: None,
    }
}

pub(super) fn opened(current: Option<Export>) -> Sharing {
    let mut sharing = Sharing::new(
        "/home/alex/Pictures/Photos".into(),
        Rect::new(40, 60, 104, 120),
        stilra_time::TimeZone::utc(),
    );
    sharing.pending = Some(Action::Inspect);
    sharing.receive(&Action::Inspect, Ok(status(current)));
    sharing
}

pub(super) fn key(sharing: &mut Sharing, sym: u32) -> Option<Effect> {
    let mut text = Text::hermetic();
    let event = KeyEvent {
        key: 0,
        sym,
        text: None,
        mods: Default::default(),
        repeated: false,
    };
    sharing.key(&mut text, Scale::ONE, BOUNDS, event)
}

pub(super) fn submitted(effect: Option<Effect>) -> Action {
    match effect {
        Some(Effect::Submit(action)) => *action,
        _ => panic!("expected a submission"),
    }
}

pub(super) fn render(sharing: &Sharing) {
    let (mut text, theme, mut shapes) = (Text::hermetic(), Theme::default(), Shapes::default());
    for scale in [Scale::ONE, Scale::from_integer(2)] {
        let raster = BOUNDS.scaled(scale).raster();
        let mut pixels = vec![0; (raster.width * raster.height) as usize];
        stilra_app::ui::widgets::Widgets::new(&mut text, &theme, &mut shapes).draw(
            &mut pixels,
            BOUNDS,
            scale,
            |b| sharing.paint(b, BOUNDS),
        );
        assert!(pixels.iter().any(|p| *p != 0));
    }
}

#[test]
fn sharing_starts_off_and_asks_once_on_an_unknown_network() {
    let mut sharing = opened(None);
    assert_eq!(sharing.focus, Focus::Switch);
    assert!(
        !sharing
            .lines()
            .iter()
            .any(|l| matches!(l, Line::Property(_, "Address", _)))
    );
    render(&sharing);
    sharing.here = Some(Here {
        network: Lan::parse("wifi:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:486f6d65").unwrap(),
        name: "Home".into(),
        wifi: true,
        addresses: vec!["192.168.0.146".parse().unwrap()],
    });
    assert!(key(&mut sharing, bindings::ENTER).is_none());
    assert_eq!(sharing.question, Some(Question::Ask));
    assert_eq!(sharing.focus, Focus::Button(0));
    render(&sharing);
    let trust = submitted(sharing.answer(true));
    assert!(matches!(trust, Action::People(Change::Trust(_, ref name)) if name == "Home"));
    assert!(matches!(
        sharing.then,
        Some(Action::Apply {
            before: None,
            after: Some(_)
        })
    ));
    assert!(sharing.starting());
    // "Not this one" shares on private networks only, without asking again.
    let mut other = opened(None);
    other.here = sharing.here.clone();
    key(&mut other, bindings::ENTER);
    let create = submitted(key(&mut other, bindings::ENTER));
    assert!(other.declined);
    let Action::Apply {
        after: Some(row), ..
    } = create
    else {
        panic!()
    };
    assert_eq!(row.available, Availability::Private);
    assert!(row.readers.is_empty() && row.writers.is_empty());
}

#[test]
fn shared_focus_lands_on_the_address_and_stopping_asks_with_cancel_focused() {
    let mut sharing = opened(Some(export(&["anna-k7f3"], &["ben-x2q9"])));
    assert_eq!(sharing.focus, Focus::Line(0));
    let address = Line::Property(IconKind::Plug, "Address", "smb://studio/Photos".into());
    assert_eq!(sharing.lines()[0], address);
    assert!(matches!(
        key(&mut sharing, bindings::ENTER),
        Some(Effect::Copy(0, _))
    ));
    render(&sharing);
    sharing.focus = Focus::Switch;
    key(&mut sharing, bindings::ENTER);
    assert_eq!(sharing.question, Some(Question::Stop));
    assert!(sharing.lines().contains(&Line::Caption(
        "Anna and Ben lose access. Files stay here.".into()
    )));
    render(&sharing);
    assert!(key(&mut sharing, bindings::ENTER).is_none());
    assert_eq!(sharing.question, None);
    sharing.focus = Focus::Switch;
    key(&mut sharing, bindings::ENTER);
    assert!(key(&mut sharing, bindings::RIGHT).is_none());
    let stop = submitted(key(&mut sharing, bindings::ENTER));
    assert!(matches!(
        stop,
        Action::Apply {
            before: Some(_),
            after: None
        }
    ));
}

#[test]
fn adding_a_person_shows_their_password_and_puts_them_on_the_share() {
    let mut sharing = opened(Some(export(&[], &[])));
    let add = sharing
        .lines()
        .iter()
        .position(|l| *l == Line::Add)
        .unwrap();
    sharing.activate_line(add);
    assert_eq!(sharing.focus, Focus::Line(add));
    "Cleo"
        .chars()
        .for_each(|c| sharing.name.as_mut().unwrap().insert(c));
    let request = submitted(key(&mut sharing, bindings::ENTER));
    assert_eq!(request, Action::People(Change::Add("Cleo".into())));
    sharing.pending = Some(request.clone());
    let mut reply = status(Some(export(&[], &[])));
    reply.people.people.push(person("cleo-abcd", "Cleo", false));
    reply.issued = Some(Issued {
        account: "cleo-abcd".into(),
        password: "7Kq4m-Z2xPt-9wAbc-DeFgh".into(),
    });
    let follow = sharing.receive(&request, Ok(reply.clone())).unwrap();
    let Action::Apply {
        after: Some(row), ..
    } = follow.clone()
    else {
        panic!()
    };
    assert_eq!(row.readers, ["cleo-abcd"]);
    sharing.pending = Some(follow.clone());
    reply.issued = None;
    reply.current = Some(Share::Managed(*row));
    assert!(sharing.receive(&follow, Ok(reply)).is_none());
    assert!(sharing.name.is_none());
    assert!(
        sharing
            .lines()
            .contains(&Line::Secret("7Kq4m-Z2xPt-9wAbc-DeFgh".into()))
    );
    // The account the person signs in with is shown, copyable, before the password.
    let lines = sharing.lines();
    let account = lines
        .iter()
        .position(|l| *l == Line::Account("cleo-abcd".into()));
    assert_eq!(
        account.map(|i| i + 1),
        lines.iter().position(|l| matches!(l, Line::Secret(_)))
    );
    let lines = sharing.lines();
    let secret = lines.iter().position(|l| matches!(l, Line::Secret(_)));
    assert_eq!(
        lines.get(secret.unwrap() + 1),
        Some(&Line::Caption(
            "Send Cleo the address, username and password.".into()
        ))
    );
    render(&sharing);
}

#[test]
fn risky_availability_warns_and_unsafe_folders_explain_without_a_switch() {
    let mut sharing = opened(Some(export(&[], &[])));
    assert!(
        sharing
            .choose(
                Opened::Available,
                menus::Choice::Available(Availability::All)
            )
            .is_none()
    );
    assert_eq!(sharing.question, Some(Question::Risk(Availability::All)));
    let Action::Apply {
        after: Some(row), ..
    } = submitted(sharing.answer(true))
    else {
        panic!()
    };
    assert_eq!(row.available, Availability::All);

    let mut unsafe_folder = opened(None);
    let mut reply = status(None);
    reply.refusal = Some(Unsafe::PrivateKeys(".ssh"));
    unsafe_folder.pending = Some(Action::Inspect);
    unsafe_folder.receive(&Action::Inspect, Ok(reply));
    assert_eq!(
        unsafe_folder.lines(),
        [Line::Caption(
            "Holds private keys (.ssh), so it can’t be shared.".into()
        )]
    );
    assert!(unsafe_folder.switch(BOUNDS).is_none());
    assert!(unsafe_folder.toggle().is_none());
    render(&unsafe_folder);
    assert!(matches!(
        key(&mut unsafe_folder, bindings::ESC),
        Some(Effect::Close)
    ));
}
