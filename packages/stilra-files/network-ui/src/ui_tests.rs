#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use stilra_app::ui::{Rect, Scale, Text, interact::PointerHit};

use super::{
    tests::{entry, listing, prompt},
    *,
};

#[test]
fn typing_wins_over_nearby_results_and_host_and_share_actions_differ() {
    let mut network = listing(7, "network:///");
    assert!(network.listed(7, &Location::root(), vec![entry("smb://server")], 0));
    let dialog = network.active.browse_mut().unwrap();
    assert!(dialog.focus() == Focus::Address);
    assert!(!dialog.enabled(Focus::Open));
    assert!(dialog.enabled(Focus::Entries));
    dialog.set_address("192.0.2.45");
    assert_eq!(
        dialog.primary_destination().unwrap().uri(),
        "smb://192.0.2.45/"
    );
    assert_eq!(dialog.primary_label(), "Open");
    for invalid in [
        "192.0.2.999",
        "smb:///Projects",
        "smb://user:secret@studio/share",
    ] {
        dialog.set_address(invalid);
        assert!(dialog.primary_destination().is_none());
        assert!(dialog.address_error().is_some());
    }
    dialog.set_address(r"\\typed\share");
    assert!(dialog.address_error().is_none());
    assert_eq!(
        dialog.primary_destination().unwrap().uri(),
        "smb://typed/share"
    );
    assert_eq!(dialog.primary_label(), "Connect");
    assert!(dialog.activation() == Some(Target::Open));
}

#[test]
fn retry_and_sign_in_actions_describe_the_operation_they_perform() {
    let mut dialog = Dialog::new();
    dialog.error = Some("Network service unavailable.".into());
    assert!(dialog.enabled(Focus::Refresh));
    assert!(!dialog.enabled(Focus::Open));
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
    assert!(dialog.enabled(Focus::Open));
    assert!(!dialog.enabled(Focus::Guest));
    dialog.authentication.as_mut().unwrap().guest = false;
    assert!(!dialog.enabled(Focus::Password));
    dialog.authenticate(2, 2, prompt());
    assert!(dialog.enabled(Focus::Password));
    assert_eq!(dialog.primary_label(), "Sign in");
}

#[test]
fn discovery_updates_preserve_the_draft_selected_uri_focus_and_scroll() {
    let root = Location::root();
    let mut network = listing(9, root.uri());
    network.active.browse_mut().unwrap().discovery = Discovery::start(&root, 0);
    let entries = || (0..20).map(|index| entry(&format!("smb://server-{index}")));
    assert!(network.listed(9, &root, entries().collect(), 0));
    let dialog = network.active.browse_mut().unwrap();
    dialog.selected = Some(10);
    dialog.scroll.jump_to_row(8);
    dialog.focus_address(0);
    assert!(dialog.enabled(Focus::Entries));
    dialog.set_address("smb://typed/share");
    dialog.focus.goto(Focus::Address as usize, 0);
    dialog.phase = Phase::Discovering;
    assert!(dialog.enabled(Focus::Entries));
    assert!(dialog.enabled(Focus::Open));

    let updated = std::iter::once(entry("smb://new-server"))
        .chain(entries())
        .collect();
    assert!(network.listed(9, &root, updated, 5_000_000_000));
    let dialog = network.active.browse().unwrap();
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
    let dialog = network.active.browse_mut().unwrap();
    let hit = PointerHit::Action(Target::Entry(0));
    dialog.pointer.button(hit, true, 0);
    dialog.phase = Phase::Discovering;

    assert!(network.listed(12, &root, vec![entry("smb://old-server")], 1));
    let dialog = network.active.browse_mut().unwrap();
    assert!(dialog.pointer.button(hit, false, 2).1 == Some(Target::Entry(0)));
    dialog.pointer.button(hit, true, 3);
    dialog.phase = Phase::Discovering;
    assert!(network.listed(12, &root, vec![entry("smb://new-server")], 4));
    let dialog = network.active.browse_mut().unwrap();
    assert!(dialog.pointer.button(hit, false, 5).1.is_none());
}

