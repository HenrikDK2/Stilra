mod managed;
use super::requests::DialogUpdate;
use super::{input::Effect, *};
use crate::app::bindings;
use files_ops::devices::sharing::{Origin, Usershare};
use stilra_app::{
    ui::{Rect, Scale, Shapes, Text, Theme, Widgets},
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

fn status(owned: Option<bool>) -> Status {
    Status {
        host: "studio".into(),
        owner: String::new(),
        accounts: vec![],
        managed: false,
        eligible: false,
        blocked_at: None,
        current: owned.map(|owned| {
            let mut s = Usershare::owned("Team".into(), Access::ReadOnly);
            if !owned {
                s.origin = Origin::OtherUser;
            }
            Share::Usershare(s)
        }),
    }
}

fn fixture(owned: Option<bool>) -> Sharing {
    let mut dialog = Sharing::new("/home/alex/Projects".into());
    dialog.receive(Ok(status(owned)));
    dialog
}

fn key(dialog: &mut Sharing, sym: u32) -> Option<Effect> {
    dialog.key(KeyEvent {
        key: 0,
        sym,
        text: None,
        mods: Default::default(),
        repeated: false,
    })
}

#[test]
fn setup_only_retries_inspection_and_conflicts_preserve_the_edit() {
    let mut dialog = fixture(None);
    assert_eq!(dialog.address().as_deref(), Some("smb://studio/Projects"));
    assert!(
        matches!(key(&mut dialog,bindings::ENTER),Some(Effect::Submit(a)) if *a==Action::Create("Projects".into(),Access::ReadOnly))
    );
    dialog.receive(Err(Error::Conflict));
    assert_eq!(dialog.edit().unwrap().value(), "Projects");
    assert!(key(&mut dialog, bindings::ENTER).is_none());
    dialog.name.select_all();
    dialog.name.replace("Team");
    assert!(dialog.enabled(Primary));
    dialog.receive(Err(Error::Setup));
    assert!(dialog.edit().is_none());
    assert!(matches!(
        key(&mut dialog, bindings::ENTER),
        Some(Effect::Submit(a)) if *a==Action::Inspect
    ));
    assert_eq!(dialog.name.value(), "Team");
}

#[test]
fn stop_requires_a_separate_confirmation_for_the_owned_name() {
    let mut dialog = fixture(Some(true));
    assert!(
        matches!(dialog.activate(Address), Some(Effect::Copy(Address,value)) if value=="smb://studio/Team")
    );
    assert!(dialog.activate(Extra).is_none());
    assert!((dialog.page == Page::Stop));
    assert!(key(&mut dialog, bindings::ENTER).is_none());
    assert!(!(dialog.page == Page::Stop));
    dialog.activate(Extra);
    key(&mut dialog, bindings::RIGHT);
    assert!(
        matches!(key(&mut dialog,bindings::ENTER), Some(Effect::Submit(a)) if *a==Action::Stop("Team".into()))
    );
    dialog.pending = Some(Action::Stop("Team".into()));
    assert!(key(&mut dialog, bindings::ENTER).is_none());
    assert!(key(&mut dialog, bindings::ESC).is_none());
    dialog.receive(Err(Error::Changed));
    assert!(dialog.share().is_none());
    assert!(!(dialog.page == Page::Stop));
}

#[test]
fn other_accounts_shares_are_copyable_but_immutable() {
    let mut dialog = fixture(Some(false));
    assert!(!dialog.enabled(Secondary));
    assert!(dialog.edit().is_none());
    assert!(dialog.activate(Extra).is_none());
    assert!(matches!(
        key(&mut dialog, bindings::ENTER),
        Some(Effect::Close)
    ));
    key(&mut dialog, bindings::TAB);
    assert!(matches!(
        key(&mut dialog, bindings::ENTER),
        Some(Effect::Copy(Address, _))
    ));
    assert!(matches!(
        key(&mut dialog, bindings::ESC),
        Some(Effect::Close)
    ));
}

#[test]
fn sharing_controls_use_painted_geometry_across_scales() {
    let mut text = Text::new("Inter", "monospace");
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        for bounds in [Rect::new(0, 0, 640, 420), Rect::new(0, 0, 1024, 664)] {
            let raster = bounds.scaled(scale).raster();
            let mut px = vec![0xff20242c; (raster.width * raster.height) as usize];
            for mut dialog in [fixture(None), fixture(Some(true)), fixture(Some(false))] {
                Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                    &mut px,
                    bounds,
                    scale,
                    |b| dialog.paint(b, bounds),
                );
                let layout = dialog.layout(&mut text, bounds);
                assert!(layout.modal.bounds().bottom() <= bounds.bottom());
                let content = if dialog.creating() {
                    layout.rect(&dialog, Name)
                } else {
                    layout
                        .property(dialog.page, Address, &dialog.address().unwrap(), false)
                        .target(&mut text)
                };
                assert!(
                    layout.hit(&dialog, &mut text, content.center())
                        == Some(Target::Button(if dialog.creating() {
                            Name
                        } else {
                            Address
                        }))
                );
                let click = |rect: Rect, pressed| {
                    let (x, y) = rect.center();
                    PointerEvent::Button {
                        button: BUTTON_LEFT,
                        pressed,
                        x: f64::from(x),
                        y: f64::from(y),
                    }
                };
                let [secondary, _] = layout.buttons;
                let c = if dialog.enabled(Primary) {
                    Primary
                } else {
                    Extra
                };
                let primary = layout.rect(&dialog, c);
                assert!(
                    dialog
                        .pointer(&mut text, bounds, click(primary, true))
                        .2
                        .is_none()
                );
                assert!(
                    dialog
                        .pointer(&mut text, bounds, click(secondary, false))
                        .2
                        .is_none()
                );
                assert!(
                    dialog
                        .pointer(&mut text, bounds, click(primary, true))
                        .2
                        .is_none()
                );
                assert!(
                    dialog.pointer(&mut text, bounds, click(primary, false)).2
                        == Some(Target::Button(c))
                );
            }
        }
    }
}

