use super::{layout::Geometry, *};

const SMALL: Rect = Rect::new(0, 0, 640, 420);
const LARGE: Rect = Rect::new(11, 17, 1240, 780);

fn folders() -> Network {
    let uri = "smb://studio/";
    let mut network = listing(4, uri);
    let entries = (0..9)
        .map(|index| entry(&format!("smb://studio/share-{index}")))
        .collect();
    assert!(network.listed(4, &Location::parse(uri).unwrap(), entries, 0));
    network
}

#[test]
fn tab_preserves_a_typed_share_until_the_user_chooses_a_folder() {
    let mut network = folders();
    let dialog = network.active.browse_mut().unwrap();
    dialog.set_address("smb://studio");
    assert_eq!(dialog.primary_label(), "Connect");
    assert!(!dialog.enabled(Focus::Open));
    dialog.set_address("smb://studio/Other");
    dialog.focus.goto(Focus::Entries as usize, 0);
    dialog.focus_row(0);
    assert_eq!(dialog.address.value(), "smb://studio/Other");
    assert!(dialog.activation() == Some(Target::Entry(0)));
    dialog.step(1, 1);
    assert_eq!(dialog.address.value(), "smb://studio/share-1");
}

#[test]
fn keyboard_reveal_and_row_hits_agree_through_resize_and_back() {
    let mut network = folders();
    let dialog = network.active.browse_mut().unwrap();
    dialog.focus.goto(Focus::Entries as usize, 0);
    for area in [SMALL, LARGE, SMALL] {
        dialog.scroll.set_animate(false);
        dialog.step(isize::MAX, 1);
        let geometry = Geometry::for_dialog(area, dialog);
        assert_eq!(dialog.scroll.visible().end, 9);
        let last = geometry.row(dialog.scroll.row_top(8));
        assert!(last.y >= geometry.list.y);
        assert!(last.bottom() <= geometry.list.bottom());
        assert!(geometry.list.bottom() + 24 == geometry.modal.bounds().bottom());
        assert!(dialog.activation() == Some(Target::Entry(8)));
        assert_eq!(dialog.primary_label(), "Connect");
        assert_eq!(
            dialog.primary_destination().unwrap().uri(),
            "smb://studio/share-8"
        );
        assert!(dialog.target(&geometry, last.x, last.bottom() - 1) == Some(Target::Entry(8)));
        assert!(dialog.target(&geometry, last.x, last.bottom()).is_none());

        let first = dialog.scroll.first();
        dialog.focus_address(2);
        dialog.focus.goto(Focus::Location as usize, 3);
        assert!(dialog.activation() == Some(Target::Parent));
        dialog.focus.goto(Focus::Entries as usize, 4);
        assert_eq!(dialog.scroll.first(), first);
        assert_eq!(dialog.selected, Some(8));
        dialog.step(isize::MIN, 5);
        assert_eq!(dialog.scroll.first(), 0);
        assert_eq!(dialog.selected, Some(0));
    }
}

#[test]
fn manual_input_and_notices_fit_above_the_actions() {
    let mut network = folders();
    network.active.browse_mut().unwrap().focus_address(0);
    for area in [SMALL, LARGE] {
        let dialog = network.active.browse().unwrap();
        let geometry = Geometry::for_dialog(area, dialog);
        let address = geometry.address;
        assert!(
            network.field_at(&geometry, address.x + 12, address.bottom() - 8)
                == Some(Focus::Address)
        );
        assert!(
            network
                .field_at(&geometry, address.x + 12, address.y - 1)
                .is_none()
        );
        let (x, y) = geometry.back.center();
        assert!(dialog.target(&geometry, x, y) == Some(Target::Parent));
        assert!(address.right() + 8 == geometry.actions[1].x);
        assert!(geometry.modal.bounds().bottom() <= area.bottom());
    }
}

#[test]
fn dragging_the_thumb_over_a_folder_scrolls_without_activating_it() {
    use stilra_app::wl::{BUTTON_LEFT, PointerEvent};
    let mut network = folders();
    let dialog = network.active.browse_mut().unwrap();

    let geometry = Geometry::for_dialog(SMALL, dialog);
    let track = geometry.track();
    let button = |pressed: bool, x: i32, y: i32| PointerEvent::Button {
        button: BUTTON_LEFT,
        pressed,
        x: f64::from(x),
        y: f64::from(y),
    };
    assert!(dialog.scroll_pointer(button(true, track.x, track.y + 12), &geometry));
    assert_eq!(dialog.scroll.offset(), 0);
    let (x, y) = (geometry.list.x + 24, track.bottom() - 1);
    assert!(dialog.scroll_pointer(
        PointerEvent::Move {
            x: f64::from(x),
            y: f64::from(y)
        },
        &geometry
    ));
    assert_eq!(dialog.scroll.offset(), dialog.scroll.max());
    assert!(dialog.target(&geometry, x, y) == Some(Target::Entry(8)));
    assert!(dialog.scroll_pointer(button(false, x, y), &geometry));
    assert_eq!(dialog.selected, None);
    assert!(!dialog.scroll_pointer(button(true, x, y), &geometry));
}

