use super::*;
use std::os::unix::fs::PermissionsExt;

struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn different_owner_is_rejected_without_changing_session_files() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = Directory(std::env::temp_dir().join(format!(
        "stilra-runtime-owner-{}-{stamp}",
        std::process::id()
    )));
    fs::create_dir(&root.0).unwrap();
    fs::set_permissions(&root.0, fs::Permissions::from_mode(0o700)).unwrap();
    let state = root.0.join("process.json");
    let lock = root.0.join("control.lock");
    fs::write(&state, "existing state").unwrap();
    fs::write(&lock, "existing lock").unwrap();
    let metadata = fs::metadata(&root.0).unwrap();
    // Exercise foreign ownership without requiring privileged chown in developer tests.
    let caller_uid = metadata.uid().wrapping_add(1);
    let error = validate(&root.0, caller_uid).unwrap_err();
    assert!(error.contains(&root.0.display().to_string()), "{error}");
    assert!(
        error.contains(&format!("owned by uid {caller_uid}")),
        "{error}"
    );
    assert!(
        error.contains(&format!("owner uid {}", metadata.uid())),
        "{error}"
    );
    assert_eq!(fs::read_to_string(state).unwrap(), "existing state");
    assert_eq!(fs::read_to_string(lock).unwrap(), "existing lock");
    let after = fs::metadata(&root.0).unwrap();
    assert_eq!(after.uid(), metadata.uid());
    assert_eq!(after.permissions().mode(), metadata.permissions().mode());
}