#[test]
fn browser_targets_and_text_do_not_overlap_at_each_scale() {
    let font = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
    );
    let mut text = Text::new(font, font).without_fallback_discovery();
    let mut shapes = stilra_app::ui::Shapes::default();
    let theme = stilra_app::ui::Theme::default();
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        for width in [320, 384, 640, 1240] {
            let area = Rect::new(0, 0, width, 420);
            let mut network = listing(1, "network:///");
            let host = "smb://[2001:db8::1]:1445/";
            assert!(network.listed(1, &Location::root(), vec![entry(host)], 0));
            let dialog = network.active.browse_mut().unwrap();
            dialog.set_address(&format!("{host}Photos/Long-folder-name-at-every-scale"));
            let g = layout::Geometry::for_dialog(area, dialog);
            assert_eq!(g.actions[1].x - g.address.right(), 8);
            for (hit, target) in [
                (g.actions[0], Target::Cancel),
                (g.actions[1], Target::Open),
                (g.refresh, Target::Refresh),
                (g.row(0), Target::Entry(0)),
            ] {
                let (x, y) = hit.center();
                assert!(dialog.target(&g, x, y) == Some(target));
            }
            let (x, y) = g.address.center();
            assert!(dialog.target(&g, x, y).is_none());
            assert!(network.field_at(&g, x, y) == Some(Focus::Address));
            let raster = area.scaled(scale).raster();
            let mut pixels = vec![0; (raster.width * raster.height) as usize];
            stilra_app::ui::Widgets::new(&mut text, &theme, &mut shapes).draw(
                &mut pixels,
                area,
                scale,
                |b| network.paint(b, area, area, files_core::OverlayLayer::All),
            );
            let start = pixels.clone();
            let dialog = network.active.browse_mut().unwrap();
            dialog.location = dialog.chosen().unwrap();
            dialog.error = Some("Failed".into());
            stilra_app::ui::widgets::Widgets::new(&mut text, &theme, &mut shapes).draw(
                &mut pixels,
                area,
                scale,
                |b| network.paint(b, area, area, files_core::OverlayLayer::Card),
            );
            let button = g.actions[1].scaled(scale).raster();
            for y in button.y..button.y + button.height as i32 {
                let pos = (y * raster.width as i32 + button.x) as usize;
                assert_eq!(
                    pixels[pos..pos + button.width as usize],
                    start[pos..pos + button.width as usize]
                );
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
    dialog.listing = Location::parse("smb:///").unwrap();
    assert!(dialog.browser_message().starts_with("No servers found"));
    dialog.listing = Location::parse("smb://server").unwrap();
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

#[test]
fn refresh_keeps_a_visible_keyboard_target_in_view_without_resetting_scrolled_content() {
    let root = Location::root();
    let mut network = listing(8, root.uri());
    let entries = || {
        (0..20)
            .map(|i| entry(&format!("smb://server-{i}")))
            .collect::<Vec<_>>()
    };
    assert!(network.listed(8, &root, entries(), 0));
    let dialog = network.active.browse_mut().unwrap();
    dialog.scroll.set_animate(false);
    dialog.focus.goto(Focus::Entries as usize, 0);
    dialog.step(0, 0);
    dialog.phase = Phase::Discovering;
    let mut reordered = entries();
    reordered.rotate_left(1);
    assert!(network.listed(8, &root, reordered, 1));
    let dialog = network.active.browse_mut().unwrap();
    assert_eq!(dialog.selected, Some(19));
    assert!(dialog.scroll.visible().contains(&19));

    dialog.scroll.feed(|s| s.jump(69.0));
    dialog.phase = Phase::Discovering;
    assert!(network.listed(8, &root, entries(), 2));
    let dialog = network.active.browse_mut().unwrap();
    assert_eq!(dialog.scroll.offset(), 69);
    dialog.focus_address(3);
    dialog.focus.goto(Focus::Entries as usize, 4);
    dialog.step(0, 4);
    assert!(dialog.focus() == Focus::Entries);
    assert_eq!(dialog.selected, Some(0));
    assert_eq!(dialog.scroll.offset(), 0);
}

#[test]
fn credentials_are_rejected_but_folder_names_can_include_at() {
    let mut dialog = Dialog::new();
    dialog.set_address("smb://user:secret@studio/share");
    assert!(!dialog.enabled(Focus::Open));
    assert!(dialog.address_error().unwrap().contains("credentials"));
    dialog.set_address("smb://studio/share/folder@work");
    assert!(dialog.enabled(Focus::Open));
    dialog.focus_address(4);
    assert_eq!(
        dialog.address.selected_text(),
        "smb://studio/share/folder@work"
    );
}

#[test]
fn unchanged_discovery_does_not_snap_a_partly_visible_row_during_drag() {
    let root = Location::root();
    let mut network = listing(12, root.uri());
    let entries = || {
        (0..8)
            .map(|i| entry(&format!("smb://server-{i}")))
            .collect()
    };
    assert!(network.listed(12, &root, entries(), 0));
    let dialog = network.active.browse_mut().unwrap();
    dialog.focus.goto(Focus::Entries as usize, 0);
    dialog.scroll.set_animate(false);
    dialog.scroll.feed(|s| s.jump(9.));
    dialog.scrollbar_drag = Some(stilra_app::ui::scroll::thumb::Drag::Thumb { y: 120, scroll: 9 });
    dialog.phase = Phase::Discovering;
    assert!(network.listed(12, &root, entries(), 1));
    let dialog = network.active.browse().unwrap();
    assert!(dialog.scrollbar_drag.is_some());
    assert_eq!(dialog.scroll.offset(), 9);
}

#[test]
fn heading_drag_keeps_network_actions_and_credentials_aligned() {
    let mut network = listing(1, "smb://server/");
    let mut text = Text::hermetic();
    let bounds = Rect::new(0, 0, 1080, 780).offset(-128, 66);
    for authentication in [false, true] {
        let dialog = network.active.browse_mut().unwrap();
        if authentication {
            dialog.authenticate(2, 2, prompt());
        }
        let geometry = layout::Geometry::for_dialog(bounds, dialog);
        let (card, heading) = network.drag_area(&mut text, bounds).unwrap();
        assert_eq!(card, geometry.modal.bounds());
        assert!(heading.contains(card.x + 36, card.y + 34));
        let (x, y) = geometry.actions[0].center();
        assert!(!heading.contains(x, y));
        assert!(matches!(
            network.hit(&geometry, x, y).1,
            PointerHit::Action(Target::Cancel)
        ));
    }
}