#[test]
fn browser_controls_remain_separate_from_the_last_row() {
    let mut network = folders();
    let dialog = network.active.browse_mut().unwrap();
    for area in [SMALL, LARGE] {
        let geometry = Geometry::for_dialog(area, dialog);
        assert!(geometry.location.right() + 8 <= geometry.refresh.x);
        assert_eq!(geometry.refresh.right() + 4, geometry.list.right());
        assert!(geometry.location.bottom() <= geometry.list.y);
        assert!(geometry.track().bottom() <= geometry.modal.bounds().bottom());
        assert!(geometry.modal.bounds().bottom() <= area.bottom() - 16);
        let (x, y) = geometry.actions[0].center();
        assert!(dialog.target(&geometry, x, y) == Some(Target::Cancel));
    }
}

#[test]
fn background_results_cannot_redirect_a_manual_submission_or_back() {
    use stilra_app::ui::interact::PointerHit;
    let root = Location::root();
    let mut network = listing(12, root.uri());
    let draft = "smb://studio/Projects";
    for phase in [Phase::Listing, Phase::Discovering] {
        let dialog = network.active.browse_mut().unwrap();
        dialog.phase = phase;
        dialog.focus_address(0);
        dialog.set_address(draft);
        assert!(!dialog.enabled(Focus::Refresh));
        let open = PointerHit::Action(Target::Open);
        dialog.focus.goto(Focus::Open as usize, 1);
        dialog.pointer.button(open, true, 1);

        assert!(!network.accepts_mount(12));
        assert!(!network.listed(11, &root, vec![entry("smb://old")], 2));
        assert!(network.listed(12, &root, vec![entry("smb://nearby")], 3));
        let dialog = network.active.browse_mut().unwrap();
        assert!(dialog.focus() == Focus::Open);
        assert_eq!(dialog.address.value(), draft);
        assert!(dialog.pointer.button(open, false, 4).1 == Some(Target::Open));
        assert_eq!(dialog.primary_destination().unwrap().uri(), draft);

        dialog.focus.goto(Focus::Entries as usize, 5);
        dialog.step(0, 5);
        assert!(dialog.focus() == Focus::Entries);
        assert_eq!(dialog.primary_destination().unwrap().uri(), draft);
        assert!(dialog.activation() == Some(Target::Entry(0)));
        assert!(!network.accepts_mount(12));
    }
}

#[test]
fn mount_replies_require_a_current_connection_outside_the_editor() {
    let mut network = listing(7, "smb://studio/Projects");
    network.active.browse_mut().unwrap().phase = Phase::Connecting;
    assert!(network.accepts_mount(7));
    assert!(!network.accepts_mount(6));
    let dialog = network.active.browse_mut().unwrap();
    assert!(!dialog.enabled(Focus::Address));
    dialog.phase = Phase::Ready;
    dialog.focus_address(0);
    dialog.set_address("smb://typed/share");
    assert!(!network.accepts_mount(7));
    let dialog = network.active.browse_mut().unwrap();
    assert_eq!(dialog.server().uri(), "smb://studio/");
    dialog.phase = Phase::Connecting;
    network.token = 8;
    assert!(!network.accepts_mount(7));
    assert!(network.accepts_mount(8));
    network.active = Active::Closed;
    assert!(!network.accepts_mount(8));
}

#[test]
fn a_pending_prompt_can_still_receive_its_own_mount_timeout() {
    let mut network = listing(12, "smb://studio/Projects");
    let dialog = network.active.browse_mut().unwrap();
    assert!(dialog.authenticate(12, 1, prompt()).is_none());
    assert!(dialog.phase == Phase::Ready);
    assert!(!network.accepts_mount(11));
    assert!(network.accepts_mount(12));
    let dialog = network.active.browse_mut().unwrap();
    dialog.authentication.as_mut().unwrap().challenge = None;
    assert!(!network.accepts_mount(12));
}

#[test]
fn stationary_pointer_follows_draft_and_connection_state() {
    use stilra_app::ui::interact::PointerHit;
    let mut network = folders();
    let geometry = Geometry::for_dialog(SMALL, network.active.browse().unwrap());
    let (x, y) = geometry.actions[1].center();
    let (tx, ty) = geometry.address.center();
    assert!(network.hit(&geometry, x, y).1 == PointerHit::None);
    assert!(network.hit(&geometry, tx, ty).1 == PointerHit::Text);
    network
        .active
        .browse_mut()
        .unwrap()
        .set_address("studio/Other");
    assert!(network.hit(&geometry, x, y).1 == PointerHit::Action(Target::Open));
    network.active.browse_mut().unwrap().phase = Phase::Connecting;
    assert!(network.hit(&geometry, x, y).1 == PointerHit::None);
    assert!(network.hit(&geometry, tx, ty).1 == PointerHit::None);
}
