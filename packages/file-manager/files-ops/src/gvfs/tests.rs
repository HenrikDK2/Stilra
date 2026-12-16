use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "stilra_gvfs_test_{}_{}_{}",
            tag,
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();

        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_script(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn test_parse_gio_mounted_path() {
    let sample = "\
Drive(0): Pixel
  Name: Pixel
  Volumes:
    Volume(0): mtp
      Activation URI: mtp://[usb:1,2]/
      Path: /run/user/1000/gvfs/mtp:host=%5Busb%3A1%2C2%5D
";
    let devs = parse_gio_mount_li(sample);
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0].name, "Pixel");
    assert_eq!(devs[0].uri, "mtp://[usb:1,2]/");
    assert_eq!(devs[0].device_type, GvfsDeviceType::Mtp);
    assert!(devs[0].mounted);
    assert_eq!(
        devs[0].mount_point.as_deref(),
        Some(Path::new("/run/user/1000/gvfs/mtp:host=%5Busb%3A1%2C2%5D"))
    );
}

#[test]
fn test_parse_gio_unmounted_volumes_stay_unmounted() {
    let sample = "\
Drive(0): Pixel
  Name: Pixel
  Volume(0): mtp
    Activation URI: mtp://[usb:1,2]/
Drive(1): iPhone
  Name: iPhone
  Volume(0): afc
    activation_root=afc://00008030/
";
    let devs = parse_gio_mount_li(sample);
    assert_eq!(devs.len(), 2);
    assert_eq!(devs[0].device_type, GvfsDeviceType::Mtp);
    assert!(!devs[0].mounted);
    assert!(devs[0].mount_point.is_none());
    assert_eq!(devs[1].device_type, GvfsDeviceType::Afc);
    assert!(!devs[1].mounted);
    assert!(devs[1].mount_point.is_none());
}

#[test]
fn test_parse_gio_mount_objects() {
    let sample = "\
Volume(0): Pixel 7
  activation_root=mtp://Google_Pixel_7/
  Mount(0): Pixel 7 -> mtp://Google_Pixel_7/
    default_location=mtp://Google_Pixel_7/
Mount(0): iPhone -> afc://00008030/
";
    let devs = parse_gio_mount_li(sample);
    assert_eq!(devs.len(), 2);
    assert_eq!(devs[0].name, "Pixel 7");
    assert_eq!(devs[0].uri, "mtp://Google_Pixel_7/");
    assert!(devs[0].mounted);
    assert_eq!(devs[1].name, "iPhone");
    assert_eq!(devs[1].uri, "afc://00008030/");
    assert_eq!(devs[1].device_type, GvfsDeviceType::Afc);
    assert!(devs[1].mounted);
}

#[test]
fn test_errors() {
    assert_eq!(
        map_gio_error("locked"),
        "Unlock phone and allow file transfer"
    );
    assert_eq!(map_gio_error("lockdown"), "Tap Trust on iPhone");
    assert_eq!(map_gio_error("   "), "Failed to mount device");
    assert_eq!(map_gio_error("err"), "err");
}

#[test]
fn test_fake_gio_discover_mount_unmount_eject() {
    let tmp = TempDir::new("actions");
    let gvfs_dir = tmp.path().join("gvfs");
    let log_file = tmp.path().join("args.log");
    let gio_path = tmp.path().join("gio");
    std::fs::create_dir_all(&gvfs_dir).unwrap();

    let script = format!(
        "#!/bin/sh\n\
echo \"$*\" >> \"{}\"\n\
if [ \"$1\" = \"mount\" ] && [ \"$2\" = \"-li\" ]; then\n\
  printf 'Drive(0): Pixel\\n  Name: Pixel\\n'\n\
  printf '  Volume(0): mtp\\n    Activation URI: mtp://[usb:1,2]/\\n'\n\
  exit 0\n\
fi\n\
if [ \"$1\" = \"mount\" ] && [ \"$2\" = \"-u\" ] && [ \"$3\" = \"-e\" ]; then\n\
  rmdir \"{}/mtp:host=%5Busb%3A1%2C2%5D\" 2>/dev/null || true\n\
  exit 0\n\
fi\n\
if [ \"$1\" = \"mount\" ] && [ \"$2\" = \"-u\" ]; then\n\
  rmdir \"{}/mtp:host=%5Busb%3A1%2C2%5D\" 2>/dev/null || true\n\
  exit 0\n\
fi\n\
if [ \"$1\" = \"mount\" ] && [ \"$3\" = \"mtp://locked/\" ]; then\n\
  echo 'Device is locked' >&2\n\
  exit 1\n\
fi\n\
if [ \"$1\" = \"mount\" ]; then\n\
  mkdir -p \"{}/mtp:host=%5Busb%3A1%2C2%5D\"\n\
  echo mounted\n\
  exit 0\n\
fi\n\
exit 1\n",
        log_file.display(),
        gvfs_dir.display(),
        gvfs_dir.display(),
        gvfs_dir.display(),
    );
    write_script(&gio_path, &script);

    let before = discover_with(&gio_path, Some(&gvfs_dir));
    assert_eq!(before.len(), 1);
    assert!(!before[0].mounted);
    assert!(before[0].mount_point.is_none());

    let out = perform_with(&gio_path, &GvfsAction::Mount("mtp://[usb:1,2]/".into())).unwrap();
    assert_eq!(out.trim(), "mounted");

    let after = discover_with(&gio_path, Some(&gvfs_dir));
    assert_eq!(after.len(), 1);
    assert!(after[0].mounted);
    assert_eq!(
        after[0].mount_point,
        Some(gvfs_dir.join("mtp:host=%5Busb%3A1%2C2%5D"))
    );

    perform_with(&gio_path, &GvfsAction::Unmount("mtp://[usb:1,2]/".into())).unwrap();
    let unmounted = discover_with(&gio_path, Some(&gvfs_dir));
    assert!(!unmounted[0].mounted);
    assert!(unmounted[0].mount_point.is_none());

    perform_with(&gio_path, &GvfsAction::Eject("mtp://[usb:1,2]/".into())).unwrap();
    let err = perform_with(&gio_path, &GvfsAction::Mount("mtp://locked/".into())).unwrap_err();
    assert_eq!(err.to_string(), "Unlock phone and allow file transfer");

    let log = std::fs::read_to_string(&log_file).unwrap();
    assert!(log.contains("mount -- mtp://[usb:1,2]/"));
    assert!(log.contains("mount -u -- mtp://[usb:1,2]/"));
    assert!(log.contains("mount -u -e -- mtp://[usb:1,2]/"));
}

