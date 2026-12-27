use super::*;
use crate::app::menu::MenuKind;
use files_ops::gvfs::SmbLabel;

fn share(path: &str, share: &str, server: &str) -> Drive {
    Drive {
        name: format!("{share} on {server}"),
        points: vec![path.into()],
        gvfs: Some(GvfsDeviceType::Smb),
        smb: Some(SmbLabel {
            share: share.into(),
            server: server.into(),
        }),
        ..Drive::default()
    }
}

#[test]
fn connected_shares_always_identify_the_host() {
    let mut bar = Sidebar::default();
    let studio = share("/mnt/Projects", "Projects", "studio.local");
    let backup = share("/mnt/backup/Projects", "Projects", "backup.local");
    bar.drives.push(studio.clone());
    bar.drives.push(Drive {
        name: "Projects".into(),
        points: vec!["/home".into()],
        ..Drive::default()
    });
    let mut unmounted = backup.clone();
    unmounted.points.clear();
    assert!(!is_share(&unmounted));
    bar.drives.push(unmounted);
    assert_eq!(super::share(&studio), ("Projects", Some("studio.local")));
    bar.drives.push(backup.clone());
    assert_eq!(super::share(&studio), ("Projects", Some("studio.local")));
    assert_eq!(super::share(&backup), ("Projects", Some("backup.local")));
    for (drive, expected) in [(&studio, "studio.local"), (&backup, "backup.local")] {
        let (_, host) = super::share(drive);
        assert_eq!(connection_label(host, true), expected);
        assert_eq!(
            connection_label(host, false),
            format!("Connected · {expected}")
        );
    }

    bar.drives.pop();
    assert_eq!(super::share(&studio), ("Projects", Some("studio.local")));
}

#[test]
fn labels_use_mount_fields_even_when_both_contain_on() {
    let mut bar = Sidebar::default();
    let first = share("/mnt/a", "Work on site", "NAS on LAN");
    bar.drives.push(first.clone());
    bar.drives.push(share("/mnt/b", "Work on site", "nas"));
    assert_eq!(super::share(&first), ("Work on site", Some("NAS on LAN")));
}

#[test]
fn active_share_and_capacity_match_the_deepest_mount() {
    let mut bar = Sidebar::default();
    let local = Drive {
        name: "System".into(),
        points: vec!["/".into()],
        ..Drive::default()
    };
    let remote = share("/mnt/Projects", "Projects", "studio.local");
    let path = Path::new("/mnt/Projects/2026");
    let disk = Space {
        total: 512,
        available: 189,
    };
    let reading = Space {
        total: 1024,
        available: 654,
    };
    bar.spaces.insert("/".into(), disk);
    bar.drives = vec![local, remote];
    let mount = Path::new("/mnt/Projects");
    assert_eq!(bar.active_share(mount), Some(mount));
    assert_eq!(bar.active_share(path), Some(mount));
    assert_eq!(
        bar.current_space(path),
        Some(("Projects on studio.local", None))
    );
    bar.spaces.insert(
        mount.into(),
        Space {
            total: 0,
            available: 0,
        },
    );
    assert_eq!(
        bar.current_space(path),
        Some(("Projects on studio.local", None))
    );
    bar.spaces.insert(mount.into(), reading);
    for _ in 0..2 {
        bar.drives.reverse();
        assert_eq!(
            bar.current_space(path),
            Some(("Projects on studio.local", Some(reading)))
        );
        let sibling = Path::new("/mnt/Projects-local");
        assert_eq!(bar.active_share(sibling), None);
        assert_eq!(bar.current_space(sibling), Some(("System", Some(disk))));
    }
}

