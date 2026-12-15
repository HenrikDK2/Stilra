use super::*;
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
fn duplicates_show_hosts_for_each_mounted_share_only() {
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
    assert_eq!(bar.share(&studio), ("Projects", None));
    bar.drives.push(backup.clone());
    assert_eq!(bar.share(&studio), ("Projects", Some("studio.local")));
    assert_eq!(bar.share(&backup), ("Projects", Some("backup.local")));
    bar.drives.pop();
    assert_eq!(bar.share(&studio), ("Projects", None));
}

#[test]
fn labels_use_mount_fields_even_when_both_contain_on() {
    let mut bar = Sidebar::default();
    let first = share("/mnt/a", "Work on site", "NAS on LAN");
    bar.drives.push(first.clone());
    bar.drives.push(share("/mnt/b", "Work on site", "nas"));
    assert_eq!(bar.share(&first), ("Work on site", Some("NAS on LAN")));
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
        assert_eq!(bar.target(area, at).as_ref(), Some(&path));
        assert_eq!(bar.drop_target(area, at).unwrap().1, path);
        assert_eq!(bar.drive_at(area, at).unwrap().points, [path]);
    }
}
