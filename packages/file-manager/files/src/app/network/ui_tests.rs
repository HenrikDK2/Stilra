use stilra_app::ui::{Rect, Scale, Text, interact::PointerHit, text::Style};

use super::{
    tests::{entry, listing, prompt},
    *,
};

#[test]
fn enter_at_the_unchanged_root_uses_the_selected_server() {
    let mut network = listing(7, "network:///");
    assert!(network.listed(7, &Location::root(), vec![entry("smb://server")], 0));
    let dialog = network.dialog.as_mut().unwrap();
    dialog.focus.goto(Focus::Address as usize, 0);

    assert!(dialog.activation() == Some(Target::Open));
    assert_eq!(dialog.primary_destination().unwrap().uri(), "smb://server/");
    assert_eq!(dialog.primary_label(), "Browse");

    dialog.set_address("smb://typed/share");
    assert_eq!(
        dialog.primary_destination().unwrap().uri(),
        "smb://typed/share"
    );
    assert_eq!(dialog.primary_label(), "Connect");
    dialog.focus.goto(Focus::Entries as usize, 0);
    assert!(dialog.activation() == Some(Target::Entry(0)));
}

#[test]
fn retry_and_sign_in_actions_describe_the_operation_they_perform() {
    let mut dialog = Dialog::new();
    dialog.error = Some("Network service unavailable.".into());
    assert!(dialog.enabled(Focus::Open));
    assert_eq!(dialog.primary_destination(), Some(Location::root()));
    assert_eq!(dialog.primary_label(), "Retry");

    dialog.set_address("smb://server/share");
    assert_eq!(dialog.primary_label(), "Connect");
    dialog.location = Location::parse(dialog.address.value()).unwrap();
    dialog.error = None;
    dialog.authentication = Some(Authentication::new(1, prompt()));
    assert_eq!(dialog.authentication_title(), "Sign in to server");
    assert_eq!(dialog.primary_label(), "Sign in");
    dialog.authentication.as_mut().unwrap().guest = true;
    assert_eq!(dialog.primary_label(), "Connect");
    dialog.authentication.as_mut().unwrap().challenge = None;
    assert_eq!(dialog.primary_label(), "Retry");
}

#[test]
fn discovery_updates_preserve_the_draft_selected_uri_focus_and_scroll() {
    let root = Location::root();
    let mut network = listing(9, root.uri());
    network.dialog.as_mut().unwrap().discovery = Discovery::start(&root, 0);
    let entries = || (0..20).map(|index| entry(&format!("smb://server-{index}")));
    assert!(network.listed(9, &root, entries().collect(), 0));
    let dialog = network.dialog.as_mut().unwrap();
    dialog.resize(Rect::new(0, 0, 640, 420));
    dialog.selected = Some(10);
    dialog.scroll.jump_to_row(8);
    dialog.set_address("smb://typed/share");
    dialog.focus.goto(Focus::Address as usize, 0);
    dialog.phase = Phase::Discovering;
    assert!(dialog.enabled(Focus::Entries));
    assert!(dialog.enabled(Focus::Open));

    let updated = std::iter::once(entry("smb://new-server"))
        .chain(entries())
        .collect();
    assert!(network.listed(9, &root, updated, 5_000_000_000));
    let dialog = network.dialog.as_ref().unwrap();
    assert_eq!(dialog.address.value(), "smb://typed/share");
    assert!(dialog.focus() == Focus::Address);
    assert_eq!(dialog.scroll.first(), 8);
    assert_eq!(
        dialog.entries[dialog.selected.unwrap()].location.uri(),
        "smb://server-10/"
    );
    assert!(dialog.discovery.as_ref().unwrap().next_deadline().is_some());
}

#[test]
fn a_discovery_update_cancels_a_press_before_a_row_changes_destination() {
    let root = Location::root();
    let mut network = listing(12, root.uri());
    assert!(network.listed(12, &root, vec![entry("smb://old-server")], 0));
    let dialog = network.dialog.as_mut().unwrap();
    let hit = PointerHit::Action(Target::Entry(0));
    dialog.pointer.button(hit, true, 0);
    dialog.phase = Phase::Discovering;

    assert!(network.listed(12, &root, vec![entry("smb://new-server")], 1));
    let dialog = network.dialog.as_mut().unwrap();
    assert!(dialog.pointer.button(hit, false, 2).1.is_none());
}

#[test]
fn breadcrumb_pointer_and_keyboard_targets_match_visible_regions_at_each_scale() {
    let font = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
    );
    let mut text = Text::new(font, font).without_fallback_discovery();
    assert!(
        text.label("Network", Style::new(14, 450), 32, Scale::ONE)
            .is_some(),
        "the checked-in font fixture must shape breadcrumb labels"
    );
    for units in [120, 138, 240] {
        for width in [320, 640, 1240] {
            let mut network = listing(1, "smb://server/share");
            let area = Rect::new(0, 0, width, 420);
            network.relayout(area, &mut text, Scale::from_units(units));
            let dialog = network.dialog.as_mut().unwrap();
            let bounds = layout::Geometry::new(area).location;
            let targets: Vec<_> = dialog
                .navigation
                .destinations(&dialog.location)
                .map(|(index, area, location)| (index, area, location.clone()))
                .collect();
            if width >= 640 {
                assert_eq!(targets.len(), 2);
            }
            assert_eq!(
                dialog.navigation.selected(&dialog.location),
                targets.last().map(|(index, _, _)| *index)
            );
            for (index, hit, location) in targets {
                assert!(hit.x >= bounds.x - 1 && hit.right() <= bounds.right() + 1);
                assert_eq!(
                    dialog
                        .navigation
                        .hit(&dialog.location, hit.x + hit.width / 2, hit.y + 16),
                    Some(index)
                );
                dialog.navigation.select(index);
                dialog.focus.goto(Focus::Location as usize, 0);
                assert!(dialog.activation() == Some(Target::Location(index)));
                assert_eq!(
                    dialog.navigation.destination(index, &dialog.location),
                    Some(&location)
                );
            }
            dialog.navigation.step(&dialog.location, isize::MIN);
            if let Some(index) = dialog.navigation.selected(&dialog.location) {
                let first = dialog
                    .navigation
                    .destinations(&dialog.location)
                    .next()
                    .unwrap()
                    .0;
                assert_eq!(index, first);
            }
        }
    }
}

#[test]
fn discovery_empty_server_empty_and_missing_helper_have_distinct_guidance() {
    let mut dialog = Dialog::new();
    dialog.discovery = Discovery::start(&dialog.location, 0);
    assert!(dialog.browser_message().starts_with("Looking for servers"));
    dialog.discovery = None;
    assert!(dialog.browser_message().starts_with("No servers found"));
    dialog.location = Location::parse("smb:///").unwrap();
    assert!(dialog.browser_message().starts_with("No servers found"));
    dialog.location = Location::parse("smb://server").unwrap();
    assert!(
        dialog
            .browser_message()
            .starts_with("No shared folders found")
    );
    assert!(status::listing_error(std::io::ErrorKind::NotFound).contains("gio"));
    assert!(
        status::listing_error(std::io::ErrorKind::PermissionDenied).contains("full share address")
    );
}
