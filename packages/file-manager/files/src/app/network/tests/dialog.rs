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
fn keyboard_reveal_and_row_hits_agree_through_resize_and_back() {
    let mut network = folders();
    let dialog = network.dialog.as_mut().unwrap();
    dialog.focus.goto(Focus::Entries as usize, 0);
    for area in [SMALL, LARGE, SMALL] {
        dialog.resize(area);
        dialog.scroll.set_animate(false);
        dialog.step(isize::MAX, 1);
        let geometry = Geometry::for_dialog(area, dialog);
        assert_eq!(dialog.scroll.visible().end, 9);
        let last = geometry.row(dialog.scroll.row_top(8));
        assert!(last.y >= geometry.list.y);
        assert!(last.bottom() <= geometry.list.bottom());
        assert!(geometry.list.bottom() + 16 <= geometry.actions[0].y);
        assert!(dialog.activation() == Some(Target::Entry(8)));
        assert_eq!(dialog.primary_label(), "Connect");
        assert_eq!(
            dialog.primary_destination().unwrap().uri(),
            "smb://studio/share-8"
        );
        assert!(dialog.target(&geometry, last.x, last.bottom() - 1) == Some(Target::Entry(8)));
        assert!(dialog.target(&geometry, last.x, last.bottom()).is_none());

        let first = dialog.scroll.first();
        dialog.enter_manual(2);
        dialog.focus.goto(Focus::Location as usize, 3);
        assert!(dialog.activation() == Some(Target::Parent));
        dialog.leave_manual(4);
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
    network.dialog.as_mut().unwrap().enter_manual(0);
    for area in [SMALL, LARGE] {
        let dialog = network.dialog.as_ref().unwrap();
        let geometry = Geometry::for_dialog(area, dialog);
        let address = geometry.address;
        assert!(
            network.field_at(&geometry, address.x + 12, address.bottom() - 8)
                == Some(Focus::Address)
        );
        assert!(
            network
                .field_at(&geometry, address.x + 12, address.y + 4)
                .is_none()
        );
        let (x, y) = geometry.back.center();
        assert!(dialog.target(&geometry, x, y) == Some(Target::Parent));
        assert!(
            address.bottom() + 8 + stilra_app::ui::widgets::Modal::BODY_LINE
                <= geometry.actions[0].y
        );
        assert!(geometry.modal.bounds().bottom() <= area.bottom());
    }
}

#[test]
fn dragging_the_thumb_over_a_folder_scrolls_without_activating_it() {
    use stilra_app::wl::{BUTTON_LEFT, PointerEvent};
    let mut network = folders();
    let dialog = network.dialog.as_mut().unwrap();
    dialog.resize(SMALL);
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
    let (x, y) = (geometry.list.x + 24, track.bottom() - 8);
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
    assert_eq!(dialog.selected, Some(0));
    assert!(!dialog.scroll_pointer(button(true, x, y), &geometry));
}

#[test]
fn browser_controls_remain_separate_from_the_last_row() {
    let mut network = folders();
    let dialog = network.dialog.as_mut().unwrap();
    for area in [SMALL, LARGE] {
        let geometry = Geometry::for_dialog(area, dialog);
        assert!(geometry.location.right() + 8 <= geometry.refresh.x);
        assert_eq!(geometry.refresh.right(), geometry.list.right());
        assert!(geometry.location.bottom() <= geometry.list.y);
        assert!(geometry.manual.right() < geometry.actions[0].x);
        assert!(geometry.track().bottom() <= geometry.modal.content().bottom());
        assert!(geometry.actions[0].y >= geometry.modal.content().bottom());
        assert!(geometry.modal.bounds().bottom() <= area.bottom() - 16);
        let (x, y) = geometry.manual.center();
        assert!(dialog.target(&geometry, x, y) == Some(Target::Manual));
    }
}

#[test]
fn background_results_cannot_redirect_a_manual_submission_or_back() {
    use stilra_app::ui::interact::PointerHit;
    let root = Location::root();
    let mut network = listing(12, root.uri());
    let draft = "smb://studio/Projects";
    for phase in [Phase::Listing, Phase::Discovering] {
        let dialog = network.dialog.as_mut().unwrap();
        dialog.phase = phase;
        dialog.enter_manual(0);
        dialog.set_address(draft);
        assert!(!dialog.enabled(Focus::Refresh));
        let open = PointerHit::Action(Target::Open);
        dialog.focus.goto(Focus::Open as usize, 1);
        dialog.pointer.button(open, true, 1);

        assert!(!network.accepts_mount(12));
        assert!(!network.listed(11, &root, vec![entry("smb://old")], 2));
        assert!(network.listed(12, &root, vec![entry("smb://nearby")], 3));
        let dialog = network.dialog.as_mut().unwrap();
        assert!(dialog.manual && dialog.focus() == Focus::Open);
        assert_eq!(dialog.address.value(), draft);
        assert!(dialog.pointer.button(open, false, 4).1 == Some(Target::Open));
        assert_eq!(dialog.primary_destination().unwrap().uri(), draft);

        dialog.leave_manual(5);
        assert!(dialog.focus() == Focus::Entries);
        assert_eq!(dialog.primary_destination().unwrap().uri(), "smb://nearby/");
        assert!(!network.accepts_mount(12));
    }
}

#[test]
fn mount_replies_require_a_current_connection_outside_the_editor() {
    let mut network = listing(7, "smb://studio/Projects");
    network.dialog.as_mut().unwrap().phase = Phase::Connecting;
    assert!(network.accepts_mount(7));
    assert!(!network.accepts_mount(6));
    let dialog = network.dialog.as_mut().unwrap();
    dialog.enter_manual(0);
    dialog.set_address("smb://typed/share");
    assert!(!network.accepts_mount(7));
    // Back from an interrupted connection starts a fresh request to the server.
    let dialog = network.dialog.as_mut().unwrap();
    dialog.leave_manual(1);
    assert_eq!(dialog.server().uri(), "smb://studio/");
    network.token = 8;
    assert!(!network.accepts_mount(7));
    assert!(network.accepts_mount(8));
    network.dialog = None;
    assert!(!network.accepts_mount(8));
}

#[test]
fn a_pending_prompt_can_still_receive_its_own_mount_timeout() {
    let mut network = listing(12, "smb://studio/Projects");
    let dialog = network.dialog.as_mut().unwrap();
    assert!(dialog.authenticate(12, 1, prompt()).is_none());
    assert!(dialog.phase == Phase::Ready);
    assert!(!network.accepts_mount(11));
    assert!(network.accepts_mount(12));
    let dialog = network.dialog.as_mut().unwrap();
    dialog.authentication.as_mut().unwrap().challenge = None;
    assert!(!network.accepts_mount(12));
}
