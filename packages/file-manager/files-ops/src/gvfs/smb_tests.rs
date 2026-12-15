use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("stilra_smb_{}_{}", std::process::id(), id));
        std::fs::create_dir_all(root.join("gvfs")).unwrap();

        Self(root)
    }

    fn mount(&self, name: &str) -> PathBuf {
        let path = self.0.join("gvfs").join(name);
        std::fs::create_dir(&path).unwrap();

        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fake_gio() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gio-smb")
}

#[test]
fn smb_mountspec_decodes_values_once_and_escapes_uri_components() {
    let mount =
        smb::from_dirname("smb-share:server=nås%20box,share=R%26D%2C50%25%3D%20résumé%252C")
            .unwrap();

    assert_eq!(mount.name, "R&D,50%= résumé%2C on nås box");
    assert_eq!(
        mount.uri,
        "smb://n%C3%A5s%20box/R&D,50%25=%20r%C3%A9sum%C3%A9%252C/"
    );
}

#[test]
fn smb_mountspec_preserves_user_domain_ipv6_and_port_without_label_credentials() {
    let mount = smb::from_dirname(concat!(
        "smb-share:domain=WORKGROUP,port=1445,server=%5B2001%3Adb8%3A%3A1%5D,",
        "share=Team%20Docs,user=alice%40example.test"
    ))
    .unwrap();

    assert_eq!(mount.name, "Team Docs on [2001:db8::1]");
    assert_eq!(
        mount.uri,
        "smb://WORKGROUP;alice%40example.test@[2001:db8::1]:1445/Team%20Docs/"
    );
}

#[test]
fn smb_mountspec_preserves_gvfs_ipv6_zone_syntax() {
    let mount = smb::from_dirname("smb-share:server=%5Bfe80%3A%3A1%25eth0%5D,share=docs").unwrap();

    assert_eq!(mount.uri, "smb://[fe80::1%eth0]/docs/");
    assert_eq!(mount.name, "docs on [fe80::1%eth0]");
}

#[test]
fn smb_mountspec_rejects_ambiguous_malformed_or_password_metadata() {
    for metadata in [
        "server=nas",
        "server=,share=docs",
        "server=nas,share=",
        "server=nas,share=a,share=b",
        "server=nas,share=a=b",
        "server=nas,share=%",
        "server=nas,share=%FF",
        "server=nas,share=%00",
        "server=nas,share=%0A",
        "server=nas,share=a%2Fb",
        "server=nas,share=..",
        "server=nas,share=docs,user=alice%3Asecret",
        "server=nas,share=docs,password=secret",
        "server=nas,share=docs,port=65536",
        "server=nas,share=docs,port=0",
        "server=nas,share=docs,port=+445",
        "server=%5Bbad%3Aaddress%5D,share=docs",
    ] {
        assert!(smb::from_dirname(&format!("smb-share:{metadata}")).is_none());
    }
}

#[test]
fn real_gio_mount_fields_reconcile_with_smb_fuse_directory() {
    let fixture = Fixture::new();
    let point = fixture.mount("smb-share:server=nas,share=public");
    let devices = discover_with(&fake_gio(), Some(&fixture.0.join("gvfs")));

    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "public on nas");
    assert_eq!(devices[0].uri, "smb://nas/public/");
    assert_eq!(devices[0].device_type, GvfsDeviceType::Smb);
    assert_eq!(devices[0].mount_point, Some(point));
    assert!(devices[0].mounted);
}

#[test]
fn authoritative_mount_point_reconciles_differently_spelled_smb_uri() {
    let fixture = Fixture::new();
    let point = fixture.mount("smb-share:server=nas,share=team%20docs");
    let mut devices = parse_gio_mount_li(&format!(
        "Mount(0): Team Docs on NAS -> smb://NAS/Team%20Docs/\n  Path: {}\n",
        point.display()
    ));

    merge_gvfs_dir(&mut devices, &fixture.0.join("gvfs"));

    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "Team Docs on NAS");
    assert_eq!(devices[0].device_type, GvfsDeviceType::Smb);
    assert_eq!(devices[0].mount_point, Some(point));
}

