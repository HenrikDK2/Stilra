use std::path::Path;

use super::*;
use stilra_app::{text_field::Credential, ui::Rect};

pub(super) fn entry(uri: &str) -> Entry {
    let location = Location::parse(uri).unwrap();
    Entry {
        name: location.label(),
        location,
    }
}

pub(super) fn prompt() -> mount::Prompt {
    mount::Prompt::new(
        1 | 2 | 4 | 16,
        "default-user".into(),
        "default-domain".into(),
    )
}

pub(super) fn listing(token: u64, location: &str) -> Network {
    let mut dialog = Dialog::new();
    dialog.location = Location::parse(location).unwrap();
    dialog.phase = Phase::Listing;
    Network {
        dialog: Some(dialog),
        service: None,
        token,
        stop: None,
    }
}

#[test]
fn old_discovery_cannot_replace_the_new_server_or_reopen_a_closed_dialog() {
    let old = Location::parse("smb://old-server").unwrap();
    let current = Location::parse("smb://current-server").unwrap();
    let mut network = listing(42, current.uri());

    assert!(!network.listed(41, &old, vec![entry("smb://old-server/share")], 0));
    assert!(!network.listed(42, &old, vec![entry("smb://old-server/share")], 0));
    assert!(network.listed(42, &current, vec![entry("smb://current-server/share")], 0));
    let dialog = network.dialog.as_ref().unwrap();
    assert_eq!(
        dialog.entries[0].location.uri(),
        "smb://current-server/share"
    );
    assert_eq!(dialog.selected, Some(0));

    network.dialog = None;
    assert!(!network.listed(42, &current, vec![entry("smb://current-server/other")], 0));
    assert!(!network.open());
}

#[test]
fn untouched_address_opens_the_selection_and_an_edited_address_opens_that_target() {
    let mut network = listing(4, "network:///");
    assert!(network.listed(4, &Location::root(), vec![entry("smb://server")], 0));
    let dialog = network.dialog.as_mut().unwrap();

    assert!(dialog.enabled(Focus::Open));
    assert_eq!(dialog.chosen().unwrap().uri(), "smb://server/");
    dialog.address.select_all();
    dialog.address.replace("smb://other-server/share");
    assert_eq!(dialog.chosen().unwrap().uri(), "smb://other-server/share");
    dialog.phase = Phase::Listing;
    assert!(dialog.enabled(Focus::Address));
    assert!(dialog.enabled(Focus::Open));
    dialog.address.select_all();
    dialog
        .address
        .replace("smb://user:password@other-server/share");
    assert!(!dialog.enabled(Focus::Open));
}

#[test]
fn programmatic_address_changes_replace_the_complete_field() {
    let mut dialog = Dialog::new();

    for address in [
        "smb://server/",
        "smb://server/share",
        "smb://server/share",
        "smb://server/",
        "",
    ] {
        dialog.set_address(address);
        assert_eq!(dialog.address.value(), address);
    }

    dialog.address.replace("smb://user:password@server/share");
    dialog.set_address("");
    assert!(dialog.address.is_empty());
}

#[test]
fn password_never_enters_the_ordinary_clipboard_edit_route() {
    let mut network = Network {
        dialog: Some(Dialog::new()),
        service: None,
        token: 0,
        stop: None,
    };
    let dialog = network.dialog.as_mut().unwrap();
    dialog.authentication = Some(Authentication::new(1, prompt()));
    dialog.focus.goto(Focus::Password as usize, 0);
    network.credential().unwrap().insert('x');

    assert!(network.text_edit().is_none());
    assert_eq!(network.credential().unwrap().value(), "x");
    network
        .dialog
        .as_mut()
        .unwrap()
        .focus
        .goto(Focus::Username as usize, 0);
    assert_eq!(network.text_edit().unwrap().value(), "default-user");
    assert!(network.credential().is_none());
}

#[test]
fn retry_preserves_identity_and_discards_the_submitted_password() {
    let mut auth = Authentication::new(1, prompt());
    auth.username.select_all();
    auth.username.replace("chosen-user");
    auth.domain.select_all();
    auth.domain.replace("chosen-domain");
    auth.password.insert('x');
    let answer = auth.take_answer();

    assert!(matches!(
        &answer,
        mount::Answer::Credentials { password, .. } if password.text() == "x"
    ));
    assert!(auth.password.is_empty());
    drop(answer);
    auth.update(2, prompt());
    assert_eq!(auth.username.value(), "chosen-user");
    assert_eq!(auth.domain.value(), "chosen-domain");
    assert!(auth.password.is_empty());
    assert_eq!(auth.challenge, Some(2));

    auth.password = Credential::field(32);
    auth.password.insert('y');
    auth.guest = true;
    assert!(matches!(auth.take_answer(), mount::Answer::Anonymous));
    assert!(auth.password.is_empty());
}

#[test]
fn smb_input_bypasses_local_completion_without_changing_local_paths() {
    let mut pathbar = crate::app::pathbar::PathBar::default();

    for address in ["smb://server/share", "SMB://server", " smb://server "] {
        pathbar.edit = Some(TextEdit::new(address.into(), 0));
        assert!(is_address(address));
        assert!(!pathbar.can_complete(Path::new("/tmp")));
    }

    pathbar.edit = Some(TextEdit::new("/tmp/smb-folder".into(), 0));
    assert!(pathbar.can_complete(Path::new("/tmp")));
    assert!(!is_address("/tmp/smb://server"));
}

#[test]
fn network_controls_fit_the_minimum_window() {
    for area in [Rect::new(0, 0, 640, 420), Rect::new(0, 0, 1240, 780)] {
        let geometry = layout::Geometry::new(area);
        let auth = Authentication::new(1, prompt());
        let content = geometry.modal.content();

        assert!(geometry.list.bottom() <= content.bottom());
        assert_eq!(geometry.location.right() + 8, geometry.refresh.x);
        assert_eq!(geometry.refresh.right(), geometry.address.right());
        assert!(auth.guest_area(&geometry).bottom() <= content.bottom());
        assert!(geometry.actions[0].y >= content.bottom());
        assert!(geometry.modal.bounds().bottom() <= area.bottom());
    }
}
