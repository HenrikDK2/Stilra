use super::*;
use files_ops::gvfs::{GvfsDeviceType, SmbLabel};
use std::path::Path;
use stilra_app::wl::{PointerEvent, seat::ScrollSource};

fn place(name: &str) -> Place {
    Place {
        path: format!("/home/sam/{name}").into(),
        name: name.into(),
        available: true,
        trash_count: None,
    }
}

fn share(server: &str) -> Drive {
    Drive {
        points: vec![format!("/mnt/{server}").into()],
        gvfs: Some(GvfsDeviceType::Smb),
        smb: Some(SmbLabel {
            share: "Projects".into(),
            server: server.into(),
        }),
        ..Default::default()
    }
}

fn fixture() -> Sidebar {
    let local = Drive {
        name: "System".into(),
        points: vec!["/".into()],
        ..Default::default()
    };
    Sidebar {
        places: [
            "Home",
            "Desktop",
            "Downloads",
            "Documents",
            "Music",
            "Pictures",
            "Videos",
            "Trash",
        ]
        .map(place)
        .into(),
        bookmarks: vec![place("Design"), place("Receipts")],
        drives: vec![local, share("studio")],
        ..Default::default()
    }
}

const AREA: Rect = Rect::new(0, 52, 240, 638);
const NARROW: Rect = Rect::new(0, 52, 160, 338);

#[test]
fn shared_geometry_keeps_headings_browse_and_destinations_aligned() {
    let bar = fixture();
    let rows = bar.rows(AREA).collect::<Vec<_>>();
    assert_eq!(rows.len(), 18);
    for (index, label, top) in [
        (0, "Places", 60),
        (9, "Network", 352),
        (13, "Bookmarks", 496),
        (16, "Devices", 596),
    ] {
        assert!(matches!(rows[index].1, Row::Section(_, title) if title == label));
        assert_eq!(rows[index].0, Rect::new(12, top, 216, 24));
    }
    assert!(matches!(rows[10].1, Row::Network));
    assert!(matches!(rows[11].1, Row::ShareFolder));
    assert!(matches!(rows[12].1,Row::Drive(d) if network::is_share(d)));
    assert!(matches!(rows[17].1,Row::Drive(d) if !network::is_share(d)));
    assert_eq!(rows[11].0.height, 32);
    assert_eq!(rows[17].0.height, 60);
    assert_eq!(layout::child(rows[11].0), Rect::new(24, 408, 204, 32));
}

#[test]
fn browse_is_an_action_with_no_drop_destination_even_in_the_indent() {
    let mut bar = fixture();
    let at = (13, 392);
    assert_eq!(
        bar.pointer_target(AREA, at),
        Some(Rect::new(12, 376, 216, 32))
    );
    assert_eq!(bar.cursor_at(AREA, at), Some(10));
    assert!(bar.drop_target(AREA, at).is_none());
    assert!(bar.context_target(AREA, at).is_none());
    assert!(bar.insertion(AREA, at, false).is_none());
    assert!(matches!(bar.click(AREA, at, None), Some(Action::Network)));
    assert!(matches!(
        bar.keyboard_target(AREA, 10, None),
        Some(Action::Network)
    ));
}

#[test]
fn collapsing_network_removes_its_children_only_and_preserves_bookmark_slots() {
    let mut bar = fixture();
    bar.drives.push(share("backup"));
    assert_eq!(bar.rows(AREA).nth(12).unwrap().0.height, 44);
    assert_eq!(bar.rows(AREA).nth(13).unwrap().0.height, 44);
    assert_eq!(bar.insertion(AREA, (30, 364), false), None);
    bar.click(AREA, (16, 364), None);
    assert_eq!(bar.sections.open_amount(NETWORK), 0.);
    let rows = bar.rows(AREA).collect::<Vec<_>>();
    assert!(matches!(rows[10].1, Row::Section(BOOKMARKS, _)));
    assert_eq!(bar.insertion(AREA, rows[10].0.center(), false), Some(0));
    assert_eq!(bar.insertion(AREA, rows[13].0.center(), false), Some(2));
    assert!(matches!(rows[14].1,Row::Drive(d) if !network::is_share(d)));
    bar.keyboard_target(AREA, 9, Some(0));
    bar.sections.advance(50_000_000);
    assert!((0.4..0.6).contains(&bar.sections.open_amount(NETWORK)));
    bar.sections.advance(100_000_000);
    assert_eq!(bar.sections.open_amount(NETWORK), 1.);
    assert_eq!(bar.keyboard_index(AREA, usize::MAX), 18);
}

