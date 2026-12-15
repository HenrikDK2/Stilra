mod dialog;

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
        sharing: None,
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
fn the_manual_address_is_only_used_while_the_editor_is_open() {
    let mut network = listing(4, "network:///");
    assert!(network.listed(4, &Location::root(), vec![entry("smb://server")], 0));
    let dialog = network.dialog.as_mut().unwrap();

    assert!(dialog.enabled(Focus::Open));
    assert_eq!(dialog.chosen().unwrap().uri(), "smb://server/");
    assert!(!dialog.enabled(Focus::Address));
    dialog.enter_manual(0);
    assert!(dialog.focus() == Focus::Address);
    assert!(!dialog.enabled(Focus::Open));
    assert!(!dialog.enabled(Focus::Entries));
    dialog.address.select_all();
    dialog.address.replace("smb://other-server/share");
    assert_eq!(dialog.chosen().unwrap().uri(), "smb://other-server/share");
    dialog.leave_manual(1);
    assert!(dialog.enabled(Focus::Entries));
    assert_eq!(dialog.primary_destination().unwrap().uri(), "smb://server/");
    dialog.enter_manual(2);
    assert_eq!(dialog.address.value(), "smb://other-server/share");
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
        sharing: None,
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
fn nearby_omits_known_servers_but_entering_one_still_lists_every_share() {
    use files_ops::{devices::Drive, gvfs::SmbLabel};
    let mut sidebar = crate::app::sidebar::Sidebar::default();
    sidebar
        .saved_shares
        .push(entry("smb://NAS:445/Music/Albums"));
    let runtime = stilra_os::xdg::runtime_dir()
        .filter(|root| root.is_absolute())
        .unwrap_or_else(|| format!("/run/user/{}", stilra_sys::peercred::effective_uid()).into());
    sidebar.drives.push(Drive {
        gvfs: Some(files_ops::gvfs::GvfsDeviceType::Smb),
        smb: Some(SmbLabel {
            server: "vault".into(),
            share: "docs".into(),
        }),
        points: vec![runtime.join("gvfs/smb-share:server=vault,share=docs,user=alex,port=1445")],
        ..Drive::default()
    });
    for root in ["network:///", "wsdd:///", "dns-sd://local/", "smb:///"] {
        let mut rows = vec![
            entry("smb://nas/"),
            entry("smb://vault:1445/"),
            entry("smb://vault/"),
            entry("smb://peer/"),
        ];
        browse::omit_known_servers(&Location::parse(root).unwrap(), &mut rows, &sidebar);
        assert_eq!(rows, [entry("smb://vault/"), entry("smb://peer/")]);
    }
    let mut shares = vec![entry("smb://nas/Music"), entry("smb://nas/New")];
    browse::omit_known_servers(
        &Location::parse("smb://nas/").unwrap(),
        &mut shares,
        &sidebar,
    );
    assert_eq!(shares, [entry("smb://nas/Music"), entry("smb://nas/New")]);
}

#[test]
fn refresh_never_redirects_enter_when_the_selected_server_disappears() {
    let root = Location::root();
    for focus in [Focus::Open, Focus::Entries] {
        let mut network = listing(42, root.uri());
        assert!(network.listed(42, &root, Vec::new(), 0));
        network.dialog.as_mut().unwrap().phase = Phase::Discovering;
        assert!(network.listed(42, &root, vec![entry("smb://nas/")], 1));
        let dialog = network.dialog.as_mut().unwrap();
        assert_eq!(dialog.selected, Some(0));
        dialog.focus.goto(focus as usize, 2);
        let rows = || vec![entry("smb://a/"), entry("smb://b/")];
        for snapshot in [rows(), rows(), Vec::new(), rows()] {
            network.dialog.as_mut().unwrap().phase = Phase::Discovering;
            assert!(network.listed(42, &root, snapshot, 3));
            let dialog = network.dialog.as_ref().unwrap();
            assert!(dialog.selected.is_none());
            assert!(!dialog.enabled(Focus::Open));
            assert!(!matches!(
                dialog.activation(),
                Some(Target::Entry(_) | Target::Open)
            ));
        }
        let dialog = network.dialog.as_mut().unwrap();
        dialog.focus.goto(Focus::Entries as usize, 4);
        dialog.step(1, 5);
        assert!(dialog.activation() == Some(Target::Entry(0)));
        dialog.step(1, 6);
        assert_eq!(dialog.primary_destination().unwrap().uri(), "smb://b/");
    }
}