#[test]
fn incomplete_records_do_not_mark_other_phones_mounted() {
    let sample = "\
Volume(0): Incomplete USB volume
  Mount(0): Incomplete mount
  Path: /stale
Drive(1): Pixel
  Volume(0): mtp
    Activation URI: mtp://pixel/
Volume(1): Incomplete AFC volume
  Path: /stale-afc
Volume(2): iPhone
  activation_root=afc://phone/
";
    let devices = parse_gio_mount_li(sample);
    assert_eq!(devices.len(), 2);

    for device in &devices {
        assert!(!device.mounted);
        assert!(device.mount_point.is_none());
    }

    assert_eq!(devices[0].name, "Pixel");
    assert_eq!(devices[0].uri, "mtp://pixel/");
    assert_eq!(devices[1].name, "iPhone");
    assert_eq!(devices[1].uri, "afc://phone/");
}

#[test]
fn phone_uri_fields_and_empty_metadata_do_not_imply_mount() {
    for (uri, dtype) in [
        ("mtp://pixel/", GvfsDeviceType::Mtp),
        ("afc://phone/", GvfsDeviceType::Afc),
    ] {
        for field in [
            "URI:",
            "Activation URI:",
            "activation_root=",
            "default_location=",
        ] {
            let sample = format!("Volume(0): Phone\n  {field}{uri}\n  Name: \n  URI: \n  Path: \n");
            let devices = parse_gio_mount_li(&sample);
            assert_eq!(devices.len(), 1);
            assert_eq!(devices[0].name, "Phone");
            assert_eq!(devices[0].uri, uri);
            assert_eq!(devices[0].device_type, dtype);
            assert!(!devices[0].mounted);
            assert!(devices[0].mount_point.is_none());
        }
    }
}

#[test]
fn afc_directory_reconciles_unmounted_volume_without_duplicate() {
    let tmp = TempDir::new("afc");
    let mount = tmp.path().join("afc:host=00008030");
    std::fs::create_dir(&mount).unwrap();
    let mut devices = parse_gio_mount_li("Volume(0): iPhone\n  activation_root=afc://00008030\n");
    assert_eq!(devices.len(), 1);
    assert!(!devices[0].mounted);

    merge_gvfs_dir(&mut devices, tmp.path());
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "iPhone");
    assert_eq!(devices[0].device_type, GvfsDeviceType::Afc);
    assert!(devices[0].mounted);
    assert_eq!(devices[0].mount_point, Some(mount));
}

#[test]
fn runtime_gvfs_dir_prefers_existing_xdg_mount_directory() {
    let tmp = TempDir::new("xdg");
    let runtime = tmp.path().join("runtime");
    let gvfs = runtime.join("gvfs");
    std::fs::create_dir_all(&gvfs).unwrap();

    assert_eq!(
        runtime_gvfs_dir_with(Some(&runtime), || panic!("fallback must not be used")),
        Some(gvfs)
    );
}

#[test]
fn runtime_gvfs_dir_falls_back_when_xdg_mount_directory_is_invalid() {
    let tmp = TempDir::new("fallback");
    let fallback = tmp.path().join("fallback");
    let missing = tmp.path().join("missing");
    let invalid = tmp.path().join("invalid");
    std::fs::create_dir_all(fallback.join("gvfs")).unwrap();
    std::fs::create_dir(&invalid).unwrap();
    std::fs::write(invalid.join("gvfs"), b"not a directory").unwrap();

    for runtime in [
        None,
        Some(Path::new("")),
        Some(Path::new("relative")),
        Some(missing.as_path()),
        Some(invalid.as_path()),
    ] {
        assert_eq!(
            runtime_gvfs_dir_with(runtime, || Some(fallback.clone())),
            Some(fallback.join("gvfs"))
        );
    }

    assert!(runtime_gvfs_dir_with(None, || Some(missing)).is_none());
    assert!(runtime_gvfs_dir_with(None, || None).is_none());
}
