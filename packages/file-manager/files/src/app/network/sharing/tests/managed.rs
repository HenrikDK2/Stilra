use super::*;

fn inspected(current: Option<Share>) -> Status {
    Status {
        host: "nixos".into(),
        owner: "henrik".into(),
        accounts: vec!["henrik".into(), "alex".into(), "sam".into()],
        managed: true,
        eligible: true,
        current,
        blocked_at: None,
    }
}
fn export() -> Export {
    Export {
        owner: "henrik".into(),
        name: "henrik-shared".into(),
        path: "/home/henrik/Shared".into(),
        readers: vec!["henrik".into()],
        writers: vec![],
        available: Default::default(),
    }
}
fn managed() -> Sharing {
    let mut d = Sharing::new(export().path);
    d.receive(Ok(inspected(Some(Share::Managed(export())))));
    d
}

#[test]
fn private_folder_starts_self_only_and_password_is_independent() {
    let mut dialog = Sharing::new(export().path);
    let mut s = inspected(None);
    s.blocked_at = Some(dialog.path.clone());
    dialog.receive(Ok(s));
    assert!(!dialog.enabled(Add));
    assert!(!dialog.enabled(Extra));
    assert!(!dialog.enabled(Address));
    dialog.activate(Password);
    assert!(dialog.password.is_some());
    assert!(dialog.edit().is_none());
    assert!(dialog.pending.is_none());
    dialog.password = None;
    let mut expected = export();
    expected.name = "Shared".into();
    assert!(
        matches!(dialog.activate(Primary),Some(Effect::Submit(a)) if *a==Action::Apply{before:None,after:Some(expected)})
    );
}

#[test]
fn owner_cannot_be_removed_and_other_grants_are_drafts_until_save() {
    let mut dialog = managed();
    assert!(!dialog.enabled(Primary));
    dialog.choose(2);
    assert_eq!(dialog.people.len(), 1);
    assert!(dialog.page == Page::Managed);
    dialog.activate(Add);
    assert_eq!(dialog.accounts, ["alex", "sam"]);
    dialog.activate(Primary);
    assert_eq!(dialog.people[1], ("alex".into(), Access::ReadOnly));
    key(&mut dialog, bindings::ENTER);
    key(&mut dialog, bindings::DOWN);
    key(&mut dialog, bindings::ENTER);
    let mut expected = export();
    expected.writers.push("alex".into());
    assert!(
        matches!(dialog.activate(Primary), Some(Effect::Submit(a)) if *a==Action::Apply{before:Some(export()),after:Some(expected)})
    );
    assert!(dialog.pending.is_none());
    dialog.choose(2);
    assert!(dialog.page == Page::Revoke);
    key(&mut dialog, bindings::ENTER);
    assert_eq!(dialog.people.len(), 2);
    dialog.choose(2);
    dialog.activate(Primary);
    assert_eq!(dialog.people.len(), 1);
    assert!(!dialog.enabled(Primary));
}

#[test]
fn rename_keeps_saved_address_and_confirmation_stops_original_share() {
    let mut dialog = managed();
    dialog.name.select_all();
    dialog.name.replace("Photos");
    assert!(
        matches!(dialog.activate(Address),Some(Effect::Copy(Address,s)) if s=="smb://nixos/henrik-shared")
    );
    dialog.activate(Extra);
    key(&mut dialog, bindings::ENTER);
    assert_eq!(dialog.name.value(), "Photos");
    assert!(dialog.page == Page::Managed);
    dialog.activate(Extra);
    key(&mut dialog, bindings::RIGHT);
    assert!(
        matches!(key(&mut dialog,bindings::ENTER),Some(Effect::Submit(a)) if *a==Action::Apply{before:Some(export()),after:None})
    );
}

