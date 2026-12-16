use super::*;
use std::os::unix::fs::PermissionsExt;
use stilra_tool_common::testing::TempDir;

#[test]
fn different_owner_is_rejected_without_changing_session_files() {
    let root = TempDir::new("stilra-runtime-owner");
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let state = root.join("process.json");
    let lock = root.join("control.lock");
    fs::write(&state, "existing state").unwrap();
    fs::write(&lock, "existing lock").unwrap();
    let metadata = fs::metadata(root.path()).unwrap();
    // Exercise foreign ownership without requiring privileged chown in developer tests.
    let caller_uid = metadata.uid().wrapping_add(1);
    let error = validate(root.path(), caller_uid).unwrap_err();
    assert!(
        error.contains(&root.path().display().to_string()),
        "{error}"
    );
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
    let after = fs::metadata(root.path()).unwrap();
    assert_eq!(after.uid(), metadata.uid());
    assert_eq!(after.permissions().mode(), metadata.permissions().mode());
}
