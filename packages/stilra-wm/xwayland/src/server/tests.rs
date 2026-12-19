use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn safe_socket_dir_meta_enforces_owner_and_sticky_bit() {
    let euid = 1000;
    assert!(safe_socket_dir_meta(0, 0o1777, euid));
    assert!(safe_socket_dir_meta(euid, 0o700, euid));
    assert!(safe_socket_dir_meta(euid, 0o755, euid));
    assert!(safe_socket_dir_meta(euid, 0o1777, euid));

    // Attacker-owned directory must be rejected regardless of mode.
    assert!(!safe_socket_dir_meta(1001, 0o1777, euid));
    assert!(!safe_socket_dir_meta(1001, 0o700, euid));

    // Group/world-writable without sticky bit must be rejected even if root/self-owned.
    assert!(!safe_socket_dir_meta(0, 0o777, euid));
    assert!(!safe_socket_dir_meta(0, 0o775, euid));
    assert!(!safe_socket_dir_meta(euid, 0o777, euid));
    assert!(!safe_socket_dir_meta(euid, 0o770, euid));
}

#[test]
fn open_verified_socket_dir_rejects_symlink_and_non_sticky_writable_dir() {
    let base = std::env::temp_dir().join(format!("stilra-x11-dir-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();

    // 1. Symlinked .X11-unix must be rejected by O_NOFOLLOW | O_DIRECTORY.
    let target = base.join("attacker");
    fs::create_dir_all(&target).unwrap();
    let sockets = base.join(".X11-unix");
    symlink(&target, &sockets).unwrap();
    assert!(open_verified_socket_dir(&base).is_err());
    fs::remove_file(&sockets).unwrap();

    // 2. World-writable non-sticky .X11-unix must be rejected.
    fs::create_dir(&sockets).unwrap();
    fs::set_permissions(&sockets, fs::Permissions::from_mode(0o777)).unwrap();
    let err = open_verified_socket_dir(&base).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

    // 3. Sticky 0o1777 .X11-unix owned by self is accepted.
    fs::set_permissions(&sockets, fs::Permissions::from_mode(0o1777)).unwrap();
    assert!(open_verified_socket_dir(&base).is_ok());

    let _ = fs::remove_dir_all(&base);
}