#[test]
fn transfer_never_removes_configuration_and_rechecks_before_owner_only_creation() {
    let mut dialog = Sharing::new(export().path);
    let mut configured = inspected(Some(Share::Configured(export().name)));
    configured.managed = false;
    configured.owner.clear();
    dialog.receive(Ok(configured.clone()));
    assert!(dialog.page == Page::Transfer);
    assert!(!dialog.enabled(Extra));
    assert!(dialog.activate(Primary).is_none());
    assert_eq!(dialog.copy_value(Enable).as_deref(), Some(ENABLE));
    assert_eq!(
        dialog.copy_value(Remove).as_deref(),
        Some("services.samba.settings.\"henrik-shared\"")
    );
    dialog.activate(Secondary);
    dialog.choose(1);
    dialog.activate(Primary);
    assert!(matches!(dialog.activate(Primary),Some(Effect::Submit(a)) if *a==Action::Inspect));
    dialog.receive(Ok(configured));
    assert!(dialog.page == Page::Conflict);
    assert!(matches!(dialog.activate(Primary),Some(Effect::Submit(a)) if *a==Action::Inspect));
    dialog.receive(Ok(inspected(None)));
    assert!(dialog.page == Page::Ready);
    assert_eq!(dialog.access, Access::ReadWrite);
    assert!(!dialog.enabled(Add));
    let mut expected = export();
    expected.writers = std::mem::take(&mut expected.readers);
    assert!(
        matches!(dialog.activate(Primary),Some(Effect::Submit(a)) if *a==Action::Apply{before:None,after:Some(expected)})
    );
}

#[test]
fn permission_picker_and_other_controls_match_paint() {
    let mut text = Text::new("Inter", "monospace");
    for units in [120, 138, 240] {
        let mut d = managed();
        let scale = Scale::from_units(units);
        let bounds = Rect::new(0, 0, 640, 420);
        let raster = bounds.scaled(scale).raster();
        let mut px = vec![0xff20242c; (raster.width * raster.height) as usize];
        for i in 0..3 {
            let l = d.layout(&mut text, bounds);
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut px,
                bounds,
                scale,
                |b| d.paint(b, bounds),
            );
            assert!(l.modal.bounds().bottom() <= bounds.bottom());
            assert!(l.hit(&d, &mut text, l.person(&d, i).center()) == Some(Target::Person(i)));
            d.clicked(Target::Person(i));
            for (idx, r) in l.permissions(&d, i).options(0) {
                assert!(l.hit(&d, &mut text, r.center()) == Some(Target::Option(idx)));
            }
            d.clicked(Target::Option(1));
            if i < 2 {
                assert!(
                    l.hit(&d, &mut text, l.rect(&d, Add).center()) == Some(Target::Button(Add))
                );
                d.activate(Add);
                d.activate(Primary);
            }
        }
        assert_eq!(d.people.len(), 3);
        assert!(!d.enabled(Add));
        assert!(d.scroll.offset() > 0);
    }
}

#[test]
fn configured_share_outside_management_scope_never_offers_transfer() {
    let mut dialog = Sharing::new(export().path);
    let mut configured = inspected(Some(Share::Configured(export().name)));
    configured.eligible = false;
    configured.managed = false;
    dialog.receive(Ok(configured));
    assert!(dialog.page == Page::Restricted);
    assert!(!dialog.enabled(Extra));
    assert!(!dialog.enabled(Enable));
    assert!(!dialog.enabled(Remove));
    assert!(matches!(dialog.activate(Primary), Some(Effect::Close)));
}

#[test]
fn password_reply_preserves_folder_draft_and_ignores_stale_requests() {
    let mut network = Network::default();
    let mut dialog = managed();
    dialog.name.select_all();
    dialog.name.replace("Photos");
    dialog.activate(Password);
    network.active = crate::app::network::Active::Sharing(Box::new(dialog));
    network.token = 26;
    assert!(!network.finish_password(25, Ok(())));
    assert!(network.active.sharing().unwrap().password.is_some());
    assert!(network.finish_password(26, Err(AdminError::Denied)));
    assert!(network.active.sharing().unwrap().password.is_some());
    network.token = 27;
    assert!(!network.finish_password(26, Ok(())));
    assert!(network.finish_password(27, Ok(())));
    let d = network.active.sharing().unwrap();
    assert!(d.password.is_none());
    assert_eq!(d.name.value(), "Photos");
    assert!(d.password_notice_until.is_some());
    assert!(d.enabled(Primary));
    assert!(!network.finish_password(27, Err(AdminError::Failed)));
}