#[test]
fn reduced_motion_reveals_offscreen_destinations_and_clips_pointer_and_drop_targets() {
    let mut bar = fixture();
    let last = bar.keyboard_index(NARROW, usize::MAX);
    assert_eq!(last, 17);
    let at = bar.rows(NARROW).last().unwrap().0.center();
    assert!(bar.cursor_at(NARROW, at).is_none());
    assert!(bar.pointer_target(NARROW, at).is_none());
    assert!(bar.drop_target(NARROW, at).is_none());
    assert!(bar.click(NARROW, at, None).is_none());
    bar.reveal(NARROW, last, None);
    assert!(bar.scroll > 0);
    assert!(bar.scroll_deadline(0).is_none());
    let tail = bar.rows(NARROW).last().unwrap().0;
    assert!(tail.bottom() <= NARROW.bottom());
    assert_eq!(bar.cursor_at(NARROW, tail.center()), Some(last));
    assert!(
        matches!(bar.keyboard_target(NARROW,last,None),Some(Action::Open(path)) if path == Path::new("/"))
    );
    bar.reveal(NARROW, 0, None);
    assert_eq!(bar.scroll, 0);
    bar.reveal(NARROW, last, None);
    assert!(bar.advance_scroll(AREA, 0, false));
    assert_eq!(bar.scroll, 0);
}

#[test]
fn animated_reveal_settles_and_does_not_override_subsequent_manual_scroll() {
    let mut bar = fixture();
    let index = bar
        .entered_share(NARROW, Path::new("/mnt/studio/subfolder"))
        .unwrap();
    bar.reveal(NARROW, index, Some(0));
    assert!(bar.scroll_deadline(0).is_some());
    for step in 1..=240 {
        if !bar.advance_scroll(NARROW, step * 16_666_667, true) {
            break;
        }
    }
    assert!(bar.scroll_deadline(0).is_none());
    assert!(bar.rows(NARROW).nth(index).unwrap().0.bottom() <= NARROW.bottom());
    let wheel = PointerEvent::Scroll {
        vertical: -10.,
        horizontal: 0.,
        source: ScrollSource::Wheel,
        notches: (0., -1.),
        stop: (false, false),
        time: 1,
    };
    let max = bar.layout(NARROW).0;
    let before = bar.scroll;
    assert!(bar.driver.input(&mut bar.scroll, max, false, wheel));
    assert!(bar.scroll < before);
    assert_eq!(
        bar.entered_share(NARROW, Path::new("/mnt/studio/next")),
        None
    );
}

#[test]
fn asynchronous_mount_changes_keep_keyboard_destination() {
    let mut bar = fixture();
    let key = |i| scroll::Destination::from_row(bar.rows(NARROW).nth(i).unwrap().1);
    let studio = key(12);
    let pinned = key(14);
    bar.drives.insert(0, share("backup"));
    assert_eq!(studio.index(&bar, NARROW), Some(13));
    assert_eq!(pinned.index(&bar, NARROW), Some(15));
    bar.reveal(NARROW, 13, None);
    assert!(
        matches!(bar.keyboard_target(NARROW,13,None),Some(Action::Open(path)) if path == Path::new("/mnt/studio"))
    );
    bar.drives.pop();
    assert_eq!(studio.index(&bar, NARROW), None);
    assert_eq!(pinned.index(&bar, NARROW), Some(14));
}

#[test]
fn folder_pickers_hide_actions_that_cannot_run() {
    let mut bar = fixture();
    bar.network_actions = NetworkActions::Connect;
    assert!(
        !bar.rows(AREA)
            .any(|(_, row)| matches!(row, Row::ShareFolder))
    );
    let connect = bar
        .rows(AREA)
        .position(|(_, row)| matches!(row, Row::Network))
        .unwrap();
    assert!(matches!(
        bar.keyboard_target(AREA, connect, None),
        Some(Action::Network)
    ));
    bar.network_actions = NetworkActions::LocalOnly;
    assert!(!bar.rows(AREA).any(|(_, row)| matches!(
        row,
        Row::Network | Row::ShareFolder | Row::Saved(_) | Row::Section(NETWORK, _)
    )));
    assert!(
        !bar.rows(AREA)
            .any(|(_, row)| matches!(row, Row::Drive(drive) if network::is_share(drive)))
    );
    assert!(
        bar.rows(AREA)
            .any(|(_, row)| matches!(row, Row::Bookmark(_)))
    );
}

#[test]
fn shared_device_root_has_distinct_local_and_device_menus() {
    use crate::app::menu::MenuKind;
    let path = Path::new("/mnt/disk");
    let mut bar = Sidebar::default();
    bar.drives.push(Drive {
        name: "Disk".into(),
        points: vec![path.to_owned()],
        ..Default::default()
    });
    bar.local_shares.push(files_ops::devices::LocalShare {
        name: "Files".into(),
        path: path.to_owned(),
    });
    let local = bar
        .rows(AREA)
        .find(|(_, row)| matches!(row, Row::Local(_)))
        .unwrap()
        .0
        .center();
    let disk = bar
        .rows(AREA)
        .find(|(_, row)| matches!(row, Row::Drive(_)))
        .unwrap()
        .0
        .center();
    assert!(matches!(bar.context_target(AREA,local), Some((MenuKind::LocalShare, p)) if p == path));
    assert!(matches!(bar.context_target(AREA,disk), Some((MenuKind::Device, p)) if p == path));
}