#[test]
fn duplicate_host_lines_open_and_accept_drops_on_their_own_mount() {
    use crate::app::sidebar::{Action, Rect, Row};

    let mut bar = Sidebar::default();
    let area = Rect::new(0, 52, 160, 338);
    for server in ["studio.local", "backup.local"] {
        let path =
            format!("/run/user/1000/gvfs/smb-share:server={server},share=Projects,user=alice");
        bar.drives.push(share(&path, "Projects", server));
    }
    let rows = bar
        .rows(area)
        .enumerate()
        .filter_map(|(index, (rect, row))| match row {
            Row::Drive(drive) => Some((index, rect, drive.points[0].clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    for (index, rect, path) in rows {
        assert_eq!(rect.height, 44);
        let at = (rect.center().0, rect.bottom() - 6);
        assert!(matches!(bar.click(area, at, None), Some(Action::Open(p)) if p == path));
        assert!(
            matches!(bar.keyboard_target(area, index, None), Some(Action::Open(p)) if p == path)
        );
        assert!(matches!(bar.context_target(area, at), Some((MenuKind::Device, p)) if p == path));
        assert_eq!(bar.drop_target(area, at).unwrap().1, path);
    }
}

fn saved(uri: &str) -> files_ops::network::Entry {
    let location = files_ops::network::Location::parse(uri).unwrap();
    files_ops::network::Entry {
        name: location.label(),
        location,
    }
}

fn check_local_targets(
    bar: &mut Sidebar,
    area: crate::app::sidebar::Rect,
    index: usize,
    local: &Path,
) {
    use crate::app::sidebar::{Action, Row};
    let (rect, Row::Local(_)) = bar.rows(area).nth(index).unwrap() else {
        panic!()
    };
    let at = (rect.center().0, rect.bottom() - 4);
    assert!(matches!(bar.click(area,at,None),Some(Action::Open(p)) if p==local));
    assert!(matches!(bar.keyboard_target(area,index,None),Some(Action::Open(p)) if p==local));
    assert_eq!(bar.drop_target(area, at).unwrap().1, local);
    assert!(matches!(bar.context_target(area, at), Some((MenuKind::LocalShare, p)) if p == local));
    assert_eq!(bar.active_share(&local.join("nested")), Some(local));
    assert_eq!(bar.entered_share(area, local), Some(index));
    assert_eq!(bar.entered_share(area, local), None);
}

#[test]
fn shortcuts_keep_network_order_targets_and_focus_across_refresh() {
    use crate::app::sidebar::{Action, Rect, Row, scroll::Destination};

    let mut bar = Sidebar::with_width(160);
    let area = Rect::new(0, 0, 160, 400);
    let uri = "smb://studio.local/Photos";
    bar.local_shares.push(files_ops::devices::LocalShare {
        name: "Projects".into(),
        path: "/srv/projects".into(),
    });
    bar.saved_shares.push(saved(uri));
    bar.refresh_saved_shares();
    let mounted = share("/mnt/projects", "Projects", "nas.local");
    assert_eq!(super::share(&mounted), ("Projects", Some("nas.local")));
    bar.drives.push(mounted);
    let browse = bar
        .rows(area)
        .position(|(_, row)| matches!(row, Row::Network))
        .unwrap();
    let index = browse + 1;
    let local = Path::new("/srv/projects");
    check_local_targets(&mut bar, area, index, local);

    let (rect, row) = bar.rows(area).nth(index + 1).unwrap();
    let focus = Destination::from_row(row);
    let at = (rect.center().0, rect.bottom() - 4);
    assert!(matches!(bar.click(area,at,None),Some(Action::Saved(u)) if u==uri));
    assert!(matches!(bar.keyboard_target(area,index+1,None),Some(Action::Saved(u)) if u==uri));
    assert_eq!(bar.drop_target(area, at), None);
    assert!(bar.context_target(area, at).is_none());
    assert!(matches!(
        bar.rows(area).nth(index + 2).unwrap().1,
        Row::Drive(_)
    ));
    bar.local_shares.clear();
    assert_eq!(bar.active_share(local), None);
    assert_eq!(focus.index(&bar, area), Some(index));
}

#[test]
fn mounting_hides_only_matching_saved_root_until_disconnected() {
    let mut bar = Sidebar::default();
    let root = stilra_os::xdg::runtime_dir()
        .unwrap_or_else(|| format!("/run/user/{}", stilra_sys::peercred::effective_uid()).into());
    let point = root.join("gvfs/smb-share:server=studio.local,share=photos,user=alice");
    bar.drives
        .push(share(point.to_str().unwrap(), "Photos", "studio.local"));
    for path in [
        point.join("Trip"),
        root.join("gvfs/smb-share:server=studio.local,share=photos,user=bob"),
    ] {
        bar.bookmarks.push(files_ops::places::Place {
            name: "Photos".into(),
            path,
            available: false,
            trash_count: None,
        });
    }
    bar.saved_shares = vec![
        saved("smb://studio.local/Photos"),
        saved("smb://studio.local/Photos/Trip"),
        saved("smb://studio.local:1445/Photos"),
    ];
    bar.refresh_saved_shares();
    assert!(bar.bookmarks[0].available);
    assert!(!bar.bookmarks[1].available);
    assert_eq!(bar.visible_saved.len(), 2);
    assert_eq!(bar.visible_saved[0].entry.name, "Trip");
    assert_eq!(bar.visible_saved[1].detail, "Saved · studio.local:1445");
    assert_eq!(
        super::share(&bar.drives[0]),
        ("Photos", Some("studio.local"))
    );
    bar.drives.clear();
    bar.refresh_saved_shares();
    assert_eq!(bar.visible_saved.len(), 3);
    assert!(!bar.bookmarks[0].available);
}

#[test]
fn saved_labels_retain_bracketed_ipv6_and_only_nondefault_ports() {
    let mut bar = Sidebar {
        saved_shares: vec![
            saved("smb://[2001:db8::1]:1445/Photos"),
            saved("smb://[2001:db8::1]:445/Projects"),
        ],
        ..Default::default()
    };
    bar.refresh_saved_shares();
    assert_eq!(bar.visible_saved[0].detail, "Saved · [2001:db8::1]:1445");
    assert_eq!(bar.visible_saved[1].detail, "Saved · [2001:db8::1]");
}

#[test]
fn connect_keeps_stable_focus_when_saved_shares_appear() {
    use crate::app::sidebar::{Rect, Row, scroll::Destination};

    let mut bar = Sidebar::with_width(160);
    let area = Rect::new(0, 0, 160, 400);
    let connect = bar
        .rows(area)
        .position(|(_, row)| matches!(row, Row::Network))
        .unwrap();
    let (_, row) = bar.rows(area).nth(connect).unwrap();
    let destination = Destination::from_row(row);

    bar.saved_shares.push(saved("smb://server/Photos"));
    bar.refresh_saved_shares();
    assert_eq!(destination.index(&bar, area), Some(connect));
    assert!(matches!(
        bar.rows(area).nth(connect + 1),
        Some((_, Row::Saved(_)))
    ));
}