#[test]
fn replies_are_bound_to_the_folder_generation_and_specific_request() {
    let path = PathBuf::from("/home/alex/Projects");
    let mut network = Network::default();
    let mut dialog = fixture(None);
    let request = Action::Create("Projects".into(), Access::ReadOnly);
    dialog.pending = Some(request.clone());
    network.token = 16;
    network.active = crate::app::network::Active::Sharing(Box::new(dialog));
    assert!(network.pending_share(15, &path, &request).is_none());
    assert!(
        network
            .pending_share(16, &path.join("nested"), &request)
            .is_none()
    );
    assert!(network.pending_share(16, &path, &Action::Inspect).is_none());
    assert!(network.pending_share(16, &path, &request).is_some());
    assert!(network.text_edit().is_none());
    network.active = crate::app::network::Active::Closed;
    assert!(network.pending_share(16, &path, &request).is_none());
    assert!(!network.open());
}

#[test]
fn stale_mutations_refresh_exports_without_changing_the_new_dialog() {
    let mut network = Network::default();
    let mut dialog = fixture(None);
    let path = dialog.path.clone();
    let create = Action::Create("Projects".into(), Access::ReadOnly);
    dialog.submitted(create.clone(), true);
    network.token = 16;
    network.active = crate::app::network::Active::Sharing(Box::new(dialog));

    let failed = network.finish_share(15, &path, &create, Err(Error::Failed));
    assert!(failed.refresh_mounts);
    assert!(matches!(failed.dialog, DialogUpdate::Ignore));
    let stale = network.finish_share(15, &path, &create, Ok(status(Some(true))));
    assert!(stale.refresh_mounts);
    assert!(matches!(stale.dialog, DialogUpdate::Ignore));
    let dialog = network.pending_share(16, &path, &create).unwrap();
    assert!(dialog.creating());
    assert!(dialog.failure.is_none());

    network.active = crate::app::network::Active::Closed;
    let stop = Action::Stop("Team".into());
    let closed = network.finish_share(16, &path, &stop, Ok(status(None)));
    assert!(closed.refresh_mounts);
    assert!(matches!(closed.dialog, DialogUpdate::Ignore));
}

#[test]
fn only_a_confirmed_stop_closes_the_dialog_and_inspection_never_refreshes() {
    let mut network = Network::default();
    let mut dialog = fixture(Some(true));
    let path = dialog.path.clone();
    let stop = Action::Stop("Team".into());
    dialog.submitted(stop.clone(), true);
    network.token = 16;
    network.active = crate::app::network::Active::Sharing(Box::new(dialog));
    let failure = network.finish_share(16, &path, &stop, Err(Error::Failed));
    assert!(failure.refresh_mounts);
    assert!(matches!(failure.dialog, DialogUpdate::Redraw));
    let dialog = network.active.sharing_mut().unwrap();
    assert_eq!(dialog.failure, Some(Error::Failed));
    dialog.submitted(Action::Inspect, true);
    let inspect = network.finish_share(16, &path, &Action::Inspect, Ok(status(Some(true))));
    assert!(!inspect.refresh_mounts);
    assert!(matches!(inspect.dialog, DialogUpdate::Redraw));
    network
        .active
        .sharing_mut()
        .unwrap()
        .submitted(stop.clone(), true);
    let success = network.finish_share(16, &path, &stop, Ok(status(None)));
    assert!(success.refresh_mounts);
    assert!(matches!(success.dialog, DialogUpdate::Close));
}

#[test]
fn rejected_submission_leaves_no_pending_mutation_and_retries_with_inspection() {
    let mut dialog = fixture(None);
    dialog.submitted(Action::Create("Projects".into(), Access::ReadOnly), false);
    assert!(dialog.pending.is_none());
    assert_eq!(dialog.failure, Some(Error::Failed));
    assert!(matches!(
        key(&mut dialog, bindings::ENTER),
        Some(Effect::Submit(a)) if *a==Action::Inspect
    ));
}

#[test]
fn replacing_a_share_dialog_rejects_replies_even_with_the_same_token() {
    use crate::app::network::{Active, tests::listing};
    let mut network = listing(42, "smb://studio/");
    let location = network.active.browse().unwrap().location.clone();
    let mut dialog = fixture(None);
    let path = dialog.path.clone();
    let action = Action::Create("Projects".into(), Access::ReadOnly);
    dialog.submitted(action.clone(), true);
    network.active = Active::Sharing(Box::new(dialog));
    assert!(!network.listed(42, &location, vec![], 0));
    assert!(network.pending_share(42, &path, &action).is_some());
    network.active = Active::Browse(Box::new(crate::app::network::Dialog::new()));
    let reply = network.finish_share(42, &path, &action, Err(Error::Failed));
    assert!(reply.refresh_mounts);
    assert!(matches!(reply.dialog, DialogUpdate::Ignore));
    assert!(!network.finish_password(42, Ok(())));
    assert!(network.active.browse().is_some());
}