#[test]
fn stationary_pointer_rechecks_save_after_keys_and_cancel_after_switching_cards() {
    use stilra_app::ui::interact::PointerHit;
    let mut text = Text::new("Inter", "monospace");
    let mut d = managed();
    let bounds = Rect::new(0, 0, 592, 420);
    let layout = d.layout(&mut text, bounds);
    let (x, y) = layout.rect(&d, Primary).center();
    let hit =
        |d: &mut Sharing, text: &mut Text| d.retarget(text, bounds, f64::from(x), f64::from(y));
    assert!(matches!(hit(&mut d, &mut text), PointerHit::None));
    d.choose(1);
    assert!(matches!(hit(&mut d, &mut text), PointerHit::Action(())));
    assert_eq!(d.focus.stop(), Name as usize);
    assert!(d.pending.is_none());
    d.activate(Extra);
    assert!(matches!(hit(&mut d, &mut text), PointerHit::None));
    assert!(d.page == Page::Stop);
    assert_eq!(d.focus.stop(), Secondary as usize);
}

#[test]
fn pointer_tint_interpolates_and_reduced_motion_settles_without_idle_frames() {
    let mut dialog = managed();
    let target = Target::Button(Password);
    dialog.pointer.track(Some(target), 0);
    assert!(dialog.advance(40_000_000, true));
    let middle = dialog.pointer.amount(target, dialog.sample);
    assert!(middle > 0.0);
    assert!(!dialog.advance(200_000_000, true));
    assert!(dialog.pointer.amount(target, dialog.sample) > middle);
    dialog.pointer.track(None, 210_000_000);
    assert!(!dialog.advance(220_000_000, false));
    assert_eq!(dialog.pointer.amount(target, dialog.sample), 0.0);
}

#[test]
fn transfer_collision_allows_rename_without_replacing_the_other_share() {
    let mut dialog = Sharing::new(export().path);
    dialog.receive(Ok(inspected(Some(Share::Configured(export().name)))));
    dialog.choose(1);
    dialog.activate(Primary);
    dialog.receive(Ok(inspected(None)));
    assert!(dialog.page == Page::Ready);
    dialog.receive(Err(Error::Admin(AdminError::Conflict)));
    assert!(dialog.page == Page::NameConflict);
    assert!(dialog.activate(Primary).is_none());
    assert!(!dialog.enabled(Primary));
    assert!(!dialog.enabled(Extra));
    dialog.edit().unwrap().replace("Other");
    let mut expected = export();
    expected.name = "Other".into();
    expected.writers = std::mem::take(&mut expected.readers);
    assert!(
        matches!(dialog.activate(Primary),Some(Effect::Submit(a)) if *a==Action::Apply{before:None,after:Some(expected)})
    );
}

#[test]
fn moved_sharing_heading_reserves_password_and_dropdown_hits() {
    let mut text = Text::new("Inter", "monospace");
    let mut dialog = managed();
    let bounds = Rect::new(0, 0, 980, 768).offset(125, -36);
    let layout = dialog.layout(&mut text, bounds);
    let (card, heading) = dialog.drag_area(&mut text, bounds);
    assert_eq!(card, layout.modal.bounds());
    assert!(heading.contains(card.x + 40, card.y + 42));
    let point = layout.rect(&dialog, Password).center();
    assert!(!heading.contains(point.0, point.1));
    assert!(matches!(
        layout.hit(&dialog, &mut text, point),
        Some(Target::Button(Password))
    ));
    dialog.choice = Some(0);
    assert_eq!(dialog.drag_area(&mut text, bounds), (card, Rect::default()));
    dialog.choice = None;
    dialog.activate(Password);
    let (prompt, heading) = dialog.drag_area(&mut text, bounds);
    assert_eq!(prompt, password::modal(bounds).bounds());
    assert!(heading.contains(prompt.x + 40, prompt.y + 42));
}