#[test]
fn smb_directory_replaces_generic_uri_for_its_authoritative_mount_point() {
    let fixture = Fixture::new();
    let point = fixture.mount("smb-share:server=nas,share=docs");
    let mut devices = parse_gio_mount_li(&format!(
        "Mount(0): Device -> file:///placeholder\n  Path: {}\n",
        point.display()
    ));

    merge_gvfs_dir(&mut devices, &fixture.0.join("gvfs"));

    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "docs on nas");
    assert_eq!(devices[0].uri, "smb://nas/docs/");
    assert_eq!(devices[0].device_type, GvfsDeviceType::Smb);
}

#[test]
fn gio_smb_display_name_can_contain_an_arrow() {
    let devices = parse_gio_mount_li("Mount(0): a->b on nas -> smb://nas/a-%3Eb/\n");

    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "a->b on nas");
    assert_eq!(devices[0].uri, "smb://nas/a-%3Eb/");
    assert_eq!(devices[0].device_type, GvfsDeviceType::Smb);
}

#[test]
fn distinct_fuse_paths_remain_distinct_when_uris_match() {
    let fixture = Fixture::new();
    let first = fixture.mount("smb-share:server=nas,share=public");
    let second = fixture.mount("smb-share:share=public,server=nas");
    let devices = mounted_devices(&fixture.0.join("gvfs"));

    assert_eq!(devices.len(), 2);
    assert!(
        devices
            .iter()
            .any(|device| device.mount_point == Some(first.clone()))
    );
    assert!(
        devices
            .iter()
            .any(|device| device.mount_point == Some(second.clone()))
    );
}

#[test]
fn mounted_smb_share_uses_drive_kind_and_readable_name() {
    let fixture = Fixture::new();
    fixture.mount("smb-share:server=nas,share=family%20photos,user=alice");
    let devices = mounted_devices(&fixture.0.join("gvfs"));
    let drive = crate::devices::Drive {
        gvfs: Some(devices[0].device_type),
        ..Default::default()
    };

    assert_eq!(devices[0].name, "family photos on nas");
    assert_eq!(drive.kind(), crate::devices::DeviceKind::Drive);
}

#[test]
fn smb_permission_errors_are_private_network_errors_and_uris_are_single_arguments() {
    let uri = smb::from_dirname("smb-share:server=nas,share=tools$(true)")
        .unwrap()
        .uri;
    let error = perform_with(&fake_gio(), &GvfsAction::Unmount(uri)).unwrap_err();

    // The fixture only returns Permission denied for that exact argument vector.
    assert_eq!(error.to_string(), "Access to the network share was denied");
}

#[test]
fn password_bearing_smb_uris_are_neither_stored_nor_executed() {
    for uri in [
        "smb://alice:secret@nas/docs/",
        "SMB://alice%3Asecret@nas/docs/",
    ] {
        let devices = parse_gio_mount_li(&format!("Mount(0): docs on nas -> {uri}\n"));
        let error =
            perform_with(Path::new("/no-such-gio"), &GvfsAction::Mount(uri.into())).unwrap_err();

        assert!(devices.is_empty());
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!error.to_string().contains("secret"));
    }
}

#[test]
fn mount_and_browse_uris_agree_on_literals_but_keep_their_own_delimiters() {
    use crate::network::Location;
    let mount = smb::from_dirname("smb-share:server=nas,share=%C3%85%26B%252F").unwrap();
    let browse = Location::parse(&mount.uri).unwrap();
    assert_eq!(mount.uri, "smb://nas/%C3%85&B%252F/");
    assert_eq!(browse.uri(), "smb://nas/%C3%85%26B%252F");
    assert_eq!(browse.label(), mount.label.share);
    for share in ["a%2fb", "a%5Cb", "%", "%ZZ", "%FF", "%00", "%0D"] {
        assert!(smb::from_dirname(&format!("smb-share:server=nas,share={share}")).is_none());
        assert!(Location::parse(&format!("smb://nas/{share}")).is_err());
    }
}
